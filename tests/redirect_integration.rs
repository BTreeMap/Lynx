//! The redirect server, driven over real sockets.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use lynx::analytics::AnalyticsAggregator;
use lynx::config::AnalyticsConfig;
use lynx::redirect::{RedirectOptions, RedirectServer};
use lynx::storage::{CachedStorage, SqliteStorage, Storage};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Harness {
    storage: Arc<CachedStorage>,
    address: SocketAddr,
    server: RedirectServer,
}

async fn storage() -> Arc<CachedStorage> {
    let inner = Arc::new(SqliteStorage::new("sqlite::memory:", 5).await.unwrap());
    inner.init().await.unwrap();
    CachedStorage::new(inner, 1_000, 5, 1_000, 10).into()
}

fn options() -> RedirectOptions {
    RedirectOptions {
        status: StatusCode::PERMANENT_REDIRECT,
        analytics: None,
        flush_interval: Duration::from_millis(10),
        cores: 2,
    }
}

async fn start_with(storage: Arc<CachedStorage>, options: RedirectOptions) -> Harness {
    // As deployed: an IPv6 socket that IPv4 clients reach, where there is IPv6.
    let any: [SocketAddr; 2] = [([0; 16], 0).into(), ([0; 4], 0).into()];
    let listener = TcpListener::bind(&any[..]).await.unwrap();
    let address = ([127, 0, 0, 1], listener.local_addr().unwrap().port()).into();
    let server = RedirectServer::start(listener, Arc::clone(&storage), options).unwrap();
    Harness {
        storage,
        address,
        server,
    }
}

async fn start() -> Harness {
    start_with(storage().await, options()).await
}

impl Harness {
    async fn link(&self, code: &str, url: &str) {
        self.storage
            .create_with_code(code, url, Some("owner"))
            .await
            .unwrap();
    }

