use super::*;
use factorium_domain::adaptive::{
    Facts, Outcome as Goal, Plan, Risk, compile,
    schedule::{self, Snapshot},
};
pub(super) const VERSION: &str = "app_run.v2";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Options {
    pub performance: bool,
    pub copy: bool,
    pub migration: bool,
    pub prompts: std::collections::BTreeMap<String, String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Route {
    pub plan: Plan,
    pub state: Snapshot,
    pub options: Options,
    pub base: usize,
    pub parent: Option<String>,
    pub outputs: std::collections::BTreeMap<String, Value>,
}
impl Route {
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
            plan,
            state: Snapshot::default(),
            options: o,
            base: 0,
            parent: None,
            outputs: Default::default(),
        };
        if let Some(before) = &self.route {
            ensure!(
                self.proposal_ticket().is_some()
                    && scope == Scope::Verify
                    && before.parent.is_none()
            );
            route.base = self.calls();
            route.parent = Some(before.plan.digest.clone());
            route.state = before.state.clone();
        }
        self.schema = VERSION.into();
        self.route = Some(route);
        Ok(())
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
            extras: self.corrections_left(),
            funds: i64::MAX,
        };
        let quote = schedule::forecast(&r.plan, &r.state, &rates)
            .map_err(|e| anyhow::anyhow!("route blocked {e:?}"))?;
        ensure!(self.repairs == 0 && self.calls() + quote.calls <= 26);
        Ok((quote.maximum, (quote.maximum - available).max(0)))
    }
}
