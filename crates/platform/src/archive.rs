//! Delivery is at least once. Acknowledgement follows an independent commit.
use super::*;
const STORE: &str = "factorium_archive";
pub async fn init(db: &PgPool, opts: PgConnectOptions) -> anyhow::Result<()> {
    if !sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname=$1)")
        .bind(STORE)
        .fetch_one(db)
        .await?
    {
        sqlx::query("CREATE DATABASE factorium_archive")
            .execute(db)
            .await?;
    }
    let store = PgPoolOptions::new()
        .connect_with(opts.database(STORE))
        .await?;
    sqlx::raw_sql("REVOKE ALL ON DATABASE factorium_archive FROM PUBLIC;
 GRANT CONNECT ON DATABASE factorium_archive TO factorium_forwarder;
 CREATE TABLE IF NOT EXISTS records(id bigint PRIMARY KEY, entry jsonb NOT NULL, ingested timestamptz NOT NULL DEFAULT clock_timestamp());
 GRANT SELECT,INSERT ON records TO factorium_forwarder;").execute(&store).await?;
    Ok(())
}
async fn flush(src: &PgPool, sink: &PgPool) -> anyhow::Result<()> {
    sqlx::query("SELECT report_stops()").execute(src).await?;
    loop {
        let mut tx = src.begin().await?;
        let rows:Vec<(i64,Value)>=sqlx::query_as("SELECT id,entry FROM audit_queue WHERE delivered IS NULL ORDER BY id LIMIT 256 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let ids = rows.iter().map(|v| v.0).collect::<Vec<_>>();
        let entries = rows.into_iter().map(|v| v.1).collect::<Vec<_>>();
        let mut dest = sink.begin().await?;
        sqlx::query("INSERT INTO records(id,entry) SELECT * FROM unnest($1::bigint[],$2::jsonb[]) ON CONFLICT DO NOTHING")
 .bind(&ids).bind(&entries).execute(&mut *dest).await?;
        let matched:i64=sqlx::query_scalar("SELECT count(*) FROM records JOIN unnest($1::bigint[],$2::jsonb[]) AS expected(id,entry) USING(id,entry)")
 .bind(&ids).bind(&entries).fetch_one(&mut *dest).await?;
        anyhow::ensure!(matched == ids.len() as i64, "archive mismatch");
        dest.commit().await?;
        sqlx::query("UPDATE audit_queue SET delivered=clock_timestamp() WHERE id=ANY($1)")
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
}
pub async fn run(src: PgPool, opts: PgConnectOptions, repeat: bool) -> anyhow::Result<()> {
    let sink = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_lazy_with(opts.database(STORE));
    loop {
        let result = flush(&src, &sink).await;
        if !repeat {
            return result;
        }
        if result.is_err() {
            eprintln!("Audit delivery deferred. Check the archive and outstanding queue.")
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}
