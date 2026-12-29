use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use lynx::analytics::{AnalyticsEvent, AnalyticsKey, Place, Visits};
use lynx::cache::LinkCache;
use lynx::config::{AnalyticsConfig, CacheConfig};
use lynx::redirect::{RedirectOptions, RedirectServer};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Harness {
    links: Arc<LinkCache>,
    address: SocketAddr,
    server: RedirectServer,
}

fn cache(db: PgPool) -> Arc<LinkCache> {
    let config = CacheConfig {
        actor_flush_interval_ms: 10,
        ..CacheConfig::default()
    };
    Arc::new(LinkCache::new(db, &config))
}

fn options() -> RedirectOptions {
    RedirectOptions {
        status: StatusCode::PERMANENT_REDIRECT,
        analytics: None,
        flush_interval: Duration::from_millis(10),
        cores: 2,
    }
}

async fn start_with(links: Arc<LinkCache>, options: RedirectOptions) -> Harness {
    // As deployed: IPv6 socket that takes IPv4 too, where there is IPv6.
    let any: [SocketAddr; 2] = [([0; 16], 0).into(), ([0; 4], 0).into()];
    let listener = TcpListener::bind(&any[..]).await.unwrap();
    let address = ([127, 0, 0, 1], listener.local_addr().unwrap().port()).into();
    let server = RedirectServer::start(listener, Arc::clone(&links), options).unwrap();
    Harness {
        links,
        address,
        server,
    }
}

async fn start(db: PgPool) -> Harness {
    start_with(cache(db), options()).await
}

impl Harness {
    async fn link(&self, code: &str, url: &str) {
        self.links.create(code, url, "owner").await.unwrap();
    }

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

