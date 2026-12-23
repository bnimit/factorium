//! A portable package is data. Authority always comes from a fresh server check.
use super::*;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Source {
    definition: Value,
    layout: Layout,
    revision: String,
    generation: i64,
    evidence: i64,
    funded: bool,
    tested: bool,
    repeat: bool,
    expires: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Approval {
    subject: String,
    expires: i64,
    decision: String,
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

impl Source {
    fn task(&self) -> Api<Task> {
        let t = Task::parse(&self.definition["task"])?;
        if !runtime::valid(&self.definition, &t)
            || !self.layout.valid(&t)
            || !digest(&self.revision)
            || self.generation < 0
            || self.evidence < 0
            || self.expires <= 0
        {
            return Err(Error::Invalid);
        }
        Ok(t)
    }

    fn material(&self) -> Api<Value> {
        let task = self.task()?;
        let checks = runtime::checks::run(&task, &self.definition, &self.layout, &self.revision);
        let mut requirements = task.checks().as_array().unwrap().clone();
        if self.layout.week {
            requirements.push(json!({"id":"AC4","title":"Due this week","expect":"Active entries due today through Sunday inclusive in UTC."}));
        }
        let mut work = vec![];
        let mut blockers = vec![];
        if !self.funded {
            blockers.push("Experiment only. Obtain a new funding decision.");
        }
        if self.repeat {
            blockers.push("Repeat the failed practice task.");
        }
        if !self.tested {
            blockers.push("Behavior checks missing.");
        }
        let mut matrix = vec![];
        let mut previous = None;
        for (i, req) in requirements.iter().enumerate() {
            let result = &checks[i];
            if result["id"] != req["id"] {
                return Err(Error::Conflict);
            }
            if self.tested && result["status"] != "passed" {
                blockers.push("Required check failed.");
            }
            let rules = if i == 1 {
                self.definition["app"]["rules"].clone()
            } else {
                json!([])
            };
            matrix.push(json!({"requirement":req,"rules":rules,"test":result["steps"],"status":if self.tested{result["status"].as_str().unwrap()}else{"untested"}}));
            if self.funded {
                let id = format!("T{}", i + 1);
                work.push(json!({"id":id,"target":req["title"],"acceptance":req["id"],"after":previous,"owner":if i<2{"backend"}else{"frontend"},"hours":3}));
                previous = Some(id);
            }
        }
        if self.funded {
            work.push(json!({"id":"QA","target":"Retest all criteria, keyboard access and isolated recovery","owner":"qa","after":previous,"hours":2,"acceptance":"all"}));
        }
        let hours: u64 = work.iter().map(|v| v["hours"].as_u64().unwrap()).sum();
        if hours > 16 {
            blockers.push("Insufficient capacity.");
        }
        Ok(
            json!({"format":"factorium.preview.v1","source":self,"seeds":runtime::seeds(&self.definition),
        "criteria":matrix,"checks":if self.tested{checks}else{json!([])},"tasks":work,
        "g1":if self.funded{"fund"}else{"experiment"},"blockers":blockers,
        "policy":"studio.solo.v1","external_writes":false,"owner":"Local operator",
        "estimated_hours":hours,"capacity_hours":16,
        "privacy":"One operator. Fictional records only.","rollback":"Restore an earlier layout or discard the isolated copy.",
        "limitations":"No real user validation, release rights or live services. Offline copies cannot detect revocation."}),
        )
    }
}

fn packet(material: &Value, approval: Option<Approval>) -> Api<Value> {
    let subject = hash(material.to_string());
    if let Some(d) = &approval
        && (material["blockers"] != json!([])
            || d.subject != subject
            || !digest(&d.decision)
            || d.expires <= 0
            || d.expires > material["source"]["expires"].as_i64().unwrap())
    {
        return Err(Error::Conflict);
    }
    let status = if approval.is_some() {
        "Reviewed at export"
    } else {
        "Unreviewed draft"
    };
    let source = &material["source"];
    let mut markdown = format!(
        "# Product Studio\n\n{status} · {}\n\n{}\n\n## Confirmed task and layout\n\n    {}\n\n    {}\n\n## Acceptance checks\n\n",
        source["revision"].as_str().unwrap(),
        material["limitations"].as_str().unwrap(),
        source["definition"]["task"],
        source["layout"]
    );
    for row in material["criteria"].as_array().unwrap() {
        markdown.push_str(&format!(
            "    {} · {} · {}\n    {}\n\n",
            row["requirement"]["id"], row["requirement"]["expect"], row["status"], row["test"]
        ));
    }
    markdown.push_str(&format!("## Delivery\n\n{} estimated hours of {} local sample hours.\n\n    Owner {}\n    Privacy {}\n    Recovery {}\n    Blockers {}\n\n",material["estimated_hours"],material["capacity_hours"],material["owner"],material["privacy"],material["rollback"],material["blockers"]));
    for task in material["tasks"].as_array().unwrap() {
        markdown.push_str(&format!(
            "    {} · {} · {} hours · after {}\n    {}\n\n",
            task["id"], task["owner"], task["hours"], task["after"], task["target"]
        ));
    }
    let manifest = json!({"material":material,"subject":subject,"g2":approval,"status":status,"markdown_sha256":hash(&markdown)});
    Ok(json!({"digest":hash(manifest.to_string()),"manifest":manifest,"markdown":markdown}))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::ideas) struct Request {
    action: String,
    subject: Option<String>,
    key: Option<String>,
    reason: Option<String>,
    confirmed: Option<bool>,
    request: Option<String>,
}
pub(in crate::ideas) async fn handle(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(b): Json<Request>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    let mut a = member(&app, &h).await?;
    let reviewer = a.role == "approver";
    let c = context(&mut a, &id, true).await?;
    let s = snapshot(&mut a, &id, &c).await?.ok_or(Error::NotFound)?;
    let e = &s.evidence;
    let source = Source {
        definition: c.spec.clone(),
        layout: s.history(&c).pop().unwrap(),
        revision: s.revision(&c),
        generation: c.generation,
        evidence: e["version"].as_i64().unwrap(),
        funded: c.funded,
        tested: e["checks"] != json!([]),
        repeat: e["repeat"] == true,
        expires: c.expires,
    };
    let data = source.material()?;
    if e["checks"] != data["checks"] {
        return Err(Error::Conflict);
    }
    let subject = hash(data.to_string());
    let ready = data["blockers"] == json!([]);
    let review: Value = sqlx::query_scalar(
        "SELECT coalesce(review,'{}') FROM studio_previews WHERE idea=$1 AND run=$2",
    )
    .bind(&id)
    .bind(&c.run)
    .fetch_one(&mut *a.tx)
    .await?;
    let matching = review["subject"] == subject && ready;
    let pending = matching && review["status"] == "pending";
    let mut reviewed = matching
        && review["status"] == "approved"
        && review["expires"].as_i64().unwrap_or(0) > c.now;
    if reviewed {
        reviewed = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM memberships WHERE actor=$1 AND role='approver')",
        )
        .bind(review["actor"].as_str())
        .fetch_one(&mut *a.tx)
        .await?;
    }
    let mut decision = review.clone();
    if reviewed {
        decision
            .as_object_mut()
            .ok_or(Error::Conflict)?
            .remove("receipt");
        let approved = Approval {
            subject: subject.clone(),
            expires: review["expires"].as_i64().unwrap(),
            decision: hash(decision.to_string()),
        };
        reviewed = packet(&data, Some(approved))?["digest"] == review["receipt"];
    }
    if b.action == "inspect" {
        if reviewer && !pending {
            return Err(Error::NotFound);
        }
        return Ok(Json(
            json!({"material":data,"subject":subject,"ready":ready,"pending":pending,"reviewed":reviewed,
        "receipt":if reviewed {review["receipt"].clone()}else{Value::Null},"request":review["request"],"reason":review["reason"],"expires":review["expires"]}),
        ));
    }
    if b.subject.as_deref() != Some(&subject) {
        return Err(Error::Conflict);
    }
    if matches!(b.action.as_str(), "draft" | "download") {
        if reviewer {
            return Err(Error::Forbidden);
        }
        let approval = if b.action == "download" {
            if !reviewed || b.request.as_deref() != review["request"].as_str() {
                return Err(Error::Conflict);
            }
            Some(Approval {
                subject,
                expires: review["expires"].as_i64().unwrap(),
                decision: hash(decision.to_string()),
            })
        } else {
            None
        };
        let file = packet(&data, approval)?;
        a.audit(
            "studio.export",
            json!({"id":id,"digest":file["digest"],"action":b.action}),
        )
        .await?;
        a.tx.commit().await?;
        return Ok(Json(file));
    }
    let key = b
        .key
        .as_deref()
        .filter(|k| k.len() == 36)
        .ok_or(Error::Invalid)?;
    let req = json!({"package":hash(json!([id,b]).to_string())});
    if let Some(old) = a.previous(key, &req).await? {
        return Ok(Json(old));
    }
    if !ready || b.confirmed != Some(true) {
        return Err(Error::Conflict);
    }
    let mut next = match b.action.as_str() {
        "submit"
            if !reviewer
                && !pending
                && !reviewed
                && b.request.as_deref() == review["request"].as_str() =>
        {
            json!({"subject":subject,"status":"pending","request":key})
        }
        "approve" | "revise"
            if reviewer
                && pending
                && b.request.is_some()
                && b.request.as_deref() == review["request"].as_str() =>
        {
            let reason = b
                .reason
                .as_deref()
                .filter(|r| outline::label(r, 240))
                .ok_or(Error::Invalid)?;
            json!({"subject":subject,"status":if b.action=="approve"{"approved"}else{"revise"},"reason":reason,"actor":a.actor,"expires":c.expires.min(c.now+86400),"request":review["request"]})
        }
        _ => return Err(Error::Conflict),
    };
    if b.action == "approve" {
        let approved = Approval {
            subject: subject.clone(),
            expires: next["expires"].as_i64().unwrap(),
            decision: hash(next.to_string()),
        };
        next["receipt"] = packet(&data, Some(approved))?["digest"].clone();
    }
    let count = sqlx::query("UPDATE studio_previews SET review=$1 WHERE idea=$2 AND run=$3")
        .bind(&next)
        .bind(&id)
        .bind(&c.run)
        .execute(&mut *a.tx)
        .await?
        .rows_affected();
    if count != 1 {
        return Err(Error::Conflict);
    }
    let receipt = json!({"subject":subject,"action":b.action,"id":id});
    a.audit("studio.review", receipt.clone()).await?;
    a.finish(key, req, receipt).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::ideas) struct Replay {
    file: Value,
    workspace: String,
    actions: Vec<Action>,
}
pub(in crate::ideas) async fn replay(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Replay>,
) -> Api<Json<Value>> {
    csrf(&h)?;
    studio_enabled()?;
    let mut a = member(&app, &h).await?;
    if a.role != "operator" {
        return Err(Error::Forbidden);
    }
    let open: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM projects WHERE open)")
        .fetch_one(&mut *a.tx)
        .await?;
    if !open || input.workspace.len() != 36 || input.actions.len() > 100 {
        return Err(Error::Conflict);
    }
    let manifest = &input.file["manifest"];
    let source: Source = serde_json::from_value(manifest["material"]["source"].clone())
        .map_err(|_| Error::Invalid)?;
    let approval = serde_json::from_value(manifest["g2"].clone()).map_err(|_| Error::Invalid)?;
    let data = source.material()?;
    if packet(&data, approval).map_err(|_| Error::Invalid)? != input.file {
        return Err(Error::Invalid);
    }
    let task = source.task()?;
    let mut rows = runtime::seeds(&source.definition);
    let version = input.actions.len();
    for (i, cmd) in input.actions.into_iter().enumerate() {
        runtime::apply(task.mode, &source.definition, &mut rows, cmd, i as i64 + 1)
            .map_err(|_| Error::Invalid)?;
    }
    let revision = hash(json!(["replay", input.workspace, input.file["digest"]]).to_string());
    let checks = runtime::checks::run(&task, &source.definition, &source.layout, &revision);
    let today: String =
        sqlx::query_scalar("SELECT to_char(clock_timestamp() AT TIME ZONE 'UTC','YYYY-MM-DD')")
            .fetch_one(&mut *a.tx)
            .await?;
    Ok(Json(
        json!({"opened":true,"revision":revision,"history":[source.layout],"definition":source.definition,"data_version":version,"actions":source.definition["app"]["actions"],"records":rows,"today":today,"evidence":{"checks":checks,"version":0,"practice":null,"repeat":false}}),
    ))
}
