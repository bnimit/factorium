use axum::{Json, Router, extract::State, http::StatusCode as Status, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

pub const PEOPLE: i32 = __COUNT__;
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub amount_cents: i32,
    pub people: i32,
}
impl Item {
    pub fn valid(&self) -> bool {
        self.people == PEOPLE
            && self.id.len() == 36
            && self.id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
                }
            })
            && !self.label.trim().is_empty()
            && !self.label.contains('\0')
            && self.label.chars().count() <= 80
            && (1..=99999999).contains(&self.amount_cents)
    }
}
#[derive(Serialize)]
struct Bill {
    items: Vec<Item>,
    total_cents: i64,
    shares_cents: Vec<i64>,
}
pub fn shares(total: i64) -> Vec<i64> {
    let n = i64::from(PEOPLE);
    (0..n)
        .map(|i| total / n + i64::from(i < total % n))
        .collect()
}
type Response = Result<Json<Bill>, Status>;
const FAILED: Status = Status::SERVICE_UNAVAILABLE;
async fn list(c: &mut sqlx::PgConnection) -> Response {
    let rows = sqlx::query_as::<_, (String, String, i32, i32)>(
        "SELECT id::text,label,amount_cents,people FROM line_items ORDER BY added DESC",
    )
    .fetch_all(c)
    .await
    .map_err(|_| FAILED)?;
    let items: Vec<_> = rows
        .into_iter()
        .map(|(id, label, amount_cents, people)| Item {
            id,
            label,
            amount_cents,
            people,
        })
        .collect();
    let total_cents = items.iter().map(|i| i64::from(i.amount_cents)).sum();
    Ok(Json(Bill {
        items,
        total_cents,
        shares_cents: shares(total_cents),
    }))
}
async fn history(State(db): State<PgPool>) -> Response {
    let mut c = db.acquire().await.map_err(|_| FAILED)?;
    list(&mut c).await
}
async fn save(State(db): State<PgPool>, Json(item): Json<Item>) -> Response {
    if !item.valid() {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    let mut tx = db.begin().await.map_err(|_| FAILED)?;
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
    let current = list(&mut tx).await?;
    if let Some(old) = current.0.items.iter().find(|v| v.id == item.id) {
        if old != &item {
            return Err(Status::CONFLICT);
        }
        return Ok(current);
    }
    if current.0.items.len() >= 50 {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    sqlx::query(
        "INSERT INTO line_items(id,label,amount_cents,people) VALUES($1::text::uuid,$2,$3,$4)",
    )
    .bind(item.id)
    .bind(item.label)
    .bind(item.amount_cents)
    .bind(item.people)
    .execute(&mut *tx)
    .await
    .map_err(|_| FAILED)?;
    let bill = list(&mut tx).await?;
    tx.commit().await.map_err(|_| FAILED)?;
    Ok(bill)
}
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/items", get(history).post(save))
        .with_state(pool)
}
