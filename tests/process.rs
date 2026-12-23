//! Program as it is deployed: started with settings, stopped with signal.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sqlx::{ConnectOptions, PgPool};

/// Only hang reaches it.
const LATE: Duration = Duration::from_secs(60);

fn lynx(settings: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_lynx"));
    command
        .current_dir("/")
        .env_clear()
        .envs(settings.iter().copied());
    command
}

#[test]
fn a_wrong_setting_stops_the_start_and_is_named() {
    for (name, value) in [
        ("AUTH_MODE", "cloudfare"),
        ("DISABLE_AUTH", "maybe"),
        ("REDIRECT_STATUS_CODE", "370"),
        ("DATABASE_MAX_CONNECTIONS", "0"),
        ("CACHE_MAX_ENTRIES", "-1"),
        ("CACHE_FLUSH_INTERVAL_SECS", "0"),
        ("ACTOR_BUFFER_SIZE", "0"),
        ("ACTOR_FLUSH_INTERVAL_MS", "0"),
        ("SHORT_CODE_MAX_LENGTH", "ten"),
        ("ANALYTICS_FLUSH_INTERVAL_SECS", "0"),
        ("ANALYTICS_TRUSTED_PROXY_MODE", "nginx"),
        ("ANALYTICS_TRUSTED_PROXIES", "10.0.0.0/8, home"),
        ("ANALYTICS_NUM_TRUSTED_PROXIES", "one"),
    ] {
        let mut settings = vec![("DATABASE_URL", "postgres://unused"), (name, value)];
        if name.starts_with("ANALYTICS") {
            settings.push(("ANALYTICS_ENABLED", "true"));
        }
        let ended = lynx(&settings).output().unwrap();
        assert!(!ended.status.success(), "{name}");
        let said = String::from_utf8_lossy(&ended.stderr).into_owned();
        assert!(said.starts_with(&format!("Error: {name}")), "{said}");
    }
}

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn eventually<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(start.elapsed() < LATE, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[sqlx::test]
async fn a_request_that_never_ends_costs_no_clicks_at_shutdown(db: PgPool) {
    lynx::db::links::create(&db, "go", "https://example.com", None)
        .await
        .unwrap();
    let database = db.connect_options().to_url_lossy().to_string();
    let (api, redirect) = (free_port(), free_port());
    let mut server = Running(
        lynx(&[
            ("DATABASE_URL", &database),
            ("API_ADDR", &format!("127.0.0.1:{api}")),
            ("REDIRECT_ADDR", &format!("127.0.0.1:{redirect}")),
            ("CACHE_FLUSH_INTERVAL_SECS", "3600"),
        ])
        .stdout(Stdio::null())
        .spawn()
        .unwrap(),
    );
    let connect = |port| eventually("no answer", || TcpStream::connect(("127.0.0.1", port)).ok());

    let mut visitor = connect(redirect);
    visitor
        .write_all(b"GET /go HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut answer = String::new();
    visitor.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 308"), "{answer}");
    let mut stuck = connect(api);
    stuck
        .write_all(b"POST /api/urls HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 9\r\n\r\n{")
        .unwrap();

    let id = server.0.id().to_string();
    Command::new("kill").args(["-TERM", &id]).status().unwrap();
    let ended = eventually("still running", || server.0.try_wait().unwrap());
    assert!(ended.success());
    let link = lynx::db::links::get(&db, "go").await.unwrap().unwrap();
    assert_eq!(link.clicks, 1);
}
