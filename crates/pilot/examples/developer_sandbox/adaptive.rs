use super::*;
use factorium_domain::adaptive::{
    Facts, Outcome as Goal, Plan, Risk, compile,
    schedule::{self, Snapshot},
};
pub(super) const VERSION: &str = "app_run.v2";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Options {
    pub data_class: Option<Risk>,
    pub repair: bool,
    pub performance: bool,
    pub copy: bool,
    pub migration: bool,
    pub prompts: std::collections::BTreeMap<String, String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Route {
    pub plan: Plan,
    #[serde(default)]
    pub authorized: String,
    #[serde(default)]
    facts: Option<Facts>,
    #[serde(default)]
    pub version: String,
    pub state: Snapshot,
    pub options: Options,
    pub base: usize,
    pub parent: Option<String>,
    pub outputs: std::collections::BTreeMap<String, Value>,
}
fn revision(o: &Options) -> String {
    hash(
        json!([
            factorium_domain::adaptive::policy_version(),
            specialists::version(),
            discovery::version(),
            engineering::version(),
            app_checks::version(),
            o
        ])
        .to_string(),
    )
}
impl Route {
    pub fn current(&self) -> bool {
        let Some(f) = &self.facts else { return false };
        let refinement = self
            .outputs
            .get("lead")
            .filter(|v| v["decision"] == "frontend_first")
            .map(|_| factorium_domain::adaptive::Proposal::order("frontend", "backend"));
        self.version == revision(&self.options)
            && compile(f, None).is_ok_and(|p| p.digest == self.authorized)
            && compile(f, refinement.as_ref()).is_ok_and(|p| p == self.plan)
    }

    pub fn next(&self) -> Option<String> {
        schedule::ready(&self.plan, &self.state)
            .into_iter()
            .min_by_key(|k| {
                (
                    self.plan.nodes[k].phase,
                    ROLES.iter().position(|id| id == k).unwrap_or(20),
                )
            })
    }
}
impl Checkpoint {
    pub(super) fn enable_route(&mut self, scope: Scope, o: Options) -> Result<()> {
        let goal = match scope {
            Scope::Discovery => Goal::Discovery,
            Scope::Proposal => Goal::Proposal,
            Scope::Build => Goal::Source,
            Scope::Verify => Goal::Verify,
            Scope::Full => anyhow::bail!("unsupported route"),
        };
        let subject = hash(
            json!([
                self.note,
                self.feedback,
                self.policy.answer(),
                o.repair,
                self.policy.autonomy(),
                self.prompt_version,
                factorium_pilot::provider::specialists::version(),
                engineering::version(),
                app_checks::version()
            ])
            .to_string(),
        );
        let mut facts = Facts::new(&self.project, &subject, goal);
        facts.risk = if o.migration {
            Risk::Migration
        } else {
            Risk::Local
        };
        facts.performance = o.performance;
        facts.copy = o.copy;
        facts.prompts = o
            .prompts
            .iter()
            .map(|(k, v)| (k.clone(), hash(v)))
            .collect();
        let plan = compile(&facts, None).map_err(|_| anyhow::anyhow!("route admission"))?;
        let mut route = Route {
            version: revision(&o),
            authorized: plan.digest.clone(),
            facts: Some(facts),
            plan,
            state: Snapshot::default(),
            options: o,
            base: 0,
            parent: None,
            outputs: Default::default(),
        };
        if let Some(before) = &self.route {
            ensure!(before.current());
            ensure!(
                (self.proposal_ticket().is_some() && matches!(scope, Scope::Verify | Scope::Build)
                    || self.scope == Scope::Discovery && scope == Scope::Proposal)
                    && before.parent.is_none()
            );
            if matches!(scope, Scope::Verify | Scope::Build) {
                route.base = self.calls();
                route.parent = Some(before.plan.digest.clone());
            }
            route.state = before.state.clone();
        }
        self.schema = VERSION.into();
        self.route = Some(route);
        Ok(())
    }
    pub(super) fn call_seconds(&self) -> u64 {
        if self.route.is_some() && self.repairs == 1 {
            25
        } else {
            CALL_SECONDS
        }
    }
    pub(super) fn stage_calls(&self) -> usize {
        self.calls()
            .saturating_sub(self.route.as_ref().map_or(0, |r| r.base))
    }
    pub(super) fn route_cost(&self, rate: i64, available: i64, now: u64) -> Result<(i64, i64)> {
        let r = self.route.as_ref().context("missing route")?;
        let seconds = if self.started == 0 {
            RUN_SECONDS
        } else {
            self.deadline.saturating_sub(now)
        };
        let rates = schedule::Rates {
            call: rate,
            slots: MAX_CALLS.saturating_sub(self.stage_calls()),
            seconds,
            extras: self.corrections_left() + self.repair_calls(),
            funds: i64::MAX,
        };
        let quote = schedule::forecast_stage(
            &r.plan,
            &r.state,
            &rates,
            self.call_seconds(),
            self.repair_calls() > 0,
        )
        .map_err(|e| anyhow::anyhow!("route blocked {e:?}"))?;
        ensure!(self.calls() + quote.calls <= 26);
        Ok((quote.maximum, (quote.maximum - available).max(0)))
    }
}

use factorium_pilot::provider::specialists::{self, Assignment, Decision};
impl Checkpoint {
    pub(super) fn task(&self) -> Option<String> {
        let r = self.route.as_ref()?;
        r.state.pending.clone().or_else(|| r.next())
    }
    pub(super) fn specialist(&self) -> Option<String> {
        let id = self.task()?;
        let r = self.route.as_ref()?;
        let role = r.plan.nodes.get(&id)?.role.as_deref()?;
        (!ROLES.contains(&role)).then_some(id)
    }
    pub(super) fn packet(&self, task: &str) -> Result<(Assignment, Value)> {
        let route = self.route.as_ref().context("route")?;
        let node = route.plan.nodes.get(task).context("task")?;
        let id = node.role.as_deref().context("role")?;
        if id == "insights" {
            let p = self.checks.parent.as_ref().context("accepted version")?;
            let ctx = json!({"observations":self.note,"examples":["OBS1"],"candidate":p.source,"plan":route.plan.digest});
            return Ok((Assignment::new(id, &ctx)?, ctx));
        }
        let e = self.engineering.as_ref().context("contract")?.view();
        let contract = &e["contract"];
        let inputs: std::collections::BTreeMap<_, _> = node
            .after
            .iter()
            .map(|k| Ok((k, route.state.done.get(k).context("prerequisite")?)))
            .collect::<Result<_>>()?;
        let mut context = json!({"title":contract["title"],"examples":contract["examples"],"fields":contract["fields"],"scope":contract["scope"],"api":contract["api"],"storage":contract["storage"],"task":task,"inputs":inputs,"plan":route.plan.digest,"candidate":e["source_digest"]});
        if node.phase >= 8 {
            context["frontend"] = e["frontend"].clone();
            context["backend"] = e["backend"].clone();
        }
        if node.phase >= 11 {
            context["measurements"] = json!(self.checks)["measurements"].clone();
        }
        if id == "performance" {
            context["target"] = json!(
                "Local worker startup at most 60000 ms each. Compare initial baseline to restart on this host only. Before build define checks. After build require both host measurements."
            );
        }
        if matches!(id, "security" | "release") {
            context["boundary"] = json!(
                "Fictional rows only. Private local copy. Match fields by label and type. No publication. Before build specify controls. After build require a reversible record mapping."
            );
            if node.phase >= 11 {
                context["reversible_mapping_checked"] = json!(
                    self.checks.restore_proof.is_some()
                        && self.checks.restore_proof.as_ref() == Some(&self.source()?)
                );
            }
        }
        if id == "qa" {
            context["architecture"] = route
                .outputs
                .get("lead")
                .context("missing architecture")?
                .clone();
        }
        Ok((Assignment::new(id, &context)?, context))
    }
    pub(super) fn specialist_request(&self, task: &str) -> Result<Value> {
        let (a, ctx) = self.packet(task)?;
        specialists::request(&a, &ctx)
    }
    pub(super) fn specialist_reply(&mut self, task: &str, payload: &str) -> Result<bool> {
        let (a, _) = self.packet(task)?;
        let report = specialists::validate(&a, payload)?;
        let block = report.decision == Decision::Block;
        let route = self.route.as_mut().context("route")?;
        ensure!(route.state.pending.as_deref() == Some(task));
        if report.decision == Decision::FrontendFirst {
            ensure!(task == "lead");
            let order = factorium_domain::adaptive::Proposal::order("frontend", "backend");
            let refined =
                compile(route.facts.as_ref().context("facts")?, Some(&order)).map_err(|_| {
                    ReplyIssue::new("decision", "Use only an approved branch ordering.")
                })?;
            ensure!(
                refined.roles == route.plan.roles
                    && refined.nodes.keys().eq(route.plan.nodes.keys())
            );
            route.plan = refined;
        }
        route.outputs.insert(task.into(), json!(report));
        Ok(block)
    }
    pub(super) fn host_step(&mut self, id: &str, reference: String, now: u64) -> Result<()> {
        if let Some(r) = &mut self.route {
            ensure!(r.next().as_deref() == Some(id), "unexpected tool");
            r.state.record(id, "complete", &reference, now, 0);
        }
        Ok(())
    }
    pub(super) fn build_gate(&mut self, now: u64) -> Result<()> {
        if self.task().as_deref() != Some("gate.build") {
            return Ok(());
        }
        ensure!(matches!(self.policy.next(),Next::Work(t) if t.work==Work::Frontend));
        let r = self.route.as_ref().context("route")?;
        ensure!(r.outputs.contains_key("lead") && r.outputs.contains_key("qa"));
        let subject = hash(
            json!([
                r.plan.digest,
                r.outputs,
                self.policy.artifact(Work::Contract)
            ])
            .to_string(),
        );
        self.host_step("gate.build", subject, now)
    }
    pub(super) fn attach_plan(&self, body: &mut Value) -> Result<()> {
        if let Some(r) = &self.route {
            let mut v: Value =
                serde_json::from_str(body["messages"][0]["content"].as_str().context("input")?)?;
            let role = v["role"].as_str().context("role")?;
            if matches!(role, "frontend" | "backend") {
                v["architecture"] = r
                    .outputs
                    .get("lead")
                    .context("missing architecture")?
                    .clone();
                v["test_plan"] = r.outputs.get("qa").context("missing test plan")?.clone();
            } else if role == "automation" {
                v["test_plan"] = r.outputs.get("qa").context("missing test plan")?.clone();
            }
            body["messages"][0]["content"] = json!(v.to_string());
            ensure!(body.to_string().len() <= 8192, "task input exceeds grant");
        }
        Ok(())
    }
}

impl Checkpoint {
    pub(super) fn revise_route(&mut self, now: u64) -> Result<()> {
        if let Some(old) = self.route.take() {
            ensure!(old.current());
            ensure!(old.parent.is_none());
            self.enable_route(self.scope, old.options)?;
            let r = self.route.as_mut().context("plan")?;
            r.state = old.state;
            for id in ROLES.iter().skip(self.artifacts.len()) {
                if let Some(digest) = r.state.done.remove(*id) {
                    r.state.record(id, "superseded", &digest, now, 0);
                }
            }
        }
        Ok(())
    }
    pub(super) fn invalidate_repair(&mut self, owner: &str, now: u64) {
        if let Some(r) = &mut self.route {
            for (id, node) in &r.plan.nodes {
                if id == owner || node.phase >= 8 {
                    if let Some(digest) = r.state.done.remove(id) {
                        r.state.record(id, "superseded", &digest, now, 0);
                    }
                    r.outputs.remove(id);
                }
            }
        }
    }
}
impl Checkpoint {
    pub(super) fn observe_version(&mut self, p: app_checks::Parent) -> Result<()> {
        let subject = hash(json!([p, self.note, specialists::version()]).to_string());
        self.project = p.project.clone();
        let mut facts = Facts::new(&self.project, &subject, Goal::Observation);
        facts.consent = true;
        facts.accepted = true;
        facts.risk = Risk::Local;
        let plan = compile(&facts, None).map_err(|_| anyhow::anyhow!("follow-up"))?;
        self.schema = VERSION.into();
        self.route = Some(Route {
            version: revision(&Options::default()),
            authorized: plan.digest.clone(),
            facts: Some(facts),
            plan,
            state: Snapshot::default(),
            options: Options::default(),
            base: 0,
            parent: Some(p.source.clone()),
            outputs: Default::default(),
        });
        self.checks.parent = Some(p);
        Ok(())
    }
}
