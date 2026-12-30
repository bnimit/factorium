use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
#[derive(Deserialize, Serialize)]
struct Line {
    day: String,
    meal: String,
    ingredient: String,
    unit: String,
    amount: i32,
}
type Reply = Result<Json<Vec<Line>>, StatusCode>;
const ERR: StatusCode = StatusCode::CONFLICT;
async fn list(State(db): State<PgPool>) -> Reply {
    let rows = sqlx::query_as::<_, (String, String, String, String, i32)>(
        "SELECT day,meal,ingredient,unit,amount FROM ingredients ORDER BY day,meal,ingredient,unit",
    )
    .fetch_all(&db)
    .await
    .map_err(|_| ERR)?;
    Ok(Json(
        rows.into_iter()
            .map(|(day, meal, ingredient, unit, amount)| Line {
                day,
                meal,
                ingredient,
                unit,
                amount,
            })
            .collect(),
    ))
}
fn valid(n: i32) -> bool {
    (1..=99999).contains(&n)
}
async fn change(State(db): State<PgPool>, Json(a): Json<Line>) -> Reply {
    if !valid(a.amount)
        || ![&a.day, &a.meal, &a.ingredient, &a.unit]
            .iter()
            .all(|s| !s.trim().is_empty() && s.len() <= 80)
    {
        return Err(ERR);
    }
    let mut tx = db.begin().await.map_err(|_| ERR)?;
    sqlx::query("INSERT INTO meals VALUES ($1,$2) ON CONFLICT DO NOTHING")
        .bind(&a.day)
        .bind(&a.meal)
        .execute(&mut *tx)
        .await
        .map_err(|_| ERR)?;
    sqlx::query("INSERT INTO ingredients VALUES($1,$2,$3,$4,$5) ON CONFLICT(day,meal,ingredient,unit) DO UPDATE SET amount=ingredients.amount+excluded.amount").bind(a.day).bind(a.meal).bind(a.ingredient).bind(a.unit).bind(a.amount).execute(&mut *tx).await.map_err(|_|ERR)?;
    tx.commit().await.map_err(|_| ERR)?;
    list(State(db)).await
}
pub fn routes(db: PgPool) -> Router {
    Router::new()
        .route("/entries", get(list).post(change))
        .with_state(db)
}
#[test]
fn no_negative_amount() {
    assert!(!valid(-1))
}
