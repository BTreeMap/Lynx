//! Visits, from redirect to what dashboard asks for. MaxMind's test databases: `geoip/README.md`.

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::Router;
use lynx::analytics::{self, AnalyticsEvent, Places, Visits};
use lynx::cache::LinkCache;
use lynx::config::{AnalyticsConfig, CacheConfig, TrustedProxyMode};
use lynx::redirect::{RedirectOptions, RedirectServer};
use serde_json::{json, Value};
use sqlx::PgPool;
use support::{api, config, link, send};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

mod support;

const CITY: &str = "tests/geoip/GeoIP2-City-Test.mmdb";
const ASN: &str = "tests/geoip/GeoLite2-ASN-Test.mmdb";
const LONDON: &str = "81.2.69.142";
const LINKOPING: &str = "89.160.20.112";
const JAPAN: &str = "2001:218::1";
const TELSTRA: &str = "1.128.0.1";

/// Saves only when it stops.
fn visits(db: &PgPool) -> Arc<Visits> {
    let places = Places::open(Some(CITY), Some(ASN)).unwrap();
    let visits = analytics::start(db.clone(), places, Duration::from_secs(3600));
    Arc::new(visits)
}

fn event(ip: &str, timestamp: i64) -> AnalyticsEvent {
    AnalyticsEvent {
        short_code: "link".into(),
        timestamp,
        client_ip: ip.parse().unwrap(),
    }
}

