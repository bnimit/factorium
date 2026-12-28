//! Compare two fresh local executions. Never send expectations to the worker.
use super::*;
use factorium_domain::{
    agent_workflow::{Artifacts, Checks, CodeRejection, Example},
    catalog::hash,
};
use std::io::Read;
use tokio::sync::oneshot;

pub(super) const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const FILES: [(&str, &[u8]); 4] = [
    (
        "tools/sandbox_worker.py",
        include_bytes!("../../../../tools/sandbox_worker.py"),
    ),
    (
        "tools/sandbox_trace.mjs",
        include_bytes!("../../../../tools/sandbox_trace.mjs"),
    ),
    (
        "tools/sandbox_profile.mjs",
        include_bytes!("../../../../tools/sandbox_profile.mjs"),
    ),
    (
        "config/sandbox-workflow.json",
        include_bytes!("../../../../config/sandbox-workflow.json"),
    ),
];
pub(super) fn runner_digest() -> String {
    hash(FILES.map(|(_, bytes)| hash(bytes)).join(""))
}
pub(super) fn verify_runner() -> Result<()> {
    for (file, bytes) in FILES {
        ensure!(
            fs::read(PathBuf::from(ROOT).join(file))? == bytes,
            "worker changed"
        );
    }
    Ok(())
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    pub(super) title: String,
    pub(super) body: String,
    pub(super) actions: Vec<String>,
}
impl Frame {
    pub(super) fn valid(&self) -> bool {
        text(&self.title, 96)
            && text(&self.body, 512)
            && (1..=8).contains(&self.actions.len())
            && self.actions.iter().all(|s| text(s, 64))
            && self
                .actions
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                == self.actions.len()
    }
}
#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    steps: Vec<String>,
    frame: Option<Frame>,
    error: Option<String>,
}

fn parse(bytes: &[u8], count: usize) -> Result<Trace> {
    ensure!(bytes.len() <= 8192);
    let raw: Value = serde_json::from_slice(bytes)?;
    let t: Trace = serde_json::from_slice(bytes)?;
    ensure!(raw == serde_json::to_value(&t)?);
    ensure!(
        t.steps
            .iter()
            .all(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit()))
    );
    match (&t.frame, t.error.as_deref()) {
        (Some(f), None) => {
            ensure!(t.steps.len() == count + 1 && f.valid());
        }
        (None, Some("action" | "state" | "view")) => {
            ensure!(
                t.steps.len() <= count
                    && (!t.steps.is_empty() || t.error.as_deref() == Some("view"))
            );
        }
        _ => anyhow::bail!("invalid replay envelope"),
    }
    Ok(t)
}

// Only a clean parser rejection before the first container can request repair.
// Any disagreement after replay begins is an infrastructure error.
fn rejection(bytes: &[u8], source: &str) -> Result<CodeRejection> {
    ensure!(bytes.len() <= 128);
    let issue: CodeRejection = serde_json::from_slice(bytes)?;
    ensure!(
        issue.fits(source)
            && serde_json::from_slice::<Value>(bytes)? == serde_json::to_value(issue)?
    );
    Ok(issue)
}

