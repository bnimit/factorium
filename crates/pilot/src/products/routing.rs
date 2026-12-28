//! Local, side-effect free routing for one advisory request. The grant binds the
//! complete quote. A worker may only use its exact model and serialized body.
use super::*;
use crate::Tariff;
use factorium_domain::agent::{RouteV1, TurnRequestV1};
use factorium_pilot::provider::MAX_OUTPUT;
use settings::{Class, Routing};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    region: String,
    data_class: String,
    available: bool,
    valid_until: u64,
    stream: bool,
    schema: String,
    max_request_bytes: usize,
    max_output_tokens: u64,
}
impl Model {
    fn permits(&self, region: &str, bytes: usize) -> Result<(), &'static str> {
        if !self.available {
            return Err("unavailable");
        }
        if self.valid_until <= now() {
            return Err("expired_tariff");
        }
        if self.region != region {
            return Err("region");
        }
        if self.data_class != "product_advice" {
            return Err("data_class");
        }
        if self.schema != "product-advice.v1" {
            return Err("schema");
        }
        if !self.stream {
            return Err("stream");
        }
        if self.max_output_tokens < MAX_OUTPUT {
            return Err("output");
        }
        if bytes > self.max_request_bytes {
            return Err("context");
        }
        Ok(())
    }
    pub(super) fn fresh(&self) -> bool {
        self.valid_until > now()
    }
}

pub(super) struct Offer {
    pub tariff: Tariff,
    pub selection: Value,
    pub body: Value,
}
struct Candidate<'a> {
    tariff: &'a Tariff,
    class: Class,
    maximum: i64,
    body: Value,
    bytes: usize,
    expires: u64,
}
impl Candidate<'_> {
    fn rank(&self, mode: Routing, target: Class) -> (i64, i64, &str) {
        let tier = self.class as u8;
        let distance = i64::from(tier.abs_diff(target as u8));
        let cost = self.maximum;
        let name = self.tariff.model.as_str();
        match mode {
            Routing::Balanced => (distance, cost, name),
            Routing::Economy => (cost, distance, name),
            Routing::Quality => (-i64::from(tier), cost, name),
        }
    }
}

pub(super) fn choose(
    app: &App,
    policy: &agents::Policy,
    settings: &Settings,
    route: &RouteV1,
    request: &TurnRequestV1,
    ceiling: i64,
) -> Result<Offer, &'static str> {
    let offer = quote(app, policy, settings, route, request, ceiling)?;
    settings
        .transport(app, &offer.tariff)
        .map_err(|_| "missing_key")?;
    Ok(offer)
}

