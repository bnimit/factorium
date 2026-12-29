use axum::{Json, Router, extract::State, http::StatusCode as Status, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub day: String,
    pub mood: String,
    pub note: Option<String>,
    pub revision: i32,
    pub tag: Option<String>,
}
impl Entry {
    pub fn valid(&self) -> bool {
        self.day.len() == 10
            && self.day.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
            && matches!(self.mood.as_str(), "Good" | "Okay" | "Low")
            && self
                .note
                .as_ref()
                .is_none_or(|n| !n.contains('\0') && n.chars().count() <= 120)
            && self.tag.as_ref().is_none_or(|t| {
                !t.is_empty()
                    && t.trim() == t
                    && t.chars().count() <= 24
                    && !t.chars().any(char::is_control)
            })
            && (0..i32::MAX).contains(&self.revision)
    }
}
type Row = (String, String, Option<String>, i32, Option<String>);
type Response = Result<Json<Vec<Entry>>, Status>;
const FAILED: Status = Status::SERVICE_UNAVAILABLE;

async fn list(c: &mut sqlx::PgConnection) -> Response {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT day::text,mood,note,revision,tag FROM check_ins ORDER BY day DESC LIMIT __COUNT__",
    )
    .fetch_all(c)
    .await
    .map_err(|_| FAILED)?;
    Ok(Json(
        rows.into_iter()
            .map(|(day, mood, note, revision, tag)| Entry {
                day,
                mood,
                note,
                revision,
                tag,
            })
            .collect(),
    ))
}
async fn history(State(db): State<PgPool>) -> Response {
    let mut c = db.acquire().await.map_err(|_| FAILED)?;
    list(&mut c).await
}
async fn save(State(db): State<PgPool>, Json(e): Json<Entry>) -> Response {
    if !e.valid() {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    let mut tx = db.begin().await.map_err(|_| FAILED)?;
    let statement = if e.revision == 0 {
        "INSERT INTO check_ins(day,mood,note,revision,tag) SELECT $1::text::date,$2,$3,$4+1,$5 WHERE $1::text::date BETWEEN current_date-365 AND current_date+1 ON CONFLICT DO NOTHING"
    } else {
        "UPDATE check_ins SET mood=$2,note=$3,tag=$5,revision=revision+1 WHERE day=$1::text::date AND revision=$4"
    };
    let changed = sqlx::query(statement)
        .bind(&e.day)
        .bind(&e.mood)
        .bind(&e.note)
        .bind(e.revision)
        .bind(&e.tag)
        .execute(&mut *tx)
        .await
        .map_err(|err| {
            if matches!(err, sqlx::Error::Database(_)) {
                Status::UNPROCESSABLE_ENTITY
            } else {
                FAILED
            }
        })?;
    if changed.rows_affected() == 0 {
        let existing=sqlx::query_as::<_,Row>("SELECT day::text,mood,note,revision,tag FROM check_ins WHERE day=$1::text::date FOR UPDATE")
 .bind(&e.day).fetch_optional(&mut *tx).await.map_err(|_|FAILED)?.ok_or(Status::UNPROCESSABLE_ENTITY)?;
        if existing != (e.day, e.mood, e.note, e.revision + 1, e.tag) {
            return Err(Status::CONFLICT);
        }
    }
    let rows = list(&mut tx).await?;
    tx.commit().await.map_err(|_| FAILED)?;
    Ok(rows)
}
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/entries", get(history).post(save))
        .with_state(pool)
}
