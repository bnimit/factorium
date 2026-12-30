//! Only the verified version can create a lease or a portable download.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::{BufRead, BufReader},
    process::{ChildStdin, Stdio},
};

#[derive(Default)]
pub(super) struct Lease {
    pub(super) pipe: Option<ChildStdin>,
    pub(super) url: Option<String>,
    pub(super) until: u64,
    pub(super) active: bool,
}

fn process(script: &str) -> Process {
    let mut cmd = Process::new("python3");
    cmd.current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args(["-I", "-B", script])
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env("HOME", env::var_os("HOME").unwrap_or_default())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    cmd
}
impl Workspace {
    pub(super) fn ready(&self) -> Result<String> {
        ensure!(matches!(self.phase.as_str(), "verified" | "accepted"));
        let digest = self.tree.digest();
        ensure!(
            self.feedback["tree"] == digest
                && self.feedback["passed"] == true
                && self.feedback["restart"] == true
        );
        ensure!(self.roles.is_empty());
        let mut outputs = self.events.iter().rev();
        for role in ["docs", "uat", "review", "automation"] {
            let e = outputs.next().context("evidence")?;
            ensure!(e["role"] == role && e["output"]["review"] == "pass");
        }
        let checks = outputs.next().context("checks")?;
        ensure!(checks["role"] == "tool.checks" && checks["output"] == self.feedback);
        Ok(digest)
    }
    pub(super) fn download(&self) -> Result<Value> {
        let tree = self.ready()?;
        ensure!(self.phase == "accepted");
        let p = self.plan.as_ref().context("plan")?;
        let mut guide = format!("{}\n\n{}\n\n", p.title, p.scope);
        for report in self.events.iter().rev().take(2) {
            let v = &report["output"];
            guide.push_str(v["summary"].as_str().context("missing summary")?);
            guide.push('\n');
            for step in v["steps"].as_array().into_iter().flatten() {
                guide.push_str(&format!("- {}\n", step.as_str().context("step")?));
            }
        }
        let mut child = process("tools/workspace_export.py").spawn()?;
        child
            .stdin
            .take()
            .context("input")?
            .write_all(&serde_json::to_vec(
                &json!({"guide":guide,"files":self.tree.files,"checks":p.checks}),
            )?)?;
        let out = child.wait_with_output()?;
        ensure!(out.status.success() && out.stdout.starts_with(b"PK"));
        Ok(json!({"archive":STANDARD.encode(&out.stdout),"digest":hash(&out.stdout),"tree":tree}))
    }
    pub(super) fn preview(&mut self, app: Arc<App>) -> Result<()> {
        let tree = self.ready()?;
        let mut child = process("tools/workspace_worker.py")
            .arg("preview")
            .spawn()?;
        let mut pipe = child.stdin.take().context("input")?;
        writeln!(
            pipe,
            "{}",
            json!({"files":self.tree.files,"tree":tree,"rows":self.rows})
        )?;
        self.lease = Lease {
            active: true,
            pipe: Some(pipe),
            ..Default::default()
        };
        let stdout = child.stdout.take().context("output")?;
        tokio::task::spawn_blocking(move || {
            let mut opened = false;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let mut guard = app.session.blocking_lock();
                let s = &mut *guard;
                let Some(w) = s.workspace.as_mut() else { break };
                if !opened {
                    let Some((port, token)) = line
                        .strip_prefix("http://127.0.0.1:")
                        .and_then(|s| s.split_once("/#"))
                    else {
                        break;
                    };
                    if port.parse::<u16>().is_err()
                        || token.len() != 64
                        || !token.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        break;
                    }
                    opened = true;
                    w.opened = true;
                    w.lease.until = history::now() + 900;
                    w.lease.url = Some(line);
                } else {
                    let Ok(snapshot) = serde_json::from_str::<Value>(&line) else {
                        break;
                    };
                    if !snapshot["snapshot"].is_array() || line.len() > 125000 {
                        break;
                    }
                    let old = std::mem::replace(&mut w.rows, snapshot["snapshot"].clone());
                    let written = w.written;
                    w.written = true;
                    if w.save(&s.ledger).is_err() {
                        w.rows = old;
                        w.written = written;
                        w.problem =
                            "Record was not saved. Reopen to recover the last confirmed version."
                                .into();
                        break;
                    }
                    if w.lease
                        .pipe
                        .as_mut()
                        .is_none_or(|p| p.write_all(b"saved\n").is_err())
                    {
                        break;
                    }
                    continue;
                }
                if w.save(&s.ledger).is_err() {
                    break;
                }
            }
            let mut guard = app.session.blocking_lock();
            if let Some(w) = &mut guard.workspace {
                let closing = w.lease.pipe.take().is_none();
                w.lease = Lease::default();
                if !opened && !closing {
                    w.problem="Could not launch preview. Check the local images and compatibility of saved rows.".into();
                }
            }
            drop(guard);
            let _ = child.wait();
        });
        Ok(())
    }
}
