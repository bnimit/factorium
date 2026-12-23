use super::*;

pub(super) fn security(mut s: Value, b: &Command, actor: &str, now: i64) -> Api<Value> {
    if s["scope"] != "shared"
        || s["security"].is_object()
        || s["g1"]["actor"] == actor
        || b.data["checks"] != true
        || b.data["choice"] != "approve"
    {
        return Err(Error::Conflict);
    }
    s["security"] = decision(&s, b, actor, now)?;
    s["technical"]["blockers"]
        .as_array_mut()
        .ok_or(Error::Conflict)?
        .retain(|x| !x.as_str().unwrap_or_default().starts_with("Security owner"));
    Ok(s)
}
async fn ready(tx: &mut Tx, s: &Value) -> Api<()> {
    let p = &s["technical"];
    if s["g1"]["choice"] != "fund"
        || s["definition"]["g1"] != hash(s["g1"].to_string())
        || s["brief"] != product::brief(s)
        || !technical::valid(p, &s["brief"])
        || p["blockers"] != json!([])
        || p["range"][1].as_u64() > p["capacity"].as_u64()
        || s["journey"]["status"] != "Simulated pass" && !s["waiver"].is_object()
    {
        return Err(Error::Conflict);
    }
    if s["scope"] == "shared"
        && !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM memberships WHERE actor=$1 AND role='admin')",
        )
        .bind(s["security"]["actor"].as_str())
        .fetch_one(&mut **tx)
        .await?
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
pub(super) async fn review(
    tx: &mut Tx,
    mut s: Value,
    b: &Command,
    actor: &str,
    now: i64,
) -> Api<Value> {
    let mut d = decision(&s, b, actor, now)?;
    if b.data["choice"] == "revise" {
        s["stage"] = json!("validated");
        s["revision_request"] = d;
        return Ok(s);
    }
    if b.data["choice"] != "approve" || b.data["checks"] != true || s["security"]["actor"] == actor
    {
        return Err(Error::Conflict);
    }
    ready(tx, &s).await?;
    d["expires"] = json!((now + 86400).min(s["expires"].as_i64().ok_or(Error::Conflict)?));
    d["checks"] = json!(true);
    s["g2"] = d;
    s["stage"] = json!("reviewed");
    let packet = package(&s, b.id.as_deref().ok_or(Error::Invalid)?, b.version + 1)?;
    s["receipt"] = packet["digest"].clone();
    Ok(s)
}
fn plain(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_punctuation() {
                format!("\\{c}")
            } else if c.is_control() {
                " ".to_owned()
            } else {
                c.to_string()
            }
        })
        .collect()
}
fn markdown(p: &Value) -> String {
    let mut text = format!(
        "# Factorium · {}\n\nSimulation · Planning only · No engineering authority\n\n",
        p["status"].as_str().unwrap_or_default()
    );
    let line = |x: &Value| plain(x.as_str().unwrap_or_default());
    let b = &p["brief"];
    text += &format!("## Product\n\n{}\n\n", line(&p["summary"]));
    if b.is_object() {
        for k in [
            "reason",
            "audience",
            "outcome",
            "current",
            "constraints",
            "position",
            "commercial",
            "measurement",
            "options",
            "confidence",
        ] {
            text += &format!("**{k}** · {}\n\n", line(&b[k]))
        }
        text += &format!(
            "Open questions · {}\n\n",
            plain(&b["questions"].to_string())
        );
        for f in b["features"].as_array().into_iter().flatten() {
            text += &format!(
                "### {} · {}\n\n{} {}\n\n{} · {} {}\n\n",
                line(&f["bucket"]),
                line(&f["title"]),
                line(&f["story"]),
                line(&f["why"]),
                line(&f["ac"]),
                line(&f["pass"]),
                line(&f["fail"])
            );
        }
    }
    if let Some(reports) = p["reports"].as_array() {
        text += "## Evidence and limitations\n\n";
        for r in reports {
            text += &format!("### {}\n\n{}\n\n", line(&r["role"]), line(&r["finding"]));
            for c in r["claims"].as_array().into_iter().flatten() {
                text += &format!(
                    "- **{} · {}** · {} · {} · {}\n",
                    line(&c["id"]),
                    line(&c["status"]),
                    line(&c["date"]),
                    line(&c["source"]),
                    line(&c["excerpt"])
                );
            }
            text += "\n";
        }
    }
    let j = &p["journey"];
    if j.is_object() {
        text += &format!(
            "## Prototype · {}\n\n{}\n\n{}\n\n",
            line(&j["status"]),
            line(&j["script"]),
            line(&j["rule"])
        );
    }
    let t = &p["technical"];
    if t.is_object() {
        text += "## Engineering and QA\n\n";
        for k in [
            "architecture",
            "contract",
            "privacy",
            "quality",
            "operations",
        ] {
            text += &format!("**{k}** · {}\n\n", line(&t[k]));
        }
        text += &format!(
            "Estimate {}–{} days including {} days of delay. Capacity {} days.\n\n",
            t["range"][0], t["range"][1], t["delay"], t["capacity"]
        );
        for blocker in t["blockers"].as_array().into_iter().flatten() {
            text += &format!("**Blocked** · {}\n\n", line(blocker))
        }
        for task in t["tasks"].as_array().into_iter().flatten() {
            text += &format!(
                "### {} · {} · {}\n\n{} · {} · planned tests\n\n",
                line(&task["id"]),
                line(&task["title"]),
                line(&task["owner"]),
                line(&task["path"]),
                line(&task["ac"])
            );
            for k in ["positive", "negative", "boundary", "abuse", "fixture"] {
                text += &format!("- {}\n", line(&task["test"][k]));
            }
            text += "\n";
        }
    }
    text += "## Decisions and limits\n\n";
    for k in ["g1", "waiver", "revision_request", "security", "g2"] {
        let d = &p["decisions"][k];
        if d.is_object() {
            text += &format!(
                "**{k}** · {} · {} · {} {}\n\n",
                line(&d["actor"]),
                line(&d["choice"]),
                line(&d["reason"]),
                line(&d["risk"])
            );
        }
    }
    text += "No provider costs or external writes. Check the current server receipt before relying on a reviewed plan.\n";
    text
}
fn package(s: &Value, id: &str, version: i64) -> Api<Value> {
    let reviewed = s["stage"] == "reviewed";
    let mut brief = s["brief"].clone();
    if let Some(map) = brief.as_object_mut() {
        map.remove("need");
    }
    let mut p = json!({"format":"factorium.idea.v1","id":id,"version":version,"workspace":PROJECT,"generation":s["generation"],
 "summary":s["input"]["summary"],"kind":s["input"]["kind"],"status":if reviewed{"Reviewed"}else{"Unreviewed · planning only"},
 "external_writes":false,"automation":"Handoff only. This list workflow exceeds the single-function adapter.",
 "brief":brief,"reports":s["reports"],"library":s["library"],"scope":s["scope"],"journey":s["journey"],"definition":s["definition"],"technical":s["technical"],
 "decisions":{"g1":s["g1"],"waiver":s["waiver"],"security":s["security"],"g2":s["g2"],"revision_request":s["revision_request"]},
 "spend":{"currency":"USD","reserved":0,"settled":0,"cap":0,"provider":"local-fixture"}});
    let md = markdown(&p);
    p["markdown_sha256"] = json!(hash(&md));
    Ok(json!({"digest":hash(p.to_string()),"manifest":p,"markdown":md}))
}
#[derive(Deserialize)]
pub(super) struct Export {
    id: String,
    version: i64,
}
pub(super) async fn export(
    State(app): State<App>,
    h: HeaderMap,
    Json(b): Json<Export>,
) -> Api<impl IntoResponse> {
    csrf(&h)?;
    let mut a = member(&app, &h).await?;
    if a.role != "operator" {
        return Err(Error::Forbidden);
    }
    let s:Value=sqlx::query_scalar("SELECT state FROM ideas WHERE id=$1 AND author=$2 AND version=$3 AND EXISTS (SELECT FROM projects p WHERE open AND p.version=(state->>'generation')::bigint) FOR SHARE").bind(&b.id).bind(&a.actor).bind(b.version).fetch_optional(&mut *a.tx).await?.ok_or(Error::Conflict)?;
    let now: i64 = sqlx::query_scalar("SELECT extract(epoch from clock_timestamp())::bigint")
        .fetch_one(&mut *a.tx)
        .await?;
    if let Some(r) = s["reports"].as_array()
        && (!valid_reports(&s, r) || s["expires"].as_i64().unwrap_or(0) <= now)
    {
        return Err(Error::Conflict);
    }
    if s["stage"] == "reviewed" {
        journey::current(&mut a.tx, &s, now).await?;
        ready(&mut a.tx, &s).await?;
        if s["g2"]["expires"].as_i64().unwrap_or(0) <= now
            || !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT FROM memberships WHERE actor=$1 AND role='approver')",
            )
            .bind(s["g2"]["actor"].as_str())
            .fetch_one(&mut *a.tx)
            .await?
        {
            return Err(Error::Conflict);
        }
    }
    let packet = package(&s, &b.id, b.version)?;
    if s["stage"] == "reviewed" && packet["digest"] != s["receipt"] {
        return Err(Error::Conflict);
    }
    a.audit(
        "factory.idea.export",
        json!({"id":b.id,"version":b.version,"digest":packet["digest"]}),
    )
    .await?;
    a.tx.commit().await?;
    Ok(([("cache-control", "no-store")], Json(packet)))
}
