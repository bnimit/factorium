use axum::{Json, Router, extract::State, http::StatusCode as Status, routing::get};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

mod fields;
#[derive(Serialize)]
struct Record {
    day: String,
    revision: i32,
    cells: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Write {
    day: String,
    revision: i32,
    cells: Option<Vec<String>>,
}
type Response = Result<Json<Vec<Record>>, Status>;
const FAILED: Status = Status::SERVICE_UNAVAILABLE;

fn valid(cells: &[String]) -> bool {
    cells.len() == fields::RULES.len()
        && cells.iter().map(String::len).sum::<usize>() <= 2200
        && cells
            .iter()
            .zip(fields::RULES)
            .all(|(s, (kind, required, options))| {
                if s.trim().is_empty() {
                    return !required && s.is_empty();
                }
                if s.len() > 800
                    || s.chars()
                        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                {
                    return false;
                }
                match *kind {
                    "number" => s
                        .parse::<f64>()
                        .is_ok_and(|n| n.is_finite() && n.abs() <= 1e12),
                    "date" => date(s),
                    "choice" => options.contains(&s.as_str()),
                    "text" => s.chars().count() <= 120,
                    "note" => s.chars().count() <= 200,
                    _ => false,
                }
            })
}
fn date(s: &str) -> bool {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let y = s[..4].parse::<u32>().unwrap();
    let m = s[5..7].parse::<usize>().unwrap();
    let d = s[8..].parse::<u32>().unwrap();
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    y > 0
        && m > 0
        && m <= 12
        && d > 0
        && d <= [
            31,
            28 + u32::from(leap),
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ][m - 1]
}
async fn list(c: &mut sqlx::PgConnection) -> Response {
    let rows = sqlx::query_as::<_, (String, i32, Vec<String>)>(
        "SELECT day,revision,cells FROM entries ORDER BY day DESC",
    )
    .fetch_all(c)
    .await
    .map_err(|_| FAILED)?;
    Ok(Json(
        rows.into_iter()
            .map(|(day, revision, cells)| Record {
                day,
                revision,
                cells,
            })
            .collect(),
    ))
}
async fn get_all(State(db): State<PgPool>) -> Response {
    let mut c = db.acquire().await.map_err(|_| FAILED)?;
    list(&mut c).await
}
async fn write(State(db): State<PgPool>, Json(w): Json<Write>) -> Response {
    if w.day.len() != 46
        || !w.day.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
        || w.revision < 0
        || w.cells.as_ref().is_some_and(|v| !valid(v))
    {
        return Err(Status::UNPROCESSABLE_ENTITY);
    }
    let mut tx = db.begin().await.map_err(|_| FAILED)?;
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
    let result=match w.cells {
        Some(cells) if w.revision==0=>{
            sqlx::query("INSERT INTO entries(day,revision,cells) SELECT $1,1,$2 WHERE (SELECT count(*) FROM entries)<100 ON CONFLICT DO NOTHING")
            .bind(w.day).bind(cells).execute(&mut *tx).await
        }
        Some(cells)=>sqlx::query("UPDATE entries SET cells=$1,revision=revision+1 WHERE day=$2 AND revision=$3")
            .bind(cells).bind(w.day).bind(w.revision).execute(&mut *tx).await,
        None=>sqlx::query("DELETE FROM entries WHERE day=$1 AND revision=$2")
            .bind(w.day).bind(w.revision).execute(&mut *tx).await
    }.map_err(|_|FAILED)?;
    if result.rows_affected() != 1 {
        return Err(Status::CONFLICT);
    }
    let rows = list(&mut tx).await?;
    tx.commit().await.map_err(|_| FAILED)?;
    Ok(rows)
}
pub fn routes(db: PgPool) -> Router {
    Router::new()
        .route("/entries", get(get_all).post(write))
        .with_state(db)
}

#[test]
fn checks() {
    assert!(date("2024-02-29") && !date("2025-02-29"));
    assert!(!valid(&[]));
    let mut record: Vec<String> = fields::RULES
        .iter()
        .map(|(kind, _, options)| {
            match *kind {
                "choice" => options[0],
                "date" => "2026-01-30",
                "number" => "1.5",
                _ => "Value",
            }
            .to_owned()
        })
        .collect();
    assert!(valid(&record));
    record[0].clear();
    assert!(!valid(&record));
}
