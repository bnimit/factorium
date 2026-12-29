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
    // The current host measures contrast and width. A latency SLA or restore
    // rehearsal requires independent observations before a claim can be made.
    ensure!(
        !r.options.performance && !r.options.migration,
        "missing measurements"
    );
    for id in ["uat", "docs", "marketing"] {
        if id == "marketing" && !r.options.copy {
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
