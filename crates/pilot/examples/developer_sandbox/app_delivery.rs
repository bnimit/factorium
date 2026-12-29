//! Creator evidence is bound to a checked candidate. No release capabilities.
use super::*;
use factorium_pilot::provider::specialists;

pub(super) fn prepare(c: &Checkpoint) -> Result<Value> {
    let r = c.route.as_ref().context("route")?;
    let source = c.source()?;
    let checks = json!(c.checks);
    ensure!(
        r.state.pending.is_none()
            && c.checks.baseline.is_some()
            && c.policy.artifact(Work::HostVerdict).is_some()
    );
    ensure!(
        r.state.done.get("tool.assemble") == Some(&source)
            && r.plan.nodes.keys().all(|k| r.state.done.contains_key(k))
    );
    ensure!(
        checks["measurements"]
            .as_array()
            .is_some_and(|m| m.len() == 2)
            && checks["assessments"]
                .as_array()
                .is_some_and(|a| a.len() == 2
                    && a.iter()
                        .all(|v| v["candidate"] == source && v["location"] == "pass"))
    );
    if r.options.performance {
        ensure!(
            checks["measurements"]
                .as_array()
                .context("measurements")?
                .iter()
                .all(|m| m["startup_ms"].as_u64().is_some_and(|ms| ms <= 60000))
        );
    }
    if r.options.migration {
        ensure!(c.checks.restore_proof.as_ref() == Some(&source) && c.checks.parent.is_some());
    }
    for id in [
        "uat",
        "docs",
        "marketing",
        "security.review",
        "performance.review",
        "release",
    ] {
        if !r.plan.nodes.contains_key(id) {
            ensure!(!matches!(id, "uat" | "docs"));
            continue;
        }
        let report = r.outputs.get(id).context("missing evidence")?;
        let (assignment, _) = c.packet(id)?;
        let artifact = specialists::validate(&assignment, &report.to_string())?;
        ensure!(artifact.decision == specialists::Decision::Proceed);
    }
    let spec = c.spec()?;
    Ok(
        json!({"source":source,"title":spec["contract"]["title"],"examples":spec["contract"]["examples"],
 "guide":r.outputs["docs"],"walkthrough":r.outputs["uat"],
 "draft":if r.options.copy {Some(&r.outputs["marketing"])}else{None},
 "storage":"Preview records stay on this computer. Use fictional entries. Changes copy compatible fields to a separate store.",
 "rollback":"Close the preview before restoring the previous version. Restore is available only while both stores still match the saved versions."}),
    )
}
