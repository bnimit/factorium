//! Synthetic sources only. The worker never runs candidate code on the host.
use crate::state::Patch;
use anyhow::{Context, Result, ensure};
use factorium_domain::catalog::hash;
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const NODE: &str = "node@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400";
const RUST: &str = "rust@sha256:77237dd363a0b127bb5ef532c2d64c0deb380b738e43a9c4bdac73398d6d0a08";
const BASE: [&str; 2] = [
    include_str!("../../../fixtures/base/import.rs"),
    include_str!("../../../fixtures/base/retry.tsx"),
];
const BUILD: &str = include_str!("../../../fixtures/jobs/build.cjs");
const CHECK_RS: &str = include_str!("../../../fixtures/jobs/verify.rs");
const CHECK_JS: &str = include_str!("../../../fixtures/jobs/verify.cjs");
const SOCKET: &str = "unix:///var/run/docker.sock";

fn docker() -> Command {
    let mut cmd = Command::new("docker");
    cmd.env_clear()
        .env("PATH", "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin")
        .args(["--host", SOCKET]);
    cmd
}

fn job(run: &str, image: &str, args: &[&str], input: &str) -> Result<String> {
    ensure!(
        run.starts_with("managed-")
            && run.len() <= 64
            && run.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "invalid job label"
    );
    ensure!(input.len() < 16384, "oversized input");
    let mut proc = docker()
        .args([
            "run",
            "--pull=never",
            "--rm",
            "-i",
            "--network=none",
            "--read-only",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--user=65534:65534",
            "--pids-limit=64",
            "--memory=512m",
            "--memory-swap=512m",
            "--cpus=1",
            "--tmpfs=/work:exec,rw,nosuid,size=64m,mode=1777",
            "--workdir=/work",
            "--log-driver=none",
            "--label",
            &format!("factorium.job={run}"),
            "--entrypoint=/usr/bin/timeout",
            image,
            "-k",
            "1",
            "10",
        ])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("local container runtime unavailable")?;
    let sent = proc.stdin.take().unwrap().write_all(input.as_bytes());
    let result = proc.wait_with_output()?;
    sent?;
    ensure!(
        result.status.success() && result.stdout.len() < 16384,
        "isolated job failed"
    );
    Ok(String::from_utf8(result.stdout)?)
}

fn validate_edit(i: usize, source: &str) -> Result<()> {
    let expected = if i == 0 {
        BASE[i].replace("if valid {", "if valid && !layers.contains(&id) {")
    } else {
        BASE[i].replace("control.submit();", "control.submit();\n  control.focus();")
    };
    ensure!(
        source == expected && source != BASE[i],
        "unapproved candidate"
    );
    Ok(())
}

pub fn build(run: &str, role: &str) -> Result<String> {
    let i = match role {
        "backend" => 0,
        "frontend" => 1,
        _ => anyhow::bail!("unsupported role"),
    };
    let result = job(
        run,
        NODE,
        &["node", "-e", BUILD],
        &json!({"base":BASE[i],"role":role}).to_string(),
    )?;
    let response: Value = serde_json::from_str(&result)?;
    ensure!(
        response["egress"] == "denied"
            && response["log"]
                .as_str()
                .is_some_and(|s| s.starts_with("token=")),
        "isolation check failed"
    );
    let source = response["source"].as_str().context("missing source")?;
    validate_edit(i, source)?;
    Ok(source.to_owned())
}

fn independent(run: &str, i: usize, source: &str) -> Result<()> {
    let out = if i == 0 {
        job(
            run,
            RUST,
            &[
                "sh",
                "-ec",
                "cat > candidate.rs; TMPDIR=/work rustc --edition=2024 candidate.rs; ./candidate",
            ],
            &format!("{source}\n{CHECK_RS}"),
        )?
    } else {
        job(run, NODE, &["node", "-"], &format!("{source}\n{CHECK_JS}"))?
    };
    ensure!(out.trim() == "PASS", "independent verification failed");
    Ok(())
}

pub fn evaluator() -> Value {
    json!([hash(CHECK_RS), hash(CHECK_JS)])
}

pub fn verify(run: &str, patches: &[Patch]) -> Result<Value> {
    ensure!(patches.len() == 2, "incomplete patch set");
    let mut patch = String::new();
    let mut files = Vec::new();
    for (i, p) in patches.iter().enumerate() {
        ensure!(
            p.verified_for(["backend", "frontend"][i]),
            "changed assignment"
        );
        let source = p.source.as_deref().context("missing source")?;
        validate_edit(i, source)?;
        independent(run, i, source)?;
        let path = &p.file;
        patch += &format!(
            "--- a/{path}\n+++ b/{path}\n@@ -1,{} +1,{} @@\n",
            BASE[i].lines().count(),
            source.lines().count()
        );
        for (prefix, body) in [('-', BASE[i]), ('+', source)] {
            for line in body.lines() {
                patch.push(prefix);
                patch.push_str(line);
                patch.push('\n');
            }
        }
        files.push(
            json!({"path":path,"base":hash(BASE[i]),"sha256":hash(source),"bytes":source.len()}),
        );
    }
    Ok(
        json!({"schema":1,"files":files,"patch":patch,"digest":hash(&patch),"images":[NODE,RUST],
 "verifier":"automation","criterion":"AC3","verdict":"pass","egress":"denied",
 "tests":evaluator(),"builder":hash(BUILD),
 "log":"Build credential probe [redacted]. Layer count and focus checks passed."}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires pinned local images and Docker"]
    fn reject_broken_base_and_remove_failed_jobs() {
        let run = "managed-negative-fixture";
        for (i, base) in BASE.iter().enumerate() {
            let good = build(run, ["backend", "frontend"][i]).unwrap();
            independent(run, i, &good).unwrap();
            assert!(independent(run, i, base).is_err());
            assert!(validate_edit(i, base).is_err());
        }
        let out = docker()
            .args([
                "ps",
                "-aq",
                "--filter",
                &format!("label=factorium.job={run}"),
            ])
            .output()
            .unwrap();
        assert!(out.status.success() && out.stdout.is_empty());
    }
}