async fn replay(
    source: &str,
    case: &Example,
    first_case: bool,
    clock: u8,
    deadline: Instant,
    cancel: &mut oneshot::Receiver<()>,
) -> Result<Trace> {
    ensure!(matches!(
        cancel.try_recv(),
        Err(oneshot::error::TryRecvError::Empty)
    ));
    let end = (Instant::now() + Duration::from_secs(7)).min(deadline);
    ensure!(Instant::now() < end);
    verify_runner()?;
    let data = serde_json::to_vec(&json!({"source":source,"labels":case.presses(),"clock":clock}))?;
    ensure!(data.len() < 32768);
    let mut child = Process::new("python3")
        .current_dir(ROOT)
        .env_clear()
        .env("PATH", env::var_os("PATH").context("PATH")?)
        .env("HOME", env::var_os("HOME").context("HOME")?)
        .args(["-I", "-B", FILES[0].0, LOCAL, "--trace"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut owner = child.stdin.take().context("worker pipe")?;
    let mut wait = tokio::task::spawn_blocking(move || -> Result<_> {
        let mut out = Vec::new();
        let read = child
            .stdout
            .take()
            .context("worker output")?
            .take(8193)
            .read_to_end(&mut out);
        let status = child.wait()?;
        read?;
        Ok((status, out))
    });
    let sent = owner.write_all(&data).and_then(|_| owner.write_all(b"\n"));
    if sent.is_ok() {
        tokio::select! {
            biased;
            _=cancel=>{},
            _=tokio::time::sleep_until(end.into())=>{},
            output=&mut wait=>{
                ensure!(Instant::now()<end,"worker deadline");
                let (status,bytes)=output??;
                if status.code()==Some(2) && first_case && clock==0 {
                    return Err(rejection(&bytes,source)?.into());
                }
                ensure!(status.success(),"worker refused or execution unavailable");
                return parse(&bytes,case.presses().len())
            }
        }
    }
    // Closing the pipe interrupts Docker. Always reap before returning a stopped check.
    drop(owner);
    let _ = wait.await?;
    anyhow::bail!("worker interrupted")
}

fn compare(
    case: &Example,
    label: Option<&str>,
    id: &str,
    a: &Trace,
    b: &Trace,
    failed: &mut Vec<String>,
) -> Result<String> {
    let mut mark = |key: &str| {
        if !failed.iter().any(|v| v == key) {
            failed.push(key.to_owned());
        }
    };
    if a != b {
        let step = a
            .steps
            .iter()
            .zip(&b.steps)
            .position(|(x, y)| x != y)
            .unwrap_or_else(|| a.steps.len().min(b.steps.len()).min(case.presses().len()));
        mark("replay");
        return Ok(format!("{id} differs at step {step} across clocks"));
    }
    if let Some(error) = &a.error {
        mark("interface");
        mark(id);
        return Ok(format!("{id} invalid {error} at step {}", a.steps.len()));
    }
    let frame = a.frame.as_ref().context("missing view")?;
    let (actual, matches) = match case {
        Example::Buttons { buttons, .. } => (
            serde_json::to_string(&frame.actions)?,
            frame.actions == *buttons,
        ),
        Example::Text {
            field,
            comparison,
            expected,
            ..
        } => {
            let actual = match field.as_str() {
                "invariant" => return Ok("Replay and interface passed".into()),
                "title" => &frame.title,
                "body" => &frame.body,
                _ => anyhow::bail!("invalid field"),
            };
            (
                actual.clone(),
                if comparison == "contains" {
                    actual.contains(expected)
                } else {
                    display::matches(actual, expected, label)
                },
            )
        }
    };
    if !matches {
        mark(id);
    }
    Ok(actual)
}

/// Errors are inconclusive and must never generate a repair or pass.
pub async fn check(
    run: &Artifacts,
    deadline: Instant,
    cancel: oneshot::Receiver<()>,
) -> Result<Checks> {
    let (source, plan) = run.check_plan()?;
    let subject = run.candidate_subject()?;
    let (observations, failed, evidence) = evaluate(source, plan, deadline, cancel).await?;
    let trace_digest = hash(serde_json::to_vec(&(runner_digest(), &subject, evidence))?);
    Ok(Checks {
        subject,
        trace_digest,
        observations,
        failed,
    })
}

pub(super) async fn evaluate(
    source: &str,
    plan: &[Example],
    deadline: Instant,
    cancel: oneshot::Receiver<()>,
) -> Result<(Vec<String>, Vec<String>, Vec<(Trace, Trace)>)> {
    evaluate_with_label(source, plan, None, deadline, cancel).await
}

pub(super) async fn evaluate_with_label(
    source: &str,
    plan: &[Example],
    label: Option<&str>,
    deadline: Instant,
    mut cancel: oneshot::Receiver<()>,
) -> Result<(Vec<String>, Vec<String>, Vec<(Trace, Trace)>)> {
    ensure!((1..=3).contains(&plan.len()));
    if let Some(name) = label {
        ensure!(
            matches!(plan, [Example::Text { field, comparison, expected, .. }]
            if field == "body" && comparison == "equals" && display::valid(name, expected))
        );
    }
    let mut evidence = vec![];
    let mut failed = vec![];
    let mut observations = vec![];
    for (i, case) in plan.iter().enumerate() {
        let a = replay(source, case, i == 0, 0, deadline, &mut cancel).await?;
        let b = replay(source, case, i == 0, 1, deadline, &mut cancel).await?;
        observations.push(compare(
            case,
            label,
            &format!("AC{}", i + 1),
            &a,
            &b,
            &mut failed,
        )?);
        evidence.push((a, b));
    }
    ensure!(
        Instant::now() < deadline
            && matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty))
    );
    Ok((observations, failed, evidence))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workflow_rejects_untrusted_trace_claims() {
        let mut t = json!({"steps":[hash("initial")],"frame":{"title":"T","body":"1","actions":["Add"]},"error":null});
        let accepts = |v: &Value| parse(&serde_json::to_vec(v).unwrap(), 0).is_ok();
        assert!(accepts(&t));
        t["pass"] = json!(true);
        assert!(!accepts(&t));
        t.as_object_mut().unwrap().remove("pass");
        t["frame"]["actions"] = json!(["Add", "Add"]);
        assert!(!accepts(&t));
        assert!(parse(&[0; 8193], 0).is_err());
        assert!(parse(br#"{"steps":[],"frame":null,"error":null}"#, 1).is_err());
    }

    #[test]
    fn workflow_static_rejection_requires_trusted_rule_and_location() {
        let source = "💡\r\nabc";
        let valid = json!({"rule":"syntax","line":1,"column":3});
        assert!(rejection(&serde_json::to_vec(&valid).unwrap(), source).is_ok());
        for invalid in [
            json!({"rule":"unknown","line":1,"column":1}),
            json!({"rule":"syntax","line":2,"column":1,"guidance":"untrusted"}),
            json!({"rule":"syntax","line":0,"column":1}),
            json!({"rule":"syntax","line":3,"column":1}),
            json!({"rule":"syntax","line":2,"column":0}),
            json!({"rule":"syntax","line":1,"column":4}),
            json!({"rule":"string_line_break","line":1,"column":2}),
            json!({"rule":"syntax","line":2,"column":1,"excerpt":"untrusted"}),
        ] {
            assert!(rejection(&serde_json::to_vec(&invalid).unwrap(), source).is_err());
        }
    }
}
