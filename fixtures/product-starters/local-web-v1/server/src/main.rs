mod app;
use std::io::{Read, Write};

// Keep the HTTP request side open until Axum finishes the response.
// The host never publishes a container port.
fn relay() -> std::io::Result<()> {
    let timeout = std::time::Duration::from_secs(6);
    let mut stream = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], 8080).into(), timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let mut request = Vec::new();
    std::io::stdin().take(8192).read_to_end(&mut request)?;
    stream.write_all(&request)?;
    std::io::copy(&mut stream.take(1_000_000), &mut std::io::stdout())?;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("relay") {
        return relay().expect("local API unavailable");
    }
    let url = std::fs::read_to_string("/tmp/connection").expect("missing runtime connection");
    let pool = sqlx::PgPool::connect(&url)
        .await
        .expect("storage unavailable");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080")
        .await
        .unwrap();
    axum::serve(listener, app::routes(pool)).await.unwrap();
}
