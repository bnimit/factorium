use axum::{Json, Router, extract::State, http::StatusCode as Status, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

#[derive(Deserialize, Serialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Entry {
    day: String,
    mood: i32,
    note: String,
    revision: i32,
}

impl Entry {
    fn valid(&self) -> bool {
        self.day.len() == 10
            && self.day.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
            && (1..=5).contains(&self.mood)
            && self.note.chars().count() <= 280
            && !self.note.contains('\0')
            && (0..i32::MAX).contains(&self.revision)
    }
}

type Row = (String, i32, String, i32);

fn entry((day, mood, note, revision): Row) -> Entry {
    Entry {
        day,
        mood,
        note,
        revision,
    }
}

async fn history(State(db): State<PgPool>) -> Result<Json<Vec<Entry>>, Status> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT day::text,mood,note,revision FROM entries ORDER BY day DESC LIMIT 366",
    )
    .fetch_all(&db)
    .await
    .map_err(|_| Status::SERVICE_UNAVAILABLE)?;
    Ok(Json(rows.into_iter().map(entry).collect()))
}

async fn save(State(db): State<PgPool>, Json(e): Json<Entry>) -> Result<Json<Entry>, Status> {
    if !e.valid() {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    // One check-in per calendar day. Never overwrite a newer revision on retry.
    let query = if e.revision == 0 {
        "INSERT INTO entries(day,mood,note,revision)
         SELECT $1::text::date,$2,$3,$4+1 WHERE $1::text::date BETWEEN
         current_date-364 AND current_date+1 ON CONFLICT DO NOTHING
         RETURNING day::text,mood,note,revision"
    } else {
        "UPDATE entries SET mood=$2,note=$3,revision=revision+1
         WHERE day=$1::text::date AND revision=$4 RETURNING day::text,mood,note,revision"
    };
    let saved = sqlx::query_as::<_, Row>(query)
        .bind(&e.day)
        .bind(e.mood)
        .bind(&e.note)
        .bind(e.revision)
        .fetch_optional(&db)
        .await
        .map_err(|err| match err {
            sqlx::Error::Database(_) => Status::UNPROCESSABLE_ENTITY,
            _ => Status::SERVICE_UNAVAILABLE,
        })?;
    if let Some(row) = saved {
        return Ok(Json(entry(row)));
    }
    let row = sqlx::query_as::<_, Row>(
        "SELECT day::text,mood,note,revision FROM entries WHERE day=$1::text::date",
    )
    .bind(&e.day)
    .fetch_optional(&db)
    .await
    .map_err(|_| Status::SERVICE_UNAVAILABLE)?
    .ok_or(Status::UNPROCESSABLE_ENTITY)?;
    let current = entry(row);
    if current.revision == e.revision + 1 && current.note == e.note && current.mood == e.mood {
        return Ok(Json(current));
    }
    Err(Status::CONFLICT)
}

pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/entries", get(history).post(save))
        .with_state(pool)
}

#[test]
fn rejects_invalid_input() {
    let mut e = Entry {
        day: "2026-12-01".into(),
        mood: 3,
        note: "".into(),
        revision: 0,
    };
    assert!(e.valid());
    e.mood = 6;
    assert!(!e.valid());
    e.mood = 3;
    e.note = "a".repeat(281);
    assert!(!e.valid());
}
