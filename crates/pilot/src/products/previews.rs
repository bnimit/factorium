//! Owner-only leases. Only isolated Chromium sees executable assets.
use super::*;
use axum::extract::State;
use base64::{Engine, engine::general_purpose::STANDARD};
use factorium_domain::catalog::{CATALOG, GRAPH};

pub(super) struct Current {
    pub review: tasks::Review,
    pub run: String,
    pub manifest: Value,
    pub doc: Value,
    session: Value,
    attempt: Value,
}

pub(super) fn decode(app: &App, name: &str, value: &Value) -> Api<Value> {
    let blob = serde_json::from_value(value.clone()).map_err(offline)?;
    serde_json::from_str(&app.vault.open(name, &blob)?).map_err(offline)
}
impl Current {
    pub async fn load(s: &mut Session<'_>, id: &str) -> Api<Self> {
        Self::load_for(s, id, false).await
    }
    pub async fn handoff(s: &mut Session<'_>, id: &str) -> Api<Self> {
        Self::load_for(s, id, true).await
    }
    async fn load_for(s: &mut Session<'_>, id: &str, exporting: bool) -> Api<Self> {
        if !s.app.policy.products.as_ref().is_some_and(|p| p.preview) {
            return Err(S::NOT_FOUND);
        }
        let doc = s.snapshot(id).await?;
        build::sweep(&mut s.tx, s.app).await?;
        let mut review = tasks::Review::load(s, &doc).await?;
        let run = review.log.run.clone().ok_or(S::CONFLICT)?;
        if review.log.batch.is_some() {
            check(exporting)?;
            let manifest = review.accepted_build(s, &doc).await?;
            if review.log.workspace.is_null() {
                review.log.workspace = json!({"events":[]});
            }
            return Ok(Self {
                review,
                run,
                manifest,
                doc,
                session: Value::Null,
                attempt: Value::Null,
            });
        }
        let verdict = review.log.verdict.as_ref().ok_or(S::CONFLICT)?;
        check(
            verdict["state"] == "pass"
                && verdict["run"] == run
                && doc["admission"]["checks"]["verification"] == verdicts::plan(),
        )?;
        let row:Value=sqlx::query_scalar("SELECT jsonb_build_object('run',run,'manifest',manifest,'artifact',artifact,'preview',preview,'attempt',CASE WHEN next_render>clock_timestamp() THEN next_render END,'created',received,'finished',finished)
          FROM product_builds WHERE run=$1::uuid AND parent=$2::uuid AND input_hash=$3 AND generation=$4 AND state='created' AND artifact IS NOT NULL")
            .bind(&run).bind(&review.parent).bind(hash(review.work()?.to_string())).bind(s.generation)
            .fetch_optional(&mut *s.tx).await.map_err(offline)?.ok_or(S::CONFLICT)?;
        tasks::verify_bundle(s.app, &row)?;
        let manifest = row["manifest"]["result"].clone();
        check(manifest["tree"] == verdict["tree"])?;
        if review.log.workspace.is_null() {
            review.log.workspace = json!({"events":[],"created":row["created"],"finished":row["finished"],"decision":null,"delta":null});
        }
        let session = if row["preview"].is_null() {
            Value::Null
        } else {
            decode(s.app, &format!("session/{run}"), &row["preview"])?
        };
        Ok(Self {
            review,
            run,
            doc,
            manifest,
            session,
            attempt: row["attempt"].clone(),
        })
    }
    pub fn accepted(&self) -> Api<()> {
        let a = &self.review.log.workspace["decision"];
        check(
            a["action"] == "accept"
                && a["tree"] == self.manifest["tree"]
                && a["receipt"] == self.review.log.verdict.as_ref().ok_or(BAD)?["receipt"],
        )
    }
    pub fn version(&self) -> String {
        hash(json!([self.run, self.review.log.workspace, self.session]).to_string())
    }
    pub fn event(&mut self, who: &str, action: &str) -> Api<()> {
        let events = self.review.log.workspace["events"]
            .as_array_mut()
            .ok_or(BAD)?;
        if events.len() >= 400 {
            events.remove(0);
        }
        events.push(json!({"at":now(),"actor":who,"action":action}));
        Ok(())
    }
    fn live(&self) -> bool {
        self.session["until"]
            .as_u64()
            .is_some_and(|until| until > now())
    }
    fn state(&self) -> &'static str {
        if !self.live() {
            "ready"
        } else if self.session["paused"] == true {
            "paused"
        } else if self.session["pending"].is_object() {
            "rendering"
        } else if self.session["error"] == true {
            "blocked"
        } else {
            "running"
        }
    }
    async fn save(&self, s: &mut Session<'_>) -> Api<()> {
        let blob = if self.live() {
            Some(json!(s.app.vault.seal(
                &format!("session/{}", self.run),
                &self.session.to_string()
            )?))
        } else {
            None
        };
        let affected=sqlx::query("UPDATE product_builds SET preview=$2,preview_until=to_timestamp($3),preview_job=$4::uuid,next_render=clock_timestamp()
            WHERE run=$1::uuid AND ($3 IS NULL OR to_timestamp($3)>clock_timestamp())")
            .bind(&self.run).bind(blob).bind(self.session["until"].as_u64().map(|v|v as f64))
            .bind(self.session["pending"]["id"].as_str()).execute(&mut *s.tx).await.map_err(offline)?;
        check(affected.rows_affected() == 1)?;
        self.review.save(s).await
    }
    fn summary(&self) -> Value {
        let roles = CATALOG["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| json!({"id":r["id"],"team":r["team"],"name":r["name"]}))
            .collect::<Vec<_>>();
        let w = &self.review.log.workspace;
        let accepted = self.accepted().is_ok();
        json!({"state":self.state(),"tree":self.manifest["tree"],"revision":self.doc["revision"],"version":self.version(),
        "lease":self.session["lease"],"until":self.session["until"],"screen":self.session["screen"],"can_undo":self.session["undo"].is_array(),
        "exported":w["export"].is_string(),"delivery":w["delivery"]["state"],"live":w["delivery"]["live"],
        "draft":w["delivery"]["receipt"]["draft"]==true,"deadline":w["delivery"]["until"],
        "accepted":accepted,"decision":w["decision"],"delta":w["delta"],"events":w["events"],"started":w["created"],"finished":w["finished"],
        "roles":roles,"steps":GRAPH["steps"],"micros":0,"run":self.run})
    }
}

pub(super) async fn view(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let current = Current::load(&mut s, &id).await?;
    s.finish(current.summary()).await
}

pub(super) async fn reserve(
    s: &mut Session<'_>,
    id: &str,
    d: &Value,
    a: &Value,
    scope: &str,
) -> Api<bool> {
    let key = field(a, "command_id")?;
    let action = field(a, "action")?;
    if !uuid(key) || !text(action, 32) {
        return Err(BAD);
    }
    check(d["revision"] == a["expected_revision"])?;
    let fp = hash(json!([scope, id, a]).to_string());
    let insert=sqlx::query("INSERT INTO product_commands(tenant,project,owner,command_id,fingerprint,product,revision,action)
      VALUES($1,$2,$3,$4::uuid,$5,$6,$7,$8) ON CONFLICT DO NOTHING")
        .bind(&s.app.policy.tenant).bind(&s.app.policy.project).bind(&s.app.policy.operator)
        .bind(key).bind(&fp).bind(id).bind(d["revision"].as_i64().ok_or(BAD)?).bind(action)
        .execute(&mut *s.tx).await.map_err(offline)?;
    if insert.rows_affected() == 1 {
        return Ok(true);
    }
    let prior: String =
        sqlx::query_scalar("SELECT fingerprint FROM product_commands WHERE command_id=$1::uuid")
            .bind(key)
            .fetch_one(&mut *s.tx)
            .await
            .map_err(offline)?;
    check(prior == fp)?;
    Ok(false)
}

fn permitted(value: &str, limit: usize) -> bool {
    text(value, limit)
        && (discovery::permitted(value) || value.bytes().all(|v| v.is_ascii_digit() || v == b'.'))
}

fn valid_rows(rows: &Value, rule: &Value) -> bool {
    rows.to_string().len() <= 11000
        && rows.as_array().is_some_and(|rows| {
            rows.len() <= 20
                && rows.iter().all(|row| {
                    let raw = row["raw"].as_str().unwrap_or("");
                    let date = row["date"].as_str().unwrap_or("");
                    let value = if rule["kind"] == "decimal" {
                        let amount = raw.parse::<f64>().unwrap_or(0.0);
                        amount > 0.0
                            && amount <= rule["limit"].as_f64().unwrap_or_default()
                            && row["value"] == (amount * 100.0).round() as u64
                    } else {
                        row["value"] == raw
                            && raw.encode_utf16().count()
                                <= rule["limit"].as_u64().unwrap_or_default() as usize
                    };
                    value
                        && !raw.trim().is_empty()
                        && permitted(raw, 500)
                        && date.len() == 10
                        && row["id"].as_str().is_some_and(uuid)
                        && row["category"]
                            .as_str()
                            .is_none_or(|cat| cat.is_empty() || permitted(cat, 32))
                })
        })
}

fn change(c: &mut Current, a: &Value) -> Api<()> {
    let note = field(a, "note")?.trim().to_ascii_lowercase();
    let enabled = c.doc["definition"]["spec"]["record"]["category"] == true;
    let add = match note.trim_end_matches(['.', '?', '!']) {
        "add a category filter" | "add category filter" | "filter by category" if !enabled => true,
        "remove the category filter" | "remove category filter" | "undo category filter"
            if enabled =>
        {
            false
        }
        _ => return Err(BAD),
    };
    let mut delta = json!({"category":add,"parent":c.manifest["tree"],"revision":c.doc["revision"],
        "requirement":c.doc["definition"]["spec"]["items"].as_array().ok_or(BAD)?.iter().find(|r|r["priority"]=="first").ok_or(BAD)?["id"],
        "screen":c.doc["design"]["screens"][0]["caption"],"files":["src/Entry.tsx","src/records.mjs","src/examples.test.mjs"],
        "migration":if add{"Existing records start uncategorized"}else{"Keep the original snapshot. Restore a copy without categories"},
        "tests":["Save and reopen","Filter and clear","Restore from backup"],"micros":0});
    delta["digest"] = json!(hash(delta.to_string()));
    c.review.log.workspace["delta"] = delta;
    Ok(())
}

pub(super) async fn fork(s: &mut Session<'_>, mut doc: Value, a: &Value) -> Api<Value> {
    let c = Current::load(s, field(&doc, "id")?).await?;
    let delta = &c.review.log.workspace["delta"];
    check(
        delta["digest"].is_string()
            && delta["digest"] == a["digest"]
            && a["consent"] == true
            && !c.live(),
    )?;
    let mut spec = doc["definition"]["spec"].clone();
    spec["record"]["category"] = delta["category"].clone();
    doc["change_parent"] = delta.clone();
    definition::change(s, doc, &json!({"action":"define","spec":spec})).await
}
pub(super) async fn command(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Path(id): Path<String>,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::begin(&app, &h).await?;
    let mut c = Current::load(&mut s, &id).await?;
    let action = field(&a, "action")?;
    let version = c.version();
    let receipt = json!({"command_id":a["command_id"]});
    let label = format!("backup/{}/{id}", app.policy.operator);
    if action == "backup" {
        check(
            c.live()
                && c.state() == "running"
                && a["lease"] == c.session["lease"]
                && a["version"] == version
                && a["consent"] == true,
        )?;
        let data = json!({"tree":c.manifest["tree"],"revision":c.doc["revision"],"rows":c.session["rows"],"rule":c.doc["definition"]["spec"]["record"],"schema":1});
        let backup = app.vault.seal(&label, &data.to_string())?;
        audit(&mut s.tx, &app.policy.operator, "preview.backup", &c.run).await?;
        return s
            .finish(
                json!({"schema":"factorium.records.v1","tree":c.manifest["tree"],"sealed":backup}),
            )
            .await;
    }
    if !reserve(&mut s, &id, &c.doc, &a, "preview").await? {
        return s.finish(receipt).await;
    }
    check(a["version"] == version && a["lease"] == c.session["lease"])?;
    let key = field(&a, "command_id")?;
    let state = c.state();
    match action {
        "open" | "rotate" => {
            check(a["consent"] == true)?;
            check(
                (action == "open" && state == "ready")
                    || (action == "rotate" && state == "running"),
            )?;
            let ttl = a["seconds"].as_u64().unwrap_or(600);
            if !(1..=600).contains(&ttl) {
                return Err(BAD);
            }
            let until =
                (now() + ttl).min(c.doc["admission"]["subject"]["until"].as_u64().ok_or(BAD)?);
            let lease: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *s.tx)
                .await
                .map_err(offline)?;
            let rows = if action == "rotate" {
                c.session["rows"].clone()
            } else {
                json!([])
            };
            c.session = json!({"lease":lease,"until":until,"rows":rows,"pending":{"id":key,"action":"show"}});
        }
        "stop" => {
            check(c.live())?;
            c.session = Value::Null;
        }
        "pause" => {
            check(c.live() && state != "paused")?;
            c.session["paused"] = json!(true);
            c.session["pending"] = Value::Null;
        }
        "resume" => {
            check(matches!(state, "paused" | "blocked"))?;
            c.session["paused"] = json!(false);
            c.session["pending"] = json!({"id":key,"action":"show"});
        }
        "save" | "remove" | "filter" | "restore" | "undo" => {
            check(state == "running")?;
            let rule = &c.doc["definition"]["spec"]["record"];
            let mut job = json!({"id":key,"action":action});
            if matches!(action, "restore" | "undo") {
                check(a["consent"] == true)?;
                let mut rows = if action == "undo" {
                    c.session["undo"].clone()
                } else {
                    check(
                        c.session["rows"] == json!([])
                            && a["backup"]["schema"] == "factorium.records.v1",
                    )?;
                    let data = decode(&app, &label, &a["backup"]["sealed"]).map_err(|_| BAD)?;
                    check(data["tree"] == a["backup"]["tree"] && data["schema"] == 1)?;
                    check(
                        data["rule"]["kind"] == rule["kind"]
                            && data["rule"]["unit"] == rule["unit"],
                    )?;
                    data["rows"].clone()
                };
                if !valid_rows(&rows, rule) {
                    return Err(BAD);
                }
                for row in rows.as_array_mut().ok_or(BAD)? {
                    if rule["category"] != true {
                        row.as_object_mut().ok_or(BAD)?.remove("category");
                    }
                }
                job["restore"] = rows;
            } else {
                let item = &a["item"];
                if !item.is_null() {
                    check(
                        c.session["rows"]
                            .as_array()
                            .is_some_and(|v| v.iter().any(|r| r["id"] == *item)),
                    )?;
                }
                check(action != "remove" || item.is_string())?;
                if action == "save" {
                    if !permitted(field(&a, "raw")?, 500) {
                        return Err(BAD);
                    }
                    check(item.is_string() || c.session["rows"].as_array().ok_or(BAD)?.len() < 20)?;
                    if rule["kind"] == "decimal"
                        && a["date"].as_str().is_none_or(|date| date.len() != 10)
                    {
                        return Err(BAD);
                    }
                }
                if let Some(category) = a["category"].as_str()
                    && !category.is_empty()
                    && (rule["category"] != true || !permitted(category, 32))
                {
                    return Err(BAD);
                }
                job = json!({"id":key,"action":action,"raw":a["raw"],"item":item,"category":a["category"],"date":a["date"],"month":a["month"]});
            }
            c.session["pending"] = job;
        }
        "accept" | "reject" => {
            check(
                state == "running"
                    && c.review.log.workspace["decision"].is_null()
                    && a["consent"] == true
                    && a["tree"] == c.manifest["tree"],
            )?;
            c.review.log.workspace["decision"] = json!({"action":action,"at":now(),"tree":c.manifest["tree"],"receipt":c.review.log.verdict.as_ref().ok_or(BAD)?["receipt"]});
        }
        "propose" => change(&mut c, &a)?,
        "dismiss" => {
            check(c.review.log.workspace["delta"].is_object())?;
            c.review.log.workspace["delta"] = Value::Null;
        }
        _ => return Err(BAD),
    }
    c.event("owner", action)?;
    c.save(&mut s).await?;
    audit(
        &mut s.tx,
        &app.policy.operator,
        &format!("preview.{action}"),
        key,
    )
    .await?;
    s.finish(receipt).await
}

pub(super) async fn worker(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(a): Json<Value>,
) -> Api<Json<Value>> {
    let mut s = Session::authenticate(&app, &h, Access::Evaluator).await?;
    let policy = app.policy.products.as_ref().ok_or(BAD)?;
    check(policy.preview)?;
    let action = field(&a, "action")?;
    let id = if action == "next" {
        build::sweep(&mut s.tx, &app).await?;
        let next:Option<String>=sqlx::query_scalar("UPDATE product_builds SET next_render=clock_timestamp()+interval '90 seconds'
        WHERE run=(SELECT run FROM product_builds WHERE preview_job IS NOT NULL AND next_render<=clock_timestamp() AND preview_until>clock_timestamp()
        ORDER BY next_render LIMIT 1) RETURNING product").fetch_optional(&mut *s.tx).await.map_err(offline)?;
        let Some(id) = next else {
            return s.finish(Value::Null).await;
        };
        id
    } else {
        field(&a, "id")?.to_string()
    };
    let mut c = Current::load(&mut s, &id).await?;
    check(c.state() == "rendering")?;
    let job = &c.session["pending"];
    check(c.attempt.is_string())?;
    // Reassignment after a worker timeout retires the previous response.
    let ticket = hash(json!([c.run, job["id"], c.attempt]).to_string());
    if action == "next" {
        let mut issued = job.clone();
        issued["id"] = json!(ticket);
        let work = c.review.work()?;
        let rows = job.get("restore").unwrap_or(&c.session["rows"]);
        return s.finish(json!({"id":id,"input":work,"digest":hash(work.to_string()),"tree":c.manifest["tree"],"dist":c.manifest["dist"],
            "job":issued,"rows":rows,"lease":c.session["lease"]})).await;
    }
    check(
        a["lease"] == c.session["lease"] && a["job"] == ticket && a["tree"] == c.manifest["tree"],
    )?;
    match action {
        "complete" => {
            let screen = &a["screen"];
            let picture = STANDARD.decode(field(screen, "image")?).map_err(|_| BAD)?;
            check(
                picture.starts_with(&[255, 216])
                    && picture.ends_with(&[255, 217])
                    && picture.len() < 40000,
            )?;
            check(valid_rows(
                &a["rows"],
                &c.doc["definition"]["spec"]["record"],
            ))?;
            if let Some(restore) = job.get("restore") {
                check(restore == &a["rows"])?;
            }
            if job["action"] == "show" || job["action"] == "filter" {
                check(a["rows"] == c.session["rows"])?
            } else if c.session["rows"] != a["rows"] {
                c.session["undo"] = c.session["rows"].take();
            }
            c.session["screen"] = screen.clone();
            c.session["rows"] = a["rows"].clone();
            c.session["error"] = json!(false);
        }
        "fail" => c.session["error"] = json!(true),
        _ => return Err(BAD),
    }
    c.session["pending"] = Value::Null;
    c.event("isolated browser", action)?;
    c.save(&mut s).await?;
    audit(
        &mut s.tx,
        policy.evaluator.as_deref().ok_or(BAD)?,
        &format!("preview.{action}"),
        &c.run,
    )
    .await?;
    s.finish(json!({"state":c.state()})).await
}
