//! Only the host creates observations. Browser data and launch URLs stay local.
use super::*;
use std::{
    io::{BufRead, BufReader},
    os::unix::fs::DirBuilderExt,
    path::Path,
};

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Measurement {
    width: u16,
    contrast: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    startup_ms: Option<u64>,
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn probe(root: &Path, spec: &Value, source: &str, restart: bool) -> Result<Measurement> {
    let start = Instant::now();
    let mut server = personal::worker()
        .arg("run")
        // The worker starts at the compiled checkout, outside the caller’s ledger.
        .arg(root.canonicalize()?)
        .arg(source)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<Measurement> {
        for line in BufReader::new(server.stdout.take().context("worker")?).lines() {
            let line = line?;
            if !line.starts_with("http://127.0.0.1:") {
                continue;
            }
            let elapsed = start.elapsed().as_millis() as u64;
            let mut client = Process::new("node")
                .current_dir(checks::ROOT)
                .arg("apps/console/personal-test.mjs")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(if cfg!(test) {
                    Stdio::inherit()
                } else {
                    Stdio::null()
                })
                .spawn()?;
            let sent = client.stdin.take().context("client")?.write_all(
                json!({"url":line,"verify":spec,"restart":restart,"faults":cfg!(test)})
                    .to_string()
                    .as_bytes(),
            );
            let output = client.wait_with_output()?;
            sent?;
            ensure!(output.status.success(), "browser check failed");
            let mut m: Measurement = serde_json::from_slice(&output.stdout)?;
            m.startup_ms = Some(elapsed);
            ensure!(
                m.width == if restart { 375 } else { 1280 } && (450..=2100).contains(&m.contrast)
            );
            return Ok(m);
        }
        anyhow::bail!("offline build failed")
    })();
    server.stdin.take();
    let status = server.wait()?;
    ensure!(status.success(), "server stopped");
    result
}

