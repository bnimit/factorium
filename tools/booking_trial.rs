//! Disposable service fixture. Only fixed SQL and test identities, no host bindings.
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::Duration,
};

fn request(input: &str, users: &[String]) -> (u16, String) {
    let Some(index) = users.iter().position(|token| {
        input.lines().any(|line| {
            line.strip_prefix("Authorization: Bearer ")
                .or_else(|| line.strip_prefix("authorization: Bearer "))
                == Some(token.as_str())
        })
    }) else {
        return (401, String::new());
    };
    let (verb, sql) = match input.lines().next() {
        Some("POST /slot HTTP/1.1") => (
            "book",
            "INSERT INTO bookings(slot) VALUES(9) ON CONFLICT DO NOTHING RETURNING slot",
        ),
        Some("GET /slot HTTP/1.1") => ("list", "SELECT count(*) FROM bookings"),
        _ => return (404, String::new()),
    };
    let name = if index == 0 { "red" } else { "blue" };
    let Ok(result) = Command::new("psql")
        .args([
            "-XAtq",
            "-v",
            "ON_ERROR_STOP=1",
            "-h",
            "db",
            "-U",
            name,
            "-d",
            "trial",
            "-c",
            sql,
        ])
        .env("PGCONNECT_TIMEOUT", "3")
        .env("PGPASSWORD", fs::read_to_string(name).unwrap())
        .output()
    else {
        return (503, String::new());
    };
    if !result.status.success() {
        return (503, String::new());
    }
    let body = String::from_utf8_lossy(&result.stdout).trim().to_owned();
    (
        if verb == "book" && body.is_empty() {
            409
        } else {
            200
        },
        body,
    )
}
fn serve(mut stream: TcpStream, users: Vec<String>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    let mut buffer = [0; 4096];
    let mut n = 0;
    while n < buffer.len() {
        let count = stream.read(&mut buffer[n..])?;
        if count == 0 {
            return Ok(());
        }
        n += count;
        if buffer[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let (status, body) = request(&String::from_utf8_lossy(&buffer[..n]), &users);
    write!(
        stream,
        "HTTP/1.1 {status} Result\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
fn main() {
    let users: Vec<_> = fs::read_to_string("tokens")
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(users.len(), 2);
    for stream in TcpListener::bind("0.0.0.0:8080")
        .unwrap()
        .incoming()
        .flatten()
    {
        let ids = users.clone();
        std::thread::spawn(move || {
            let _ = serve(stream, ids);
        });
    }
}
