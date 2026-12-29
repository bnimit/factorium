//! Host-owned readiness, claims and integer worst-case accounting.
use super::*;
pub type TaskId = String;
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub done: Map<TaskId, String>,
    pub pending: Option<TaskId>,
    pub events: Vec<Event>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub task: TaskId,
    pub at: u64,
    pub state: String,
    pub reference: String,
    pub micros: i64,
}
pub fn ready(plan: &Plan, s: &Snapshot) -> Vec<TaskId> {
    let mut pending: Vec<_> = plan
        .nodes
        .iter()
        .filter(|(id, n)| {
            !s.done.contains_key(*id)
                && n.after.iter().all(|d| s.done.contains_key(d))
                && (s.pending.is_none() || n.role.is_none())
        })
        .collect();
    pending.sort_by_key(|(id, n)| (n.phase, *id));
    pending.into_iter().map(|(k, _)| k.clone()).collect()
}
impl Snapshot {
    pub fn claim(&mut self, p: &Plan, id: &str, effect: &str, now: u64) -> Result<(), RouteError> {
        if !ready(p, self).iter().any(|k| k == id)
            || p.nodes[id].role.is_none()
            || self.events.iter().any(|e| e.reference == effect)
        {
            return Err(RouteError::Authority);
        }
        self.pending = Some(id.into());
        self.record(id, "claimed", effect, now, 0);
        Ok(())
    }
    pub fn record(&mut self, id: &str, state: &str, reference: &str, at: u64, micros: i64) {
        if state == "complete" {
            self.done.insert(id.into(), reference.into());
        }
        if state != "claimed" && self.pending.as_deref() == Some(id) {
            self.pending = None;
        }
        self.events.push(Event {
            task: id.into(),
            at,
            state: state.into(),
            reference: reference.into(),
            micros,
        });
    }
}
pub struct Rates {
    pub call: i64,
    pub funds: i64,
    pub slots: usize,
    pub seconds: u64,
    pub extras: usize,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub enum Shortfall {
    Calls(usize),
    Time(u64),
    Funds(i64),
    Invalid,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Quote {
    pub calls: usize,
    pub maximum: i64,
    pub seconds: u64,
}
pub fn forecast(p: &Plan, s: &Snapshot, r: &Rates) -> Result<Quote, Shortfall> {
    forecast_stage(p, s, r, 30, false)
}
pub fn forecast_stage(
    p: &Plan,
    s: &Snapshot,
    r: &Rates,
    call_seconds: u64,
    repeat_checks: bool,
) -> Result<Quote, Shortfall> {
    if !matches!(call_seconds, 25 | 30) {
        return Err(Shortfall::Invalid);
    }
    let work = p
        .nodes
        .iter()
        .filter(|(k, n)| !s.done.contains_key(*k) && n.role.is_some())
        .count();
    let calls = work.checked_add(r.extras).ok_or(Shortfall::Invalid)?;
    if calls > r.slots {
        return Err(Shortfall::Calls(calls - r.slots));
    }
    if r.call <= 0 || r.funds < 0 || r.slots > 13 {
        return Err(Shortfall::Invalid);
    }
    // Include the isolated worker and two browser probes in addition to transport.
    let probes = p.nodes.contains_key("tool.checks") && !s.done.contains_key("tool.checks");
    let seconds =
        calls as u64 * call_seconds + 120 * (u64::from(probes) + u64::from(repeat_checks));
    if seconds > r.seconds {
        return Err(Shortfall::Time(seconds - r.seconds));
    }
    let maximum = r.call.checked_mul(calls as i64).ok_or(Shortfall::Invalid)?;
    if maximum > r.funds {
        return Err(Shortfall::Funds(maximum - r.funds));
    }
    Ok(Quote {
        calls,
        maximum,
        seconds,
    })
}