// A quote has no send authority. The offline rehearsal never opens a connection.
pub(super) fn quote(
    app: &App,
    policy: &agents::Policy,
    settings: &Settings,
    route: &RouteV1,
    request: &TurnRequestV1,
    ceiling: i64,
) -> Result<Offer, &'static str> {
    let choice = settings.agents.get(&route.agent);
    let pinned = choice.and_then(|c| c.model.as_deref());
    if choice
        .and_then(|c| c.provider.as_ref())
        .is_some_and(|p| p != &route.provider)
        || matches!((pinned,route.model.as_deref()), (Some(a),Some(b)) if a!=b)
        || pinned.is_some_and(|m| {
            !app.policy
                .tariffs
                .iter()
                .any(|t| t.model == m && t.provider == route.provider)
        })
    {
        return Err("override_conflict");
    }
    let selected = pinned.or(route.model.as_deref());
    let (target, task) = settings::complexity(&route.agent, &json!({"evidence":request.goal}));
    let mut candidates = Vec::new();
    let mut reasons = std::collections::BTreeSet::new();
    for tariff in app
        .policy
        .tariffs
        .iter()
        .filter(|t| t.provider == route.provider && selected.is_none_or(|m| t.model == m))
    {
        let eligible = || {
            let profile = policy.models.get(&tariff.model).ok_or("unapproved_model")?;
            let body = tariff.turn_body(request).map_err(|_| "context")?;
            let bytes = body.to_string().len();
            profile.permits(&app.policy.region, bytes)?;
            let maximum = tariff.maximum().map_err(|_| "tariff")?;
            if maximum > ceiling {
                return Err("budget");
            }
            Ok(Candidate {
                tariff,
                body,
                bytes,
                maximum,
                class: app.policy.tier(tariff),
                expires: profile.valid_until,
            })
        };
        match eligible() {
            Ok(item) => candidates.push(item),
            Err(reason) => {
                reasons.insert(reason);
            }
        }
    }
    if candidates.is_empty() {
        return Err(match reasons.len() {
            0 => "unapproved_model",
            1 => reasons.pop_first().unwrap(),
            _ => "no_eligible_model",
        });
    }
    candidates.sort_by(|a, b| {
        a.rank(settings.routing, target)
            .cmp(&b.rank(settings.routing, target))
    });
    let shortlist: Vec<_> = candidates
        .iter()
        .map(|c| json!({"model":c.tariff.model,"class":c.class,"maximum":c.maximum}))
        .collect();
    let best = candidates.remove(0);
    let reason = if pinned.is_some() {
        "Agent model override"
    } else if selected.is_some() {
        "Requested model"
    } else {
        match settings.routing {
            Routing::Economy => "Lowest maximum cost",
            Routing::Balanced => "Closest eligible model class",
            Routing::Quality => "Highest eligible model class",
        }
    };
    let selection = json!({
        "mode":settings.routing,"target":target,"task":task,"reason":reason,
        "shortlist":shortlist,"provider":route.provider,"model":best.tariff.model,
        "class":best.class,"ceiling":ceiling,"maximum":best.maximum,"valid_until":best.expires,
        "estimate":best.tariff.turn_estimate(best.bytes)
    });
    Ok(Offer {
        tariff: best.tariff.clone(),
        selection,
        body: best.body,
    })
}

/// Preview one eligible route. This does not create a grant or open a transport.
pub(crate) fn recommendation(
    app: &App,
    settings: &Settings,
    agent: &str,
    ceiling: i64,
    goal: &str,
) -> Option<Value> {
    let p = app.policy.products.as_ref()?;
    let policy = p.agents.as_ref()?;
    let choice = settings.agents.get(agent);
    let pin = p.work_model.clone().or_else(|| {
        (policy.models.len() == 1).then(|| policy.models.keys().next().unwrap().clone())
    });
    let wanted = pin
        .as_ref()
        .or_else(|| choice.and_then(|c| c.model.as_ref()));
    let provider = if let Some(model) = wanted {
        app.policy
            .tariffs
            .iter()
            .find(|t| t.model == *model)?
            .provider
            .clone()
    } else {
        choice
            .and_then(|c| c.provider.clone())
            .unwrap_or_else(|| "openai".into())
    };
    let route = RouteV1 {
        agent: agent.into(),
        provider,
        model: pin.clone(),
        source_task: None,
        module: None,
        expected_revision: 0,
        parent: None,
    };
    let request = TurnRequestV1 {
        module: None,
        agent: agent.into(),
        goal: goal.into(),
        excluded: String::new(),
        instruction: String::new(),
        previous: None,
    };
    let mut v = choose(app, policy, settings, &route, &request, ceiling)
        .ok()?
        .selection;
    if pin.is_some() {
        v["reason"] = json!("Pinned trial model");
    }
    let mut summary = json!({});
    for key in [
        "model",
        "provider",
        "reason",
        "class",
        "maximum",
        "valid_until",
        "mode",
        "target",
    ] {
        summary[key] = v[key].clone();
    }
    Some(summary)
}

// Deployment-pinned evaluation results, never caller-supplied model choices.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductGate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) evaluator: Option<verification::TrialEvaluator>,
    pub(super) keys: factorium_pilot::provider::trial::ProductKeys,
    binding: String,
    epoch: u64,
    until: u64,
    ceiling: i64,
    measurements: Vec<Measurement>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Measurement {
    role: String,
    model: String,
    passed: u32,
    total: u32,
    report: String,
}