    /// Server hands over its clicks when it stops.
    async fn clicks_after_shutdown(self, code: &str) -> i64 {
        self.server.shutdown().await;
        self.links.shutdown().await;
        let link = self.links.get(code).await.unwrap();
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

#[sqlx::test]
async fn an_active_link_redirects_and_counts_one_click(db: PgPool) {
    let harness = start(db).await;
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

#[sqlx::test]
async fn the_code_is_percent_decoded_and_the_query_ignored(db: PgPool) {
    let harness = start(db).await;
    harness.link("a b", "https://example.com/space").await;

    let response = harness.get("/a%20b?utm=1").await;

    assert_eq!(
        header(&response, "location"),
        Some("https://example.com/space")
    );
}

#[sqlx::test]
async fn the_longest_code_redirects_and_a_longer_one_is_unknown(db: PgPool) {
    let harness = start(db).await;
    let longest = "a".repeat(256);
    harness.link(&longest, "https://example.com").await;

    let response = harness.get(&format!("/{longest}")).await;
    assert_eq!(header(&response, "location"), Some("https://example.com"));
    let response = harness.get(&format!("/{longest}a")).await;
    assert_eq!(status(&response), "HTTP/1.1 404 Not Found");
}

#[sqlx::test]
async fn head_gets_the_headers_without_a_body(db: PgPool) {
    let harness = start(db).await;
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

#[sqlx::test]
async fn the_root_path_reports_health(db: PgPool) {
    let harness = start(db).await;

    let response = harness.get("/").await;

    assert_eq!(status(&response), "HTTP/1.1 200 OK");
    assert_eq!(body(&response), r#"{"status":"OK"}"#);
}

#[sqlx::test]
async fn an_unknown_code_is_not_found_and_stays_uncounted(db: PgPool) {
    let harness = start(db).await;

    let response = harness.get("/nope").await;

    assert_eq!(status(&response), "HTTP/1.1 404 Not Found");
    assert_eq!(body(&response), "There is no link at this address.");
    let nul = harness.get("/a%00b").await;
    assert_eq!(status(&nul), "HTTP/1.1 404 Not Found");
}

#[sqlx::test]
async fn a_deactivated_link_is_gone_and_stays_uncounted(db: PgPool) {
    let harness = start(db).await;
    harness.link("off", "https://example.com").await;
    harness.links.set_active("off", false).await.unwrap();

    let response = harness.get("/off").await;

    assert_eq!(status(&response), "HTTP/1.1 410 Gone");
    assert_eq!(body(&response), "This link is no longer active.");
    assert_eq!(harness.clicks_after_shutdown("off").await, 0);
}

#[sqlx::test]
async fn a_change_reaches_links_every_core_already_holds(db: PgPool) {
    let harness = start(db).await;
    harness.link("one", "https://example.com/1").await;
    harness.link("many", "https://example.com/2").await;
    // Connections go to cores in turn: four warm two cores twice.
    for _ in 0..4 {
        assert!(status(&harness.get("/one").await).contains("308"));
        assert!(status(&harness.get("/many").await).contains("308"));
    }

    harness.links.set_active("one", false).await.unwrap();
    for _ in 0..4 {
        assert_eq!(status(&harness.get("/one").await), "HTTP/1.1 410 Gone");
    }

    let updated = harness
        .links
        .update("many", "https://example.com/3", "owner");
    assert!(updated.await.unwrap().is_some());
    for _ in 0..4 {
        let response = harness.get("/many").await;
        assert_eq!(header(&response, "location"), Some("https://example.com/3"));
    }
}

#[sqlx::test]
async fn pipelined_requests_are_answered_in_order(db: PgPool) {
    let harness = start(db).await;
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
    let links = Arc::clone(&harness.links);
    assert_eq!(harness.clicks_after_shutdown("a").await, 2);
    let b = links.get("b").await.unwrap().unwrap();
    assert_eq!(b.clicks, 1);
}

/// Far more than one head may take, and each read ends anywhere. Long head first: reads get larger with it.
#[sqlx::test]
async fn many_requests_cut_anywhere_are_all_answered(db: PgPool) {
    const MANY: usize = 3000;
    let harness = start(db).await;
    harness.link("go", "https://example.com").await;
    let stream = TcpStream::connect(harness.address).await.unwrap();
    let (mut reading, mut writing) = stream.into_split();
    let request = |x: usize| format!("GET /go HTTP/1.1\r\nx: {}\r\n\r\n", "x".repeat(x));
    let last = "GET /go HTTP/1.1\r\nconnection: close\r\n\r\n";
    let all = request(15_000) + &request(61).repeat(MANY) + last;
    let sent = tokio::spawn(async move {
        for part in all.as_bytes().chunks(4999) {
            writing.write_all(part).await.unwrap();
        }
        writing
    });
    let mut answers = String::new();
    reading.read_to_string(&mut answers).await.unwrap();
    sent.await.unwrap();
    assert_eq!(answers.matches("HTTP/1.1 308 ").count(), MANY + 2);
    assert_eq!(harness.clicks_after_shutdown("go").await, MANY as i64 + 2);
}

#[sqlx::test]
async fn a_request_split_across_packets_is_answered_once_complete(db: PgPool) {
    let harness = start(db).await;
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

#[sqlx::test]
async fn a_connection_stays_open_between_requests(db: PgPool) {
    let harness = start(db).await;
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

/// Cookies of a whole domain come with every request.
#[sqlx::test]
async fn long_headers_are_fine_up_to_the_limit(db: PgPool) {
    let harness = start(db).await;
    harness.link("go", "https://example.com").await;
    let request = |cookie: usize| {
        let cookie = "a".repeat(cookie);
        format!("GET /go HTTP/1.1\r\nconnection: close\r\ncookie: {cookie}\r\n\r\n")
    };
    let least = request(0).len();

    let response = harness.exchange(&request((16 << 10) - least)).await;

    assert_eq!(status(&response), "HTTP/1.1 308 Permanent Redirect");
}

#[sqlx::test]
async fn requests_the_server_does_not_serve_are_refused(db: PgPool) {
    let harness = start(db).await;
    harness.link("go", "https://example.com").await;
    let oversized = format!("GET /go HTTP/1.1\r\nx: {}", "a".repeat(20_000));
    let many_headers = format!("GET /go HTTP/1.1\r\n{}\r\n", "x: 1\r\n".repeat(100));
    let cases = [
        // Unread body would hide where next request starts.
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

#[sqlx::test]
async fn http_1_0_is_answered_then_closed(db: PgPool) {
    let harness = start(db).await;
    harness.link("go", "https://example.com").await;

    let response = harness.exchange("GET /go HTTP/1.0\r\n\r\n").await;

    assert_eq!(status(&response), "HTTP/1.1 308 Permanent Redirect");
    assert_eq!(header(&response, "connection"), Some("close"));
}

#[sqlx::test]
async fn every_configured_status_is_sent(db: PgPool) {
    let links = cache(db);
    links
        .create("go", "https://example.com", "owner")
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
            Arc::clone(&links),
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

#[sqlx::test]
async fn concurrent_clicks_are_all_counted(db: PgPool) {
    let harness = start(db).await;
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

#[sqlx::test]
async fn deactivating_under_load_ends_with_the_link_gone(db: PgPool) {
    let harness = start(db).await;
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
    harness.links.set_active("race", false).await.unwrap();
    for client in clients {
        client.await.unwrap();
    }

    assert_eq!(status(&harness.get("/race").await), "HTTP/1.1 410 Gone");
}

#[sqlx::test]
async fn analytics_records_one_event_per_redirect(db: PgPool) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let key = move |event: AnalyticsEvent| {
        sink.lock().unwrap().push(event.clone());
        let place = Place::default();
        (
            AnalyticsKey::new(event.short_code, event.timestamp, place),
            1,
        )
    };
    let visits = Arc::new(Visits::start(Duration::from_secs(3600), key, |_| async {
        Ok(())
    }));
    let harness = start_with(
        cache(db),
        RedirectOptions {
            analytics: Some((AnalyticsConfig::default(), Arc::clone(&visits))),
            ..options()
        },
    )
    .await;
    harness.link("seen", "https://example.com/seen").await;
    harness.link("off", "https://example.com/off").await;
    harness.links.set_active("off", false).await.unwrap();

    for path in ["/seen", "/seen", "/off", "/missing"] {
        harness.get(path).await;
    }
    harness.server.shutdown().await;
    visits.stop().await;

    let events = seen.lock().unwrap();
    assert_eq!(events.len(), 2);
    for event in events.iter() {
        assert_eq!(event.short_code.as_ref(), "seen");
        assert_eq!(event.client_ip, Ipv4Addr::LOCALHOST);
        assert!(event.timestamp > 1_700_000_000);
    }
}

/// Browser keeps 410 for good, and Cloudflare keeps 302, 404 and 410 of codes that look like files.
#[sqlx::test]
async fn only_a_permanent_redirect_may_be_kept(db: PgPool) {
    let links = cache(db);
    for code in ["on.pdf", "off.pdf"] {
        links
            .create(code, "https://example.com", "owner")
            .await
            .unwrap();
    }
    links.set_active("off.pdf", false).await.unwrap();
    for (status, kept) in [
        (StatusCode::MOVED_PERMANENTLY, true),
        (StatusCode::FOUND, false),
        (StatusCode::SEE_OTHER, false),
        (StatusCode::TEMPORARY_REDIRECT, false),
        (StatusCode::PERMANENT_REDIRECT, true),
    ] {
        let options = RedirectOptions {
            status,
            ..options()
        };
        let harness = start_with(Arc::clone(&links), options).await;
        for (path, kept) in [("/on.pdf", kept), ("/off.pdf", false), ("/none.pdf", false)] {
            let response = harness.get(path).await;
            let expected = (!kept).then_some("no-store");
            assert_eq!(
                header(&response, "cache-control"),
                expected,
                "{status} {path}"
            );
        }
        harness.server.shutdown().await;
    }
}

/// Requests of 25 bytes for answers of 64 KiB: they must not gather in memory.
#[sqlx::test]
async fn long_answers_to_many_requests_come_whole(db: PgPool) {
    let harness = start(db).await;
    let destination = format!("https://example.com/{}", "x".repeat(65_000));
    harness.link("long", &destination).await;
    let many = 500;

    let requests = "GET /long HTTP/1.1\r\n\r\n".repeat(many - 1)
        + "GET /long HTTP/1.1\r\nconnection: close\r\n\r\n";
    let response = harness.exchange(&requests).await;

    assert_eq!(response.matches(&destination).count(), many);
    assert_eq!(harness.clicks_after_shutdown("long").await, many as i64);
}
