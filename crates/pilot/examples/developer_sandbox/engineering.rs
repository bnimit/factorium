//! Two independent assignments bound to a single immutable host contract.
use super::*;
use discovery::Kind;
const PROMPTS: &str = include_str!("../../../../config/app-engineering.json");

pub(super) fn version() -> String {
    hash(format!("{}{}", PROMPTS, personal::generator_version()))
}

pub(super) fn digest(v: &impl Serialize) -> policy::Digest {
    ring::digest::digest(
        &ring::digest::SHA256,
        &serde_json::to_vec(v).expect("serializable artifact"),
    )
    .as_ref()
    .try_into()
    .unwrap()
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Frontend {
    binding: String,
    headline: String,
    filter: String,
    total: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: String,
    kind: Kind,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Backend {
    binding: String,
    index: String,
    rules: Vec<Rule>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(untagged)]
enum Branch {
    Front(Frontend),
    Back(Backend),
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Engineering {
    contract: Value,
    tickets: Vec<Ticket>,
    frontend: Option<Frontend>,
    backend: Option<Backend>,
    source_digest: Option<String>,
}

impl Engineering {
    pub(super) fn invalidate(&mut self, id: &str) {
        if id == "frontend" {
            self.frontend = None
        } else {
            self.backend = None
        }
        self.source_digest = None;
    }
    fn freeze(c: &Checkpoint, t: &Ticket) -> Result<Self> {
        let brief = discovery::brief(&c.artifacts).context("brief")?;
        let Some(Artifact::Design(d)) = c.artifacts.last() else {
            anyhow::bail!("missing sketch")
        };
        let mut fields = vec![];
        for (i, f) in d.fields.iter().enumerate() {
            match f.kind {
                Kind::Text => ensure!(f.sample.encode_utf16().count() <= 120),
                Kind::Number => ensure!(f.sample.parse::<f64>()?.abs() <= 1e12),
                Kind::Date => ensure!(!f.sample.starts_with("0000")),
            }
            fields.push(
                json!({"id":format!("f{}",i+1),"kind":f.kind,"label":f.label,"sample":f.sample}),
            );
        }
        let answers = c
            .policy
            .answer()
            .or(c.previous_answer.as_deref())
            .map(serde_json::from_str::<Value>)
            .transpose()?;
        let contract = json!({
            "answers":answers,"assumptions":brief.assumptions,"acceptance":d.acceptance,
            "previous_source":c.checks.parent.as_ref().map(|p|&p.source),"schema":"collection.v1","migration":"001","run":c.id,"project":c.project,
            "revision":t.revision,"parent":hash(t.subject),"generator":version(),
            "operations":["create","read","update","delete","search","filter","total"],
            "api":{"path":"/entries","get":"list","post":"day, revision, cells in field order or null to delete","stale":409,"invalid":422},
            "storage":"PostgreSQL entries(day primary key, revision, cells text[])",
            "validation":"100 rows. All required. Text up to 120 UTF-16 units. Real YYYY-MM-DD dates. Finite numbers within ±1e12.",
            "scope":brief.scope,"examples":brief.examples,"title":d.title,"layout":d.layout,"accent":d.accent,
            "action":d.action,"empty":d.empty,"populated":d.populated,"error":d.error,"loading":d.loading,
            "fields":fields,"tests":["create sample","reject blank","edit and check revision","reject stale edit","delete"]
        });
        let state = Self {
            contract,
            tickets: vec![],
            frontend: None,
            backend: None,
            source_digest: None,
        };
        for id in ["frontend", "backend"] {
            state.body(id)?;
        }
        Ok(state)
    }
    pub(super) fn current(&self) -> bool {
        self.contract["generator"] == version()
    }
    fn binding(&self) -> String {
        hash(self.contract.to_string())
    }
    fn fields(&self) -> &[Value] {
        self.contract["fields"].as_array().expect("host fields")
    }
    pub(super) fn body(&self, id: &str) -> Result<Value> {
        role(id)?;
        let prompts: Value = serde_json::from_str(PROMPTS)?;
        let prompt = prompts[id].as_str().context("role prompt")?;
        let shared = prompts["shared"].as_str().context("shared prompt")?;
        let ids: Vec<_> = self.fields().iter().map(|f| f["id"].clone()).collect();
        let mut optional = ids.clone();
        optional.push(json!("none"));
        let number: Vec<_> = self
            .fields()
            .iter()
            .filter(|f| f["kind"] == "number")
            .map(|f| f["id"].clone())
            .chain([json!("none")])
            .collect();
        let field = json!({"type":"string","enum":ids});
        let choice = json!({"type":"string","enum":optional});
        let binding = json!({"type":"string","enum":[self.binding()]});
        let object = |props: Value| json!({"type":"object","additionalProperties":false,"required":props.as_object().unwrap().keys().collect::<Vec<_>>(),"properties":props});
        let schema = match id {
            "frontend" => object(
                json!({"binding":binding,"headline":field,"filter":choice,"total":{"type":"string","enum":number}}),
            ),
            "backend" => object(
                json!({"binding":binding,"index":choice,"rules":{"type":"array","items":object(json!({"id":field,"kind":{"type":"string","enum":["text","date","number"]}}))}}),
            ),
            _ => anyhow::bail!("not engineering"),
        };
        let input = json!({"role":id,"binding":self.binding(),"contract":self.contract});
        let body = json!({"model":CLAUDE,"stream":false,"max_tokens":factorium_pilot::provider::MAX_OUTPUT,
            "system":format!("You are the {id} agent. {shared} {prompt}"),
            "messages":[{"role":"user","content":input.to_string()}],
            "output_config":{"format":{"type":"json_schema","schema":schema}}});
        ensure!(
            body.to_string().len() <= 8192,
            "engineering context too large"
        );
        Ok(body)
    }
    fn validate(&self, b: &Branch) -> Result<Work> {
        let fields = self.fields();
        let find = |id: &str| fields.iter().find(|f| f["id"] == id);
        let optional = |id: &str| id == "none" || find(id).is_some();
        Ok(match b {
            Branch::Front(f) => {
                ensure!(
                    f.binding == self.binding(),
                    ReplyIssue::new("binding", "Use the supplied contract binding.")
                );
                ensure!(
                    find(&f.headline).is_some(),
                    ReplyIssue::new("headline", "Choose an existing field ID.")
                );
                ensure!(
                    optional(&f.filter),
                    ReplyIssue::new("filter", "Choose an existing field ID or none.")
                );
                ensure!(
                    f.total == "none" || find(&f.total).is_some_and(|v| v["kind"] == "number"),
                    ReplyIssue::new("total", "Choose a numeric field ID or none.")
                );
                Work::Frontend
            }
            Branch::Back(b) => {
                ensure!(
                    b.binding == self.binding(),
                    ReplyIssue::new("binding", "Use the supplied contract binding.")
                );
                ensure!(
                    optional(&b.index),
                    ReplyIssue::new("index", "Choose an existing field ID or none.")
                );
                ensure!(
                    b.rules.len() == fields.len(),
                    ReplyIssue::new("rules", "Give one rule per field in order.")
                );
                for (i, (r, f)) in b.rules.iter().zip(fields).enumerate() {
                    ensure!(
                        r.id == f["id"],
                        ReplyIssue::new(
                            format!("rules[{i}].id"),
                            "Use the field ID in contract order."
                        )
                    );
                    ensure!(
                        json!(r.kind) == f["kind"],
                        ReplyIssue::new(
                            format!("rules[{i}].kind"),
                            "Use the type from the matching contract field."
                        )
                    );
                }
                Work::Backend
            }
        })
    }
    pub(super) fn view(&self) -> Value {
        json!({"contract":self.contract,"frontend":self.frontend,"backend":self.backend,"source_digest":self.source_digest,"folder":self.source_digest.as_ref().map(|_|hash(json!({"contract":self.contract,"frontend":self.frontend,"backend":self.backend}).to_string()))})
    }
}

impl Checkpoint {
    pub(super) fn client_input(&self) -> Option<Value> {
        let e = self.engineering.as_ref()?;
        let ordered = self.route.as_ref().is_some_and(|r| {
            r.outputs
                .get("lead")
                .is_some_and(|v| v["decision"] == "frontend_first")
        });
        (!ordered && self.index() == 7 && e.frontend.is_some())
            .then(|| json!({"contract":e.contract,"frontend":e.frontend}))
    }
    pub(super) fn index(&self) -> usize {
        self.artifacts.len()
            + self.engineering.as_ref().map_or(0, |e| {
                usize::from(e.frontend.is_some()) + usize::from(e.backend.is_some())
            })
    }
    pub(super) fn freeze(&mut self, t: Ticket) -> Result<()> {
        let state = Engineering::freeze(self, &t)?;
        self.apply(Event::Claim(t.clone(), policy::Authority::Personal))?;
        self.ticket = None;
        self.apply(Event::Complete(
            t,
            Outcome::Artifact(digest(&state.contract)),
        ))?;
        self.engineering = Some(state);
        Ok(())
    }
    pub(super) fn fork(&mut self) -> Result<()> {
        if self
            .engineering
            .as_ref()
            .context("no contract")?
            .tickets
            .is_empty()
        {
            for work in [Work::Frontend, Work::Backend] {
                if self.policy.artifact(work).is_some() {
                    continue;
                }
                let Next::Work(t) = self.policy.next() else {
                    anyhow::bail!("architecture approval required")
                };
                ensure!(t.work == work);
                self.apply(Event::Claim(t.clone(), policy::Authority::Personal))?;
                self.ticket = None;
                self.engineering.as_mut().unwrap().tickets.push(t);
            }
        }
        Ok(())
    }
    pub(super) fn finish_branch(&mut self, id: &str, raw: &str) -> Result<String> {
        let state = self.engineering.as_mut().context("no contract")?;
        let branch = match id {
            "frontend" => Branch::Front(serde_json::from_str(raw)?),
            "backend" => Branch::Back(serde_json::from_str(raw)?),
            _ => anyhow::bail!("unexpected engineering role"),
        };
        let work = state.validate(&branch)?;
        ensure!(matches!(
            (id, work),
            ("frontend", Work::Frontend) | ("backend", Work::Backend)
        ));
        if let Some(f) = &self.checks.repair {
            let value = json!(branch);
            let key = f["location"].as_str().context("location")?;
            ensure!(
                f["role"] == id && value[key] == f["expected"] && value != f["previous"],
                ReplyIssue::new(key, "Apply the requested repair exactly.")
            );
            let mut original = f["previous"].clone();
            original[key] = f["expected"].clone();
            for (field, expected) in original.as_object().context("previous choice")? {
                ensure!(
                    value[field] == *expected,
                    ReplyIssue::new(field, "Preserve this unrelated choice during repair.")
                );
            }
        }
        let index = state
            .tickets
            .iter()
            .position(|t| t.work == work)
            .context("unclaimed")?;
        let ticket = state.tickets.remove(index);
        let outcome = digest(&branch);
        let receipt = hash(serde_json::to_vec(&branch)?);
        match branch {
            Branch::Front(f) => state.frontend = Some(f),
            Branch::Back(b) => state.backend = Some(b),
        }
        self.apply(Event::Complete(ticket, Outcome::Artifact(outcome)))?;
        Ok(receipt)
    }
    pub(super) fn spec(&self) -> Result<Value> {
        let state = self.engineering.as_ref().context("missing contract")?;
        ensure!(
            self.policy.artifact(Work::Contract) == Some(digest(&state.contract))
                && state.contract["run"] == self.id
                && state.contract["project"] == self.project
                && state.contract["generator"] == version()
        );
        for work in [Work::Frontend, Work::Backend] {
            let branch = branch_value(self, work)?;
            ensure!(
                state.validate(&branch)? == work
                    && self.policy.artifact(work) == Some(digest(&branch))
            );
        }
        Ok(json!({"contract":state.contract,"frontend":state.frontend,"backend":state.backend}))
    }
}
fn branch_value(c: &Checkpoint, work: Work) -> Result<Branch> {
    let state = c.engineering.as_ref().context("missing contract")?;
    Ok(match work {
        Work::Frontend => Branch::Front(state.frontend.clone().context("no frontend")?),
        Work::Backend => Branch::Back(state.backend.clone().context("no backend")?),
        _ => anyhow::bail!("wrong role"),
    })
}

impl Checkpoint {
    pub(super) fn branch_ticket(&self, work: Work) -> Result<Ticket> {
        self.engineering
            .as_ref()
            .and_then(|e| e.tickets.iter().find(|t| t.work == work))
            .cloned()
            .context("missing assignment")
    }
}

// Only the last authenticated checkpoint exposes a candidate. No worker
// receives the ledger, connection, approval, or authority to publish it.
pub(super) async fn integrate(app: &App, grant: &str, client: &mut Option<String>) -> Result<bool> {
    let (root, spec, revision) = {
        let mut s = app.session.lock().await;
        let mut c = s.check_grant(grant)?;
        if c.route.is_some() && c.task().as_deref() != Some("tool.assemble") {
            return Ok(false);
        }
        if c.index() != 8 || c.policy.artifact(Work::Integration).is_some() {
            return Ok(false);
        }
        ensure!(matches!(c.scope, Scope::Build | Scope::Verify) && c.pending.is_none());
        if c.ticket.is_none() {
            let Next::Work(t) = c.policy.next() else {
                anyhow::bail!("incomplete")
            };
            ensure!(t.work == Work::Integration);
            c.apply(Event::Claim(t, policy::Authority::Personal))?;
        }
        ensure!(
            c.ticket
                .as_ref()
                .is_some_and(|t| t.work == Work::Integration)
        );
        let spec = c.spec()?;
        let rev = c.revision + 1;
        s.save_app(c)?;
        (s.ledger.dir.clone(), spec, rev)
    };
    let client = client.take();
    let staged = tokio::task::spawn_blocking(move || personal::stage(root, spec, client)).await??;
    let mut s = app.session.lock().await;
    let mut c = s.check_grant(grant)?;
    ensure!(c.revision == revision && hash(c.spec()?.to_string()) == staged.id);
    let ticket = c.ticket.take().context("missing integration")?;
    // Use the actual manifest fingerprint as the candidate identity for checks.
    let mut source = [0u8; 32];
    for (i, b) in source.iter_mut().enumerate() {
        *b = u8::from_str_radix(&staged.digest[2 * i..2 * i + 2], 16)?;
    }
    c.apply(Event::Complete(ticket, Outcome::Artifact(source)))?;
    c.engineering
        .as_mut()
        .context("missing engineering")?
        .source_digest = Some(staged.digest.clone());
    c.host_step("tool.assemble", staged.digest.clone(), s.apps.now())?;
    if c.scope == Scope::Verify {
        c.next()
    } else {
        c.phase(Phase::Blocked, "candidate_generated");
    }
    staged.commit()?;
    s.save_app(c)?;
    Ok(true)
}