impl ProductGate {
    pub(super) fn valid(&self) -> bool {
        self.keys.valid()
            && self.evaluator.as_ref().is_none_or(|e| {
                self.keys.independent(&e.key)
                    && candidate::digest(&e.suite)
                    && candidate::digest(&e.harness)
            })
            && self.ceiling > 0
            && self.epoch > 0
            && uuid(&self.binding)
            && !self.measurements.is_empty()
            && self.measurements.iter().all(|m| {
                m.total > 0
                    && m.passed <= m.total
                    && candidate::digest(&m.report)
                    && factorium_domain::catalog::role(&m.role).is_ok()
            })
    }
}

pub(super) async fn trial_routes(s: &mut Session<'_>, r: &Value) -> Api<Value> {
    let p = &s.app.policy;
    let mut routes = json!({});
    let input = json!({"evidence":field(r,"summary")?});
    let gate = p.products.as_ref().and_then(|p| p.trial_gate.as_ref());
    for role in [
        "intake",
        "market",
        "research",
        "product",
        "feasibility",
        "design",
        "lead",
        "backend",
        "frontend",
        "integration",
        "review",
        "automation",
        "uat",
        "docs",
        "release",
    ] {
        let prompt = prompts::active(s, role).await?.0;
        let (class, why) = settings::complexity(role, &input);
        let mut route =
            json!({"class":class,"reason":why,"prompt":prompt,"model":null,"maximum":0});
        if let Some(g) = gate.filter(|g| g.until > now()) {
            let best = g
                .measurements
                .iter()
                .filter(|m| m.role == role && m.total == m.passed)
                .filter_map(|m| {
                    let t = p
                        .tariffs
                        .iter()
                        .find(|t| t.model == m.model && p.tier(t) == class)?;
                    Some((t.maximum().ok()?, t, m))
                })
                .min_by_key(|(price, t, _)| (*price, &t.model));
            if let Some((price, t, m)) = best {
                route = json!({"class":class,"reason":why,"prompt":prompt,"model":t.model,"provider":t.provider,
                  "region":p.region,"maximum":price,"tariff":hash(json!(t).to_string()),"binding":g.binding,
                  "epoch":g.epoch,"measurement":hash(json!(m).to_string()),"until":g.until});
            }
        }
        routes[role] = route;
    }
    Ok(routes)
}

pub(super) fn ceiling(app: &App) -> i64 {
    app.policy
        .products
        .as_ref()
        .and_then(|p| p.trial_gate.as_ref())
        .map_or(0, |g| g.ceiling.min(app.policy.cap_micros))
}

pub(super) async fn local_routes(s: &mut Session<'_>) -> Api<Value> {
    use factorium_pilot::provider::product_turn::{ROLES, responses};
    let mut prompts = json!({});
    for role in ROLES {
        prompts[role] = json!(super::prompts::active(s, role).await?.0);
    }
    #[cfg(debug_assertions)]
    let renderer = hash(include_str!(
        "../../../../apps/console/src/products/LocalSketch.tsx"
    ));
    #[cfg(debug_assertions)]
    let verifier = hash(concat!(
        include_str!("../../../../apps/console/local-observer.mjs"),
        include_str!("../../../../tools/visual_checks.py"),
        include_str!("../../../../apps/console/package-lock.json"),
        include_str!("../../../../fixtures/local-build/sources.json")
    ));
    #[cfg(not(debug_assertions))]
    let (renderer, verifier) = ("", "");

    Ok(
        json!({"model":"offline-fixture","catalog":hash(responses().map_err(|_|BAD)?.to_string()),
        "prompts":prompts,"generation":s.generation,"policy":s.app.pin,
        "renderer":renderer,"verifier":verifier}),
    )
}