    /// Sends bytes and returns everything the server answers before it closes.
    async fn exchange(&self, request: &str) -> String {
        let mut stream = TcpStream::connect(self.address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
            .await
            .expect("server did not close the connection")
            .unwrap();
        String::from_utf8(response).unwrap()
    }

    async fn get(&self, path: &str) -> String {
        self.exchange(&format!(
            "GET {path} HTTP/1.1\r\nhost: t\r\nconnection: close\r\n\r\n"
        ))
        .await
    }

    /// Stops the server, which hands every pending click to storage, and
    /// returns the stored count.
    async fn clicks_after_shutdown(self, code: &str) -> i64 {
        self.server.shutdown().await;
        self.storage.shutdown().await;
        let link = self.storage.get_authoritative(code).await.unwrap();
        link.unwrap().clicks
    }
}

fn status(response: &str) -> &str {
    response.split("\r\n").next().unwrap()
}

fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
    let head = response.split("\r\n\r\n").next().unwrap();
    head.split("\r\n")
        .skip(1)
        .filter_map(|line| line.split_once(": "))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

#[tokio::test(flavor = "multi_thread")]
async fn an_active_link_redirects_and_counts_one_click() {
    let harness = start().await;
    harness.link("go", "https://example.com/destination").await;

    let response = harness.get("/go").await;

    assert_eq!(status(&response), "HTTP/1.1 308 Permanent Redirect");
    assert_eq!(
        header(&response, "location"),
        Some("https://example.com/destination")
    );
    assert_eq!(header(&response, "content-length"), Some("0"));
    assert_eq!(header(&response, "connection"), Some("close"));
    assert!(header(&response, "date").is_some());
    assert_eq!(harness.clicks_after_shutdown("go").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_code_is_percent_decoded_and_the_query_ignored() {
    let harness = start().await;
    harness.link("a b", "https://example.com/space").await;

    let response = harness.get("/a%20b?utm=1").await;

    assert_eq!(
        header(&response, "location"),
        Some("https://example.com/space")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn head_gets_the_headers_without_a_body() {
    let harness = start().await;
    harness.link("go", "https://example.com").await;

    let found = harness
        .exchange("HEAD /go HTTP/1.1\r\nconnection: close\r\n\r\n")
        .await;
    let missing = harness
        .exchange("HEAD /nope HTTP/1.1\r\nconnection: close\r\n\r\n")
        .await;

    assert_eq!(status(&found), "HTTP/1.1 308 Permanent Redirect");
    assert_eq!(status(&missing), "HTTP/1.1 404 Not Found");
    assert_eq!(header(&missing, "content-length"), Some("33"));
    assert_eq!(body(&missing), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_root_path_reports_health() {
    let harness = start().await;

    let response = harness.get("/").await;

    assert_eq!(status(&response), "HTTP/1.1 200 OK");
    assert_eq!(body(&response), r#"{"status":"OK"}"#);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_code_is_not_found_and_stays_uncounted() {
    let harness = start().await;

    let response = harness.get("/nope").await;

    assert_eq!(status(&response), "HTTP/1.1 404 Not Found");
    assert_eq!(body(&response), "There is no link at this address.");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deactivated_link_is_gone_and_stays_uncounted() {
    let harness = start().await;
    harness.link("off", "https://example.com").await;
    harness.storage.deactivate("off").await.unwrap();

    let response = harness.get("/off").await;

    assert_eq!(status(&response), "HTTP/1.1 410 Gone");
    assert_eq!(body(&response), "This link is no longer active.");
    assert_eq!(harness.clicks_after_shutdown("off").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn deactivation_reaches_links_every_core_already_holds() {
    let harness = start().await;
    harness.link("one", "https://example.com/1").await;
    harness.link("many", "https://example.com/2").await;
    // Connections are dealt to cores in turn; four warm both cores twice.
    for _ in 0..4 {
        assert!(status(&harness.get("/one").await).contains("308"));
        assert!(status(&harness.get("/many").await).contains("308"));
    }

    harness.storage.deactivate("one").await.unwrap();
    for _ in 0..4 {
        assert_eq!(status(&harness.get("/one").await), "HTTP/1.1 410 Gone");
    }

    assert_eq!(
        harness
            .storage
            .bulk_deactivate_user_links("owner")
            .await
            .unwrap(),
        1
    );
    for _ in 0..4 {
        assert_eq!(status(&harness.get("/many").await), "HTTP/1.1 410 Gone");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pipelined_requests_are_answered_in_order() {
    let harness = start().await;
    harness.link("a", "https://example.com/a").await;
    harness.link("b", "https://example.com/b").await;

    let response = harness
        .exchange(concat!(
            "GET /a HTTP/1.1\r\n\r\n",
            "GET /missing HTTP/1.1\r\n\r\n",
            "GET /b HTTP/1.1\r\n\r\n",
            "GET /a HTTP/1.1\r\nconnection: close\r\n\r\n",
            "GET /b HTTP/1.1\r\n\r\n",
        ))
        .await;

    let lines: Vec<&str> = response
        .split("HTTP/1.1 ")
        .skip(1)
        .flat_map(|answer| answer.split("\r\n"))
        .filter(|line| {
            line.ends_with("Redirect") || line.ends_with("Found") || line.starts_with("location: ")
        })
        .collect();
    assert_eq!(
        lines,
        [
            "308 Permanent Redirect",
            "location: https://example.com/a",
            "404 Not Found",
            "308 Permanent Redirect",
            "location: https://example.com/b",
            "308 Permanent Redirect",
            "location: https://example.com/a",
        ],
        "nothing after `connection: close` is answered"
    );
    let storage = Arc::clone(&harness.storage);
    assert_eq!(harness.clicks_after_shutdown("a").await, 2);
    let b = storage.get_authoritative("b").await.unwrap().unwrap();
    assert_eq!(b.clicks, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_split_across_packets_is_answered_once_complete() {
    let harness = start().await;
    harness.link("go", "https://example.com").await;
    let mut stream = TcpStream::connect(harness.address).await.unwrap();

    for part in ["GET /g", "o HTTP/1.1\r\nconn", "ection: close\r\n", "\r\n"] {
        stream.write_all(part.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();

    assert_eq!(status(&response), "HTTP/1.1 308 Permanent Redirect");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_stays_open_between_requests() {
    let harness = start().await;
    harness.link("go", "https://example.com").await;
    let mut stream = TcpStream::connect(harness.address).await.unwrap();
    let mut buffer = [0u8; 1024];

    for _ in 0..3 {
        stream.write_all(b"GET /go HTTP/1.1\r\n\r\n").await.unwrap();
        let read = stream.read(&mut buffer).await.unwrap();
        let response = std::str::from_utf8(&buffer[..read]).unwrap();
        assert_eq!(status(response), "HTTP/1.1 308 Permanent Redirect");
        assert_eq!(header(response, "connection"), None);
    }
    drop(stream);
    assert_eq!(harness.clicks_after_shutdown("go").await, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_the_server_does_not_serve_are_refused() {
    let harness = start().await;
    harness.link("go", "https://example.com").await;
    let oversized = format!("GET /go HTTP/1.1\r\nx: {}", "a".repeat(20_000));
    let many_headers = format!("GET /go HTTP/1.1\r\n{}\r\n", "x: 1\r\n".repeat(100));
    let cases = [
        // A body would desynchronise the connection, so it is closed.
        (
            "POST /go HTTP/1.1\r\ncontent-length: 5\r\n\r\nhello",
            "HTTP/1.1 400 Bad Request",
        ),
        (
            "GET /go HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
        ),
        (
            "POST /go HTTP/1.1\r\nconnection: close\r\n\r\n",
            "HTTP/1.1 405 Method Not Allowed",
        ),
        (
            "GET http://example.com/go HTTP/1.1\r\nconnection: close\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
        ),
        (
            "GET /%ff HTTP/1.1\r\nconnection: close\r\n\r\n",
            "HTTP/1.1 400 Bad Request",
        ),
        ("not http at all\r\n\r\n", "HTTP/1.1 400 Bad Request"),
        (
            oversized.as_str(),
            "HTTP/1.1 431 Request Header Fields Too Large",
        ),
        (
            many_headers.as_str(),
            "HTTP/1.1 431 Request Header Fields Too Large",
        ),
    ];

    for (request, expected) in cases {
        let response = harness.exchange(request).await;
        assert_eq!(status(&response), expected, "for {:?}", &request[..20]);
    }
    assert_eq!(harness.clicks_after_shutdown("go").await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn http_1_0_is_answered_then_closed() {
    let harness = start().await;
    harness.link("go", "https://example.com").await;

    let response = harness.exchange("GET /go HTTP/1.0\r\n\r\n").await;

    assert_eq!(status(&response), "HTTP/1.1 308 Permanent Redirect");
    assert_eq!(header(&response, "connection"), Some("close"));
}

#[tokio::test(flavor = "multi_thread")]
async fn every_configured_status_is_sent() {
    let storage = storage().await;
    storage
        .create_with_code("go", "https://example.com", None)
        .await
        .unwrap();
    let cases = [
        (
            StatusCode::MOVED_PERMANENTLY,
            "HTTP/1.1 301 Moved Permanently",
        ),
        (StatusCode::FOUND, "HTTP/1.1 302 Found"),
        (StatusCode::SEE_OTHER, "HTTP/1.1 303 See Other"),
        (
            StatusCode::TEMPORARY_REDIRECT,
            "HTTP/1.1 307 Temporary Redirect",
        ),
        (
            StatusCode::PERMANENT_REDIRECT,
            "HTTP/1.1 308 Permanent Redirect",
        ),
    ];

    for (code, line) in cases {
        let harness = start_with(
            Arc::clone(&storage),
            RedirectOptions {
                status: code,
                ..options()
            },
        )
        .await;
        let response = harness.get("/go").await;
        assert_eq!(status(&response), line);
        assert_eq!(header(&response, "location"), Some("https://example.com"));
        harness.server.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_clicks_are_all_counted() {
    let harness = start().await;
    harness.link("hot", "https://example.com/hot").await;
    let address = harness.address;

    let clients: Vec<_> = (0..50)
        .map(|_| {
            tokio::spawn(async move {
                let mut stream = TcpStream::connect(address).await.unwrap();
                let request = "GET /hot HTTP/1.1\r\n\r\n".repeat(19)
                    + "GET /hot HTTP/1.1\r\nconnection: close\r\n\r\n";
                stream.write_all(request.as_bytes()).await.unwrap();
                let mut response = String::new();
                stream.read_to_string(&mut response).await.unwrap();
                response.matches("HTTP/1.1 308").count()
            })
        })
        .collect();
    let mut redirects = 0;
    for client in clients {
        redirects += client.await.unwrap();
    }

    assert_eq!(redirects, 1_000);
    assert_eq!(harness.clicks_after_shutdown("hot").await, 1_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn deactivating_under_load_ends_with_the_link_gone() {
    let harness = start().await;
    harness.link("race", "https://example.com").await;
    let address = harness.address;

    let clients: Vec<_> = (0..20)
        .map(|_| {
            tokio::spawn(async move {
                let mut stream = TcpStream::connect(address).await.unwrap();
                let mut buffer = [0u8; 1024];
                for _ in 0..50 {
                    stream
                        .write_all(b"GET /race HTTP/1.1\r\n\r\n")
                        .await
                        .unwrap();
                    let read = stream.read(&mut buffer).await.unwrap();
                    let line = status(std::str::from_utf8(&buffer[..read]).unwrap());
                    assert!(line.contains("308") || line.contains("410"), "{line}");
                }
            })
        })
        .collect();
    harness.storage.deactivate("race").await.unwrap();
    for client in clients {
        client.await.unwrap();
    }

    assert_eq!(status(&harness.get("/race").await), "HTTP/1.1 410 Gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn analytics_records_one_event_per_redirect() {
    let aggregator = Arc::new(AnalyticsAggregator::new());
    let config = AnalyticsConfig {
        enabled: true,
        ..AnalyticsConfig::default()
    };
    let harness = start_with(
        storage().await,
        RedirectOptions {
            analytics: Some((config, Arc::clone(&aggregator))),
            ..options()
        },
    )
    .await;
    harness.link("seen", "https://example.com/seen").await;
    harness.link("off", "https://example.com/off").await;
    harness.storage.deactivate("off").await.unwrap();

    for path in ["/seen", "/seen", "/off", "/missing"] {
        harness.get(path).await;
    }
    harness.server.shutdown().await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    let events = aggregator.drain_events();
    assert_eq!(events.len(), 2);
    for event in events {
        assert_eq!(event.short_code.as_ref(), "seen");
        assert_eq!(event.client_ip, Ipv4Addr::LOCALHOST);
        assert!(event.timestamp > 1_700_000_000);
    }
}
