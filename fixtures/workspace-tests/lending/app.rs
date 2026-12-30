use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
#[derive(Serialize)]
struct Tool {
    name: String,
    owner: String,
    borrower: Option<String>,
    pending: Vec<String>,
}
#[derive(Deserialize)]
struct Action {
    actor: String,
    action: String,
    tool: String,
    borrower: Option<String>,
}
type Reply = Result<Json<Vec<Tool>>, StatusCode>;
const ERR: StatusCode = StatusCode::CONFLICT;
async fn list(State(db): State<PgPool>) -> Reply {
    let rows=sqlx::query_as::<_,(String,String,Option<String>,Vec<String>)>("SELECT name, owner, (SELECT borrower FROM requests WHERE tool=name AND status='active'), ARRAY(SELECT borrower FROM requests WHERE tool=name AND status='pending' ORDER BY borrower) FROM tools ORDER BY name").fetch_all(&db).await.map_err(|_|ERR)?;
    Ok(Json(
        rows.into_iter()
            .map(|(name, owner, borrower, pending)| Tool {
                name,
                owner,
                borrower,
                pending,
            })
            .collect(),
    ))
}
fn person(s: &str) -> bool {
    matches!(s, "Ada" | "Bea" | "Cy")
}
async fn change(State(db): State<PgPool>, Json(a): Json<Action>) -> Reply {
    if !person(&a.actor) || a.tool.trim().is_empty() || a.tool.len() > 80 {
        return Err(ERR);
    }
    let mut tx = db.begin().await.map_err(|_| ERR)?;
    sqlx::query("INSERT INTO people VALUES ('Ada'),('Bea'),('Cy') ON CONFLICT DO NOTHING")
        .execute(&mut *tx)
        .await
        .map_err(|_| ERR)?;
    let q = match a.action.as_str() {
        "list" => "INSERT INTO tools VALUES($1,$2)",
        "request" => {
            "INSERT INTO requests SELECT name,$2,'pending' FROM tools WHERE name=$1 AND owner<>$2 AND NOT EXISTS (SELECT FROM requests WHERE tool=$1 AND status='active') ON CONFLICT(tool,borrower) DO UPDATE SET status='pending' WHERE requests.status='returned'"
        }
        "approve" => {
            "UPDATE requests SET status='active' WHERE tool=$1 AND borrower=$3 AND status='pending' AND EXISTS (SELECT FROM tools WHERE name=$1 AND owner=$2)"
        }
        "return" => {
            "UPDATE requests SET status='returned' WHERE tool=$1 AND status='active' AND EXISTS (SELECT FROM tools WHERE name=$1 AND owner=$2)"
        }
        _ => return Err(ERR),
    };
    let mut query = sqlx::query(q).bind(&a.tool).bind(&a.actor);
    if a.action == "approve" {
        query = query.bind(a.borrower);
    }
    if query
        .execute(&mut *tx)
        .await
        .map_err(|_| ERR)?
        .rows_affected()
        != 1
    {
        return Err(ERR);
    }
    tx.commit().await.map_err(|_| ERR)?;
    list(State(db)).await
}
pub fn routes(db: PgPool) -> Router {
    Router::new()
        .route("/entries", get(list).post(change))
        .with_state(db)
}
#[test]
fn rejects_unknown_people() {
    assert!(!person("Unknown"))
}
