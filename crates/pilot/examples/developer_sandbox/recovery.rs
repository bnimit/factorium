//! One short-lived, non-executable copy of the latest answer.
use super::*;
use factorium_domain::agent::{ProposalV1, TurnResultV1};
use factorium_pilot::provider::sandbox::SandboxReply;

pub struct Attempt {
    id: String,
    pub meta: Value,
    answer: Option<Zeroizing<String>>,
}

fn validate(value: &str) -> std::result::Result<Value, &'static str> {
    if !text(value, 8192) {
        return Err("unsafe_text");
    }
    let p: ProposalV1 = serde_json::from_str(value).map_err(|e| {
        if e.is_data() {
            "fields"
        } else {
            "invalid_json"
        }
    })?;
    if p.summary.trim().is_empty() || p.next.trim().is_empty() {
        return Err("fields");
    }
    if p.summary.len() > 2048 {
        return Err("summary_limit");
    }
    if p.next.len() > 1024 {
        return Err("next_limit");
    }
    if !text(&p.summary, 2048) || !text(&p.next, 1024) {
        return Err("unsafe_text");
    }
    Ok(json!(TurnResultV1::Proposal(p)))
}

impl Attempt {
    pub fn finish(quote: Quote, mut reply: SandboxReply, ledger: &mut Ledger) -> (Self, Value) {
        let mut result = Value::Null;
        if let Some(answer) = &reply.answer {
            match validate(answer) {
                Ok(proposal) if reply.problem.is_none() => result = proposal,
                Err("unsafe_text") => {
                    reply.answer = None;
                    reply.problem = Some("unsafe_text");
                }
                Err(reason) if reply.problem.is_none() => reply.problem = Some(reason),
                _ => (),
            }
        }
        // Persist the validation category and metering decision together.
        // Every content outcome, including a parse failure, reaches this point.
        if ledger.record_reply(&reply).is_err() {
            reply.problem = Some("ledger");
            result = Value::Null;
        }
        let usage = reply.usage.as_ref();
        let meta = json!({
            "id":quote.id,"role":quote.role,"model":quote.body["model"],
            "http":reply.http,"stop":reply.stop,"request_id":reply.request_id,"problem":reply.problem,
            "inspectable":reply.answer.is_some(),
            "input":usage.map(|m|m.input),"output":usage.map(|m|m.output),
            "micros":usage.map(|m|m.micros)
        });
        let mut payload = meta.clone();
        payload["result"] = result;
        (
            Self {
                id: quote.id,
                meta,
                answer: reply.answer.map(Zeroizing::new),
            },
            payload,
        )
    }
    pub fn current(&self, id: &str) -> bool {
        self.id == id
    }
    pub fn inspect(&self, id: &str) -> Result<&str> {
        ensure!(self.current(id));
        self.answer
            .as_ref()
            .map(|a| a.as_str())
            .context("no recoverable answer")
    }
    pub fn recheck(&self, id: &str, answer: &str) -> Result<Value> {
        let edited = self.inspect(id)? != answer;
        Ok(match validate(answer) {
            Ok(result) => json!({"edited":edited,"result":result}),
            Err(problem) => json!({"edited":edited,"problem":problem}),
        })
    }
}