/// `bGluaw`: `link`
async fn ask(app: &Router, query: &str) -> Value {
    let (status, got) = send(
        app,
        "GET",
        &format!("/api/analytics/bGluaw{query}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{query}");
    got
}

/// [[name, visits]] in the order that they come in.
async fn sums(app: &Router, query: &str) -> Value {
    let got = ask(app, &format!("/aggregate?{query}")).await;
    let sums = got["aggregates"].as_array().unwrap().iter();
    sums.map(|sum| json!([sum["dimension"], sum["visit_count"]]))
        .collect()
}

/// Until all `events` are looked up and added.
async fn counted(app: &Router, events: i64) {
    loop {
        let sums = sums(app, "group_by=day").await;
        let sums = sums.as_array().unwrap().iter();
        if sums.map(|sum| sum[1].as_i64().unwrap()).sum::<i64>() == events {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[sqlx::test]
async fn a_visit_shows_before_it_is_saved_and_the_same_after(db: PgPool) {
    link(&db, "link").await;
    let visits = visits(&db);
    let app = api(&db, config(), Some(Arc::clone(&visits))).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let links = Arc::new(LinkCache::new(db.clone(), &CacheConfig::default()));
    let options = RedirectOptions {
        status: StatusCode::TEMPORARY_REDIRECT,
        analytics: Some((
            AnalyticsConfig {
                trusted_proxy_mode: TrustedProxyMode::Cloudflare,
                ..AnalyticsConfig::default()
            },
            Arc::clone(&visits),
        )),
        flush_interval: Duration::from_millis(5),
        cores: 2,
    };
    let server = RedirectServer::start(listener, links, options).unwrap();
    for ip in [
        LONDON,
        "81.2.69.200",
        LINKOPING,
        JAPAN,
        TELSTRA,
        "192.0.2.1",
    ] {
        let mut visitor = TcpStream::connect(address).await.unwrap();
        let request =
            format!("GET /link HTTP/1.1\r\ncf-connecting-ip: {ip}\r\nconnection: close\r\n\r\n");
        visitor.write_all(request.as_bytes()).await.unwrap();
        visitor.read_to_end(&mut Vec::new()).await.unwrap();
    }
    counted(&app, 6).await;

    let look = async || {
        let latest = ask(&app, "").await;
        let latest = latest["entries"].as_array().unwrap().iter();
        let mut latest: Vec<_> = latest
            .map(|e| json!([e["city"], e["asn"], e["ip_version"], e["visit_count"]]))
            .collect();
        latest.sort_by_key(Value::to_string);
        json!({
            "country": sums(&app, "").await,
            "region": sums(&app, "group_by=region").await,
            "city": sums(&app, "group_by=city").await,
            "asn": sums(&app, "group_by=asn").await,
            "latest": latest,
        })
    };
    let expected = json!({
        "country": [["GB", 2], ["Unknown", 2], ["JP", 1], ["SE", 1]],
        "region": [["England, GB", 2], ["Unknown", 2], ["Unknown, JP", 1], ["Östergötland County, SE", 1]],
        "city": [["London, England, GB", 2], ["Unknown", 2], ["Linköping, Östergötland County, SE", 1], ["Unknown, Unknown, JP", 1]],
        "asn": [["Unknown", 4], ["1221", 1], ["29518", 1]],
        "latest": [["Linköping", 29518, 4, 1], ["London", null, 4, 2], [null, 1221, 4, 1], [null, null, 4, 1], [null, null, 6, 1]],
    });
    assert_eq!(look().await, expected);
    server.shutdown().await;
    visits.stop().await;
    assert_eq!(look().await, expected);
    let left = visits.with_waiting(
        async || Ok(0),
        |left, waiting| {
            waiting.each(|_, count| *left += count);
        },
    );
    assert_eq!(left.await.unwrap(), 0);
}

#[sqlx::test]
async fn stored_visits_and_waiting_ones_add_up_within_a_period(db: PgPool) {
    link(&db, "link").await;
    let hour = 3600;
    let stored = visits(&db);
    stored.add(vec![
        event(LONDON, 0),
        event(LONDON, hour),
        event(LINKOPING, 2 * hour),
    ]);
    stored.stop().await;
    let waiting = visits(&db);
    let app = api(&db, config(), Some(Arc::clone(&waiting))).await;
    waiting.add(vec![
        event(LONDON, hour + 5),
        event(LINKOPING, hour),
        event(LONDON, 3 * hour + 7),
    ]);
    counted(&app, 6).await;

    for (query, expected) in [
        ("group_by=country", json!([["GB", 4], ["SE", 2]])),
        (
            "start_time=3600&end_time=7200",
            json!([["GB", 2], ["SE", 2]]),
        ),
        ("start_time=7201", json!([["GB", 1]])),
        ("end_time=3599", json!([["GB", 1]])),
        ("limit=1", json!([["GB", 4]])),
        (
            "group_by=hour",
            json!([["3600", 3], ["0", 1], ["10800", 1], ["7200", 1]]),
        ),
        ("group_by=day", json!([["0", 6]])),
    ] {
        assert_eq!(sums(&app, query).await, expected, "{query}");
    }
    let latest = async |query: &str| -> Vec<(i64, i64)> {
        let got = ask(&app, query).await;
        let entries = got["entries"].as_array().unwrap().iter();
        let number = |value: &Value| value.as_i64().unwrap();
        entries
            .map(|e| (number(&e["time_bucket"]), number(&e["visit_count"])))
            .collect()
    };
    let mut all = latest("").await;
    assert!(all.is_sorted_by_key(|(time, _)| -time));
    all.sort();
    assert_eq!(
        all,
        [(0, 1), (hour, 1), (hour, 2), (2 * hour, 1), (3 * hour, 1)]
    );
    assert_eq!(latest("?limit=1").await, [(3 * hour, 1)]);
    assert_eq!(latest("?start_time=1&end_time=3600").await.len(), 2);
}

#[sqlx::test]
async fn without_databases_visits_count_by_hour_and_ip_version(db: PgPool) {
    link(&db, "link").await;
    let visits = analytics::start(db.clone(), Places::default(), Duration::from_secs(3600));
    visits.add(vec![event(LONDON, 0), event(JAPAN, 0), event(JAPAN, 3599)]);
    visits.stop().await;
    let mut stored = lynx::db::visits::recent(&db, "link", Default::default(), 10)
        .await
        .unwrap();
    stored.sort_by_key(|entry| entry.ip_version);
    let stored: Vec<_> = stored
        .iter()
        .map(|e| (e.ip_version, e.visit_count, &e.country_code))
        .collect();
    assert_eq!(stored, [(4, 1, &None), (6, 2, &None)]);
}

#[test]
fn a_country_database_gives_countries() {
    let mut places = Places::open(Some("tests/geoip/GeoIP2-Country-Test.mmdb"), None).unwrap();
    let london = places.of(LONDON.parse().unwrap());
    assert_eq!(
        (london.country, london.city, london.asn),
        (Some("GB"), None, None)
    );
    assert!(Places::open(Some("tests/geoip/README.md"), None).is_err());
}
