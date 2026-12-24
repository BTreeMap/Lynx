//! Caller is admin. Who may do what: `src/api/handlers.rs`.

use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use support::{api, config, encoded};
use tower::ServiceExt;

mod support;

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(json) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string()))
            .unwrap(),
        None => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            builder.body(Body::from("{}")).unwrap()
        }
    };

    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, value)
}

async fn create_url(app: &Router, code: &str, url: &str) {
    let (status, _) = send(
        app,
        "POST",
        "/api/urls",
        Some(json!({ "url": url, "custom_code": code })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "URL creation should succeed");
}

#[sqlx::test]
async fn test_update_records_history_and_changes_destination(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "hist", "https://v1.example.com").await;

    let encoded = encoded("hist");

    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);

    let (status, body) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        Some(json!({ "url": "https://v2.example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["historic_url"], "https://v1.example.com");
}

#[sqlx::test]
async fn test_history_is_ordered_newest_first(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "multi", "https://v1.example.com").await;
    let encoded = encoded("multi");

    for next in ["https://v2.example.com", "https://v3.example.com"] {
        let (status, _) = send(
            &app,
            "PATCH",
            &format!("/api/urls/{encoded}"),
            Some(json!({ "url": next })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["historic_url"], "https://v2.example.com");
    assert_eq!(entries[1]["historic_url"], "https://v1.example.com");
}

#[sqlx::test]
async fn test_update_missing_code_returns_404(db: PgPool) {
    let app = api(&db, config(), None).await;
    let encoded = encoded("nope");
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        Some(json!({ "url": "https://example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn test_update_empty_url_returns_400(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "empty", "https://v1.example.com").await;
    let encoded = encoded("empty");
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        Some(json!({ "url": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// Header cannot carry it raw.
const UNSERVABLE: &str = "https://example.com/caf\u{e9}";
const ENCODED: &str = "https://example.com/caf%C3%A9";

#[sqlx::test]
async fn test_create_refuses_a_destination_http_cannot_carry(db: PgPool) {
    let app = api(&db, config(), None).await;
    let bodies = [
        json!({ "url": UNSERVABLE, "custom_code": "raw" }),
        json!({ "url": UNSERVABLE }),
        json!({ "url": "https://example.com/\u{7f}", "custom_code": "ctl" }),
    ];
    for body in bodies {
        let (status, error) = send(&app, "POST", "/api/urls", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error["error"].as_str().unwrap().contains("Percent-encode"));
    }
    let (status, _) = send(&app, "GET", &format!("/api/urls/{}", encoded("raw")), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    create_url(&app, "encoded", ENCODED).await;
}

#[sqlx::test]
async fn test_lengths_are_limited_in_bytes(db: PgPool) {
    let app = api(&db, config(), None).await;
    let url = |bytes: usize| format!("https://example.com/{}", "a".repeat(bytes - 20));
    // longest code that page allows, in script that takes most bytes
    create_url(&app, &"\u{5b57}".repeat(64), &url(16_384)).await;
    create_url(&app, &"a".repeat(256), &url(65_536)).await;
    for body in [
        json!({ "url": url(20), "custom_code": "a".repeat(257) }),
        json!({ "url": url(65_537) }),
    ] {
        let (status, error) = send(&app, "POST", "/api/urls", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error["error"].as_str().unwrap().contains("is longer than"));
    }
    for (bytes, expected) in [(1024, StatusCode::OK), (1025, StatusCode::BAD_REQUEST)] {
        let uri = format!("/api/urls/search?q={}", "a".repeat(bytes));
        assert_eq!(send(&app, "GET", &uri, None).await.0, expected);
    }
    let (status, error) = send(
        &app,
        "POST",
        "/api/urls",
        Some(json!({ "url": url(2 << 20) })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(error["error"].is_string());
}

#[sqlx::test]
async fn test_space_around_a_code_does_not_count(db: PgPool) {
    let app = api(&db, config(), None).await;
    let create = |code: &str| {
        let body = json!({ "url": "https://example.com", "custom_code": code });
        let app = app.clone();
        async move { send(&app, "POST", "/api/urls", Some(body)).await.1 }
    };
    assert_eq!(create(" talk ").await["short_code"], "talk");
    let drawn = create("  ").await;
    assert_eq!(drawn["short_code"].as_str().unwrap().len(), 3);
}

/// Browser would look for it below short link's own host.
#[sqlx::test]
async fn test_a_destination_names_its_scheme(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "link", "https://example.com").await;
    let link = format!("/api/urls/{}", encoded("link"));
    let ask = |method: &'static str, uri: &str, url: &str| {
        let (app, uri, body) = (app.clone(), uri.to_owned(), json!({ "url": url }));
        async move { send(&app, method, &uri, Some(body)).await }
    };

    for url in [
        " ",
        "example.com",
        "/path",
        "//example.com",
        "example.com:80/x",
        "https://",
    ] {
        for (method, uri) in [("POST", "/api/urls"), ("PATCH", &link)] {
            let (status, _) = ask(method, uri, url).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {url:?}");
        }
    }
    for url in [
        "HTTP://localhost:3000/a?b#c",
        "mailto:ann@example.com",
        "tel:123",
        "magnet:?xt=urn:x",
        "com.example.app:/open",
        " https://example.com ",
    ] {
        for (method, uri) in [("POST", "/api/urls"), ("PATCH", &link)] {
            let (_, saved) = ask(method, uri, url).await;
            assert_eq!(saved["original_url"], url.trim(), "{method}");
        }
    }
}

#[sqlx::test]
async fn test_update_refuses_a_destination_http_cannot_carry(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "keep", ENCODED).await;
    let encoded = encoded("keep");

    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        Some(json!({ "url": UNSERVABLE })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, body) = send(&app, "GET", &format!("/api/urls/{encoded}"), None).await;
    assert_eq!(body["original_url"], ENCODED);
    let (_, history) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(history.as_array().unwrap().len(), 0);
}

#[sqlx::test]
async fn test_search_takes_a_filter_without_text(db: PgPool) {
    let app = api(&db, config(), None).await;
    for code in ["on", "off"] {
        create_url(&app, code, "https://example.com").await;
    }
    let deactivate = format!("/api/urls/{}/deactivate", encoded("off"));
    assert_eq!(send(&app, "PUT", &deactivate, None).await.0, StatusCode::OK);

    let search = |query: &'static str| {
        let app = app.clone();
        async move { send(&app, "GET", &format!("/api/urls/search?{query}"), None).await }
    };
    let (_, inactive) = search("is_active=false").await;
    assert_eq!(inactive["items"][0]["short_code"], "off");
    assert_eq!(inactive["items"].as_array().unwrap().len(), 1);
    let (_, both) = search("q=example&is_active=true").await;
    assert_eq!(both["items"][0]["short_code"], "on");
    assert_eq!(search("q=").await.0, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
async fn test_no_link_has_a_nul(db: PgPool) {
    let app = api(&db, config(), None).await;
    create_url(&app, "link", "https://example.com").await;

    let (status, _) = send(
        &app,
        "POST",
        "/api/urls",
        Some(json!({ "url": "https://example.com", "custom_code": "a\0b" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let link = format!("/api/urls/{}", encoded("a\0b"));
    let change = Some(json!({ "url": "https://example.com" }));
    for (method, uri, body) in [
        ("GET", link.clone(), None),
        ("PATCH", link.clone(), change),
        ("PUT", format!("{link}/deactivate"), None),
        ("PUT", format!("{link}/reactivate"), None),
        ("GET", format!("{link}/history"), None),
        ("GET", format!("/api/analytics/{}", encoded("a\0b")), None),
    ] {
        let (status, _) = send(&app, method, &uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
    }
    for query in ["q=a%00b", "created_by=a%00b"] {
        let (status, body) = send(&app, "GET", &format!("/api/urls/search?{query}"), None).await;
        assert_eq!(
            (status, &body["items"]),
            (StatusCode::OK, &json!([])),
            "{query}"
        );
    }
}