fn verify(
    root: &Path,
    spec: &Value,
    source: &str,
    parent: Option<Parent>,
    current: impl Fn() -> Result<()>,
) -> Result<Vec<Measurement>> {
    let tmp = Scratch(root.join(format!(".checks-{}", nonce())));
    fs::DirBuilder::new().mode(0o700).create(&tmp.0)?;
    let staged = personal::stage(tmp.0.clone(), spec.clone(), None)?;
    ensure!(staged.digest == source);
    staged.commit()?;
    let rel = PathBuf::from("candidates/apps").join(&staged.id);
    let copy = tmp.0.join(&rel);
    let original = root.join(&rel);
    personal::identical(&copy.join("spec.json"), &original.join("spec.json"))?;
    personal::identical(&copy.join("source"), &original.join("source"))?;
    let mut cases = spec.clone();
    if let Some(p) = parent {
        ensure!(source != p.source, "unchanged app");
        let old = app_versions::spec(&app_versions::candidate(root, &p.folder)?)?;
        let before = old["contract"]["fields"]
            .as_array()
            .context("prior fields")?;
        let after = spec["contract"]["fields"]
            .as_array()
            .context("new fields")?;
        ensure!(before.len() == after.len());
        let prior = after
            .iter()
            .map(|f| {
                before
                    .iter()
                    .find(|v| v["kind"] == f["kind"] && v["label"] == f["label"])
                    .map(|v| v["sample"].clone())
                    .context("changed schema")
            })
            .collect::<Result<Vec<_>>>()?;
        cases["prior_sample"] = json!(prior);
    }
    current()?;
    let desktop = probe(&copy, &cases, source, false)?;
    current()?;
    let mobile = probe(&copy, &cases, source, true)?;
    Ok(vec![desktop, mobile])
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Checks {
    measurements: Vec<Measurement>,
    assessments: Vec<Assessment>,
    pub(super) repair: Option<Value>,
    previous: Vec<Assessment>,
    pub(super) parent: Option<Parent>,
    #[serde(default)]
    pub(super) baseline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) restore_proof: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Assessment {
    candidate: String,
    examples: Vec<Example>,
    location: String,
    expected: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    id: String,
    check: String,
}

const PROMPTS: &str = include_str!("../../../../config/app-assessments.json");
pub(super) fn version() -> String {
    hash(PROMPTS)
}

impl Checkpoint {
    pub(super) fn source(&self) -> Result<String> {
        Ok(
            self.engineering.as_ref().context("engineering")?.view()["source_digest"]
                .as_str()
                .context("no source")?
                .to_owned(),
        )
    }
    pub(super) fn progress(&self) -> usize {
        self.index() + self.checks.assessments.len()
    }
    pub(super) fn dispatch_index(&self) -> usize {
        if self.index() == 7 && self.policy.artifact(Work::Frontend).is_none() {
            6
        } else {
            self.progress()
        }
    }
    pub(super) fn assessment_body(&self) -> Result<Value> {
        let spec = self.spec()?;
        let id = ROLES.get(self.progress()).context("finished")?;
        role(id)?;
        ensure!(self.checks.measurements.len() == 2);
        let prompts: Value = serde_json::from_str(PROMPTS)?;
        let system = format!(
            "{} {}",
            prompts["shared"].as_str().context("prompt")?,
            prompts[id].as_str().context("role")?
        );
        let c = &spec["contract"];
        let source = self.source()?;
        let input = json!({"role":id,"candidate":source,"scope":c["scope"],"examples":c["examples"],"fields":c["fields"],
            "answers":c["answers"],"layout":c["layout"],"action":c["action"],"validation":c["validation"],"api":c["api"],
            "frontend":spec["frontend"],"backend":spec["backend"],"measurements":self.checks.measurements,
            "passed":["create","edit","delete","restart","stale_write","invalid_input","api_recovery","keyboard","layout","contrast","reduced_motion"]});
        let enums = |v: Value| json!({"type":"string","enum":v});
        let mut options = c["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["id"].clone())
            .collect::<Vec<_>>();
        options.push(json!("none"));
        let schema = json!({"type":"object","additionalProperties":false,"required":["candidate","examples","location","expected"],"properties":{
            "candidate":enums(json!([source])),"location":enums(json!(["pass","headline","filter","total","index","unsupported"])),
            "expected":enums(json!(options)),"examples":{"type":"array","items":{"type":"object","additionalProperties":false,
              "required":["id","check"],"properties":{"id":enums(c["acceptance"].clone()),"check":enums(json!(["records","filter","total","layout","validation","unsupported"]))}}}}});
        let body = json!({"model":CLAUDE,"stream":false,"max_tokens":factorium_pilot::provider::MAX_OUTPUT,"system":system,
          "messages":[{"role":"user","content":input.to_string()}],
          "output_config":{"format":{"type":"json_schema","schema":schema}}});
        ensure!(body.to_string().len() <= 8192);
        Ok(body)
    }
    pub(super) fn assess(&mut self, id: &str, raw: &str) -> Result<String> {
        let a: Assessment = serde_json::from_str(raw)?;
        ensure!(id == ROLES[self.progress()]);
        ensure!(
            a.candidate == self.source()?,
            ReplyIssue::new("candidate", "Use the supplied candidate digest.")
        );
        let spec = self.spec()?;
        let c = &spec["contract"];
        ensure!(
            json!(a.examples.iter().map(|x| &x.id).collect::<Vec<_>>()) == c["acceptance"],
            ReplyIssue::new("examples", "Give every approved example ID in order.")
        );
        for (i, x) in a.examples.iter().enumerate() {
            let path = format!("examples[{i}].check");
            match x.check.as_str() {
                "records" | "layout" | "validation" => {}
                "unsupported" => ensure!(
                    a.location != "pass",
                    ReplyIssue::new(path, "A pass requires supported evidence.")
                ),
                "filter" | "total" => {
                    ensure!(
                        spec["frontend"][&x.check] != "none" || a.location == x.check,
                        ReplyIssue::new(
                            path,
                            "Use an available check or report the missing capability."
                        )
                    )
                }
                _ => anyhow::bail!(ReplyIssue::new(path, "Use a listed evidence check.")),
            }
        }
        let loc = a.location.as_str();
        match loc {
            "pass" | "unsupported" => ensure!(
                a.expected == "none",
                ReplyIssue::new("expected", "Use none for pass or unsupported.")
            ),
            "index" | "headline" | "filter" | "total" => {
                let owner = if loc == "index" {
                    "backend"
                } else {
                    "frontend"
                };
                ensure!(
                    spec[owner][loc] != a.expected,
                    ReplyIssue::new("expected", "A finding must change the current choice.")
                );
                ensure!(
                    (a.expected == "none" && loc != "headline")
                        || c["fields"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|f| f["id"] == a.expected
                                && (loc != "total" || f["kind"] == "number")),
                    ReplyIssue::new("expected", "Choose a valid target for this finding.")
                );
            }
            _ => anyhow::bail!(ReplyIssue::new(
                "location",
                "Use a supported finding location."
            )),
        }
        let ticket = self.ticket.take().context("no assessment")?;
        ensure!(
            ticket.work
                == if id == "automation" {
                    Work::Automation
                } else {
                    Work::Review
                }
        );
        let output = hash(serde_json::to_vec(&a)?);
        self.apply(Event::Complete(
            ticket,
            Outcome::Passed(engineering::digest(&a)),
        ))?;
        self.checks.assessments.push(a);
        Ok(output)
    }
    pub(super) fn verdict(&mut self, t: Ticket) -> Result<()> {
        let spec = self.spec()?;
        let source = self.source()?;
        ensure!(
            self.checks.measurements.len() == 2
                && self.checks.assessments.len() == 2
                && self
                    .checks
                    .assessments
                    .iter()
                    .all(|a| a.candidate == source)
        );
        self.apply(Event::Claim(t.clone(), policy::Authority::Personal))?;
        self.ticket = None;
        let mut findings = self
            .checks
            .assessments
            .iter()
            .filter(|a| a.location != "pass");
        let Some(a) = findings.next() else {
            self.apply(Event::Complete(
                t,
                Outcome::Passed(engineering::digest(&self.checks)),
            ))?;
            self.next();
            return Ok(());
        };
        if a.location == "unsupported"
            || findings.any(|other| other.location != a.location || other.expected != a.expected)
        {
            self.phase(Phase::Blocked, "assessment_conflict");
            return Ok(());
        }
        if self.checks.repair.is_some() || self.repairs == 0 {
            let reason = if self.checks.repair.is_some() {
                "repeat_defect"
            } else {
                "repair_unfunded"
            };
            self.phase(Phase::Blocked, reason);
            return Ok(());
        }
        let (owner, id, reproduce) = match a.location.as_str() {
            "index" => (
                policy::Owner::Backend,
                "backend",
                "Inspect the migration lookup index",
            ),
            "filter" => (
                policy::Owner::Frontend,
                "frontend",
                "Add a sample and inspect the filter label",
            ),
            "total" => (
                policy::Owner::Frontend,
                "frontend",
                "Save two samples and inspect their total",
            ),
            _ => (
                policy::Owner::Frontend,
                "frontend",
                "Save the sample and inspect the record heading",
            ),
        };
        let finding = json!({"candidate":source,"role":id,"location":a.location,"observed":spec[id][&a.location],"expected":a.expected,"reproduce":reproduce,"previous":spec[id]});
        self.apply(Event::Complete(
            t,
            Outcome::Defect {
                owner,
                finding: engineering::digest(&finding),
            },
        ))?;
        self.engineering.as_mut().unwrap().invalidate(id);
        self.invalidate_repair(id, self.updated);
        self.checks.repair = Some(finding);
        self.checks.previous = std::mem::take(&mut self.checks.assessments);
        self.checks.measurements.clear();
        self.checks.restore_proof = None;
        self.next();
        Ok(())
    }
}

// Never hold the session lock over Docker, PostgreSQL or Chrome.
pub(super) async fn advance(app: &Arc<App>, grant: &str) -> Result<bool> {
    let (rev, root, spec, source, parent) = {
        let mut s = app.session.lock().await;
        let mut c = s.check_grant(grant)?;
        if c.scope != Scope::Verify {
            return Ok(false);
        }
        if c.route.is_some() && !matches!(c.task().as_deref(), Some("tool.checks" | "tool.verdict"))
        {
            return Ok(false);
        }
        let t = if let Some(t) = &c.ticket {
            t.clone()
        } else if let Next::Work(t) = c.policy.next() {
            t
        } else {
            return Ok(false);
        };
        if t.work == Work::HostVerdict {
            c.verdict(t)?;
            if c.policy.artifact(Work::HostVerdict).is_some() && c.route.is_some() {
                c.host_step(
                    "tool.verdict",
                    hash(json!(c.checks).to_string()),
                    s.apps.now(),
                )?;
                c.next();
            }
            if c.policy.artifact(Work::HostVerdict).is_some() && s.prepare_records(&mut c).is_err()
            {
                c.phase(Phase::Blocked, "migration_conflict");
            }
            s.save_app(c)?;
            return Ok(true);
        }
        if t.work != Work::LocalChecks {
            return Ok(false);
        }
        if c.ticket.is_none() {
            c.apply(Event::Claim(t, policy::Authority::Personal))?;
        }
        let args = (
            c.revision + 1,
            s.ledger.dir.clone(),
            c.spec()?,
            c.source()?,
            c.checks.parent.clone(),
        );
        c.reason = "verifying".into();
        s.save_app(c)?;
        args
    };
    let owner = app.clone();
    let permit = grant.to_owned();
    let measured = tokio::task::spawn_blocking(move || {
        verify(&root, &spec, &source, parent, || {
            let c = owner.session.blocking_lock().check_grant(&permit)?;
            ensure!(c.revision == rev);
            Ok(())
        })
    })
    .await?;
    let mut s = app.session.lock().await;
    let mut c = s.check_grant(grant)?;
    ensure!(c.revision == rev);
    let ticket = c.ticket.take().context("local checks")?;
    match measured {
        Ok(mut m) => {
            if c.route.as_ref().is_some_and(|r| r.options.performance) {
                if !m
                    .iter()
                    .all(|sample| sample.startup_ms.is_some_and(|t| t <= 60000))
                {
                    c.apply(Event::Complete(ticket, Outcome::Failed))?;
                    c.checks.measurements = m;
                    c.phase(Phase::Failed, "startup_target");
                    s.save_app(c)?;
                    return Ok(true);
                }
            } else {
                for sample in &mut m {
                    sample.startup_ms = None;
                }
            }
            if c.route.as_ref().is_some_and(|r| r.options.migration) {
                if s.rehearse_restore(&c).is_err() {
                    c.apply(Event::Complete(ticket, Outcome::Failed))?;
                    c.phase(Phase::Blocked, "migration_conflict");
                    s.save_app(c)?;
                    return Ok(true);
                }
                c.checks.restore_proof = Some(c.source()?);
            }
            c.apply(Event::Complete(
                ticket,
                Outcome::Passed(engineering::digest(&m)),
            ))?;
            c.host_step("tool.checks", hash(json!(m).to_string()), s.apps.now())?;
            c.checks.measurements = m;
            c.next();
        }
        Err(_) => {
            c.apply(Event::Complete(ticket, Outcome::Failed))?;
            c.phase(Phase::Failed, "local_checks_failed");
        }
    }
    s.save_app(c)?;
    Ok(true)
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Parent {
    pub(super) run: String,
    pub(super) revision: u64,
    pub(super) folder: String,
    pub(super) source: String,
    pub(super) project: String,
    pub(super) rows: String,
}
