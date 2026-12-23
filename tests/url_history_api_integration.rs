//! API integration tests for version-controlled URL updates.
//!
//! These exercise the HTTP surface for the destination-history feature:
//! `PATCH /api/urls/{code}` and `GET /api/urls/{code}/history`. The dashboard
//! restores a previous destination by sending it back with `PATCH`.
//!
//! Tests run with `AUTH_MODE=none`, so the caller is always treated as an
//! admin. Fine-grained owner/admin authorization is covered by unit tests in
//! `src/api/handlers.rs`.

use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    Router,
};
use lynx::storage::{PostgresStorage, Storage};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use support::{api, config, encoded};
use tower::ServiceExt;

mod support;

async fn build_app(pool: PgPool) -> Router {
    let storage: Arc<dyn Storage> = Arc::new(PostgresStorage::from(pool));
    api(&storage, config(), None).await
}

/// Send a JSON request and return the status plus the parsed JSON body.
async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let request = match body {
        Some(json) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string()))
            .unwrap(),
        None => {
            // PATCH/POST handlers expect a JSON body; default to an empty object.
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
async fn test_update_records_history_and_changes_destination(pool: PgPool) {
    let app = build_app(pool).await;
    create_url(&app, "hist", "https://v1.example.com").await;

    let encoded = encoded("hist");

    // No history before any change.
    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);

    // Update the destination.
    let (status, body) = send(
        &app,
        "PATCH",
        &format!("/api/urls/{encoded}"),
        Some(json!({ "url": "https://v2.example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    // The read path now serves the new destination.
    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["original_url"], "https://v2.example.com");

    // History captured the previous destination.
    let (status, body) = send(&app, "GET", &format!("/api/urls/{encoded}/history"), None).await;
    assert_eq!(status, StatusCode::OK);
    let entries = body.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["historic_url"], "https://v1.example.com");
}

#[sqlx::test]
async fn test_history_is_ordered_newest_first(pool: PgPool) {
    let app = build_app(pool).await;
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
async fn test_update_missing_code_returns_404(pool: PgPool) {
    let app = build_app(pool).await;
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
async fn test_update_empty_url_returns_400(pool: PgPool) {
    let app = build_app(pool).await;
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

/// A raw non-ASCII character, which an HTTP header cannot carry.
const UNSERVABLE: &str = "https://example.com/caf\u{e9}";
const ENCODED: &str = "https://example.com/caf%C3%A9";

#[sqlx::test]
async fn test_create_refuses_a_destination_http_cannot_carry(pool: PgPool) {
    let app = build_app(pool).await;
    let bodies = [
        json!({ "url": UNSERVABLE, "custom_code": "raw" }),
        json!({ "url": UNSERVABLE }),
        json!({ "url": "https://example.com/\u{7f}", "custom_code": "ctl" }),
    ];
    for body in bodies {
        let (status, error) = send(&app, "POST", "/api/urls", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error["error"].as_str().unwrap().contains("percent-encode"));
    }
    let (status, _) = send(&app, "GET", &format!("/api/urls/{}", encoded("raw")), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    create_url(&app, "encoded", ENCODED).await;
}

#[sqlx::test]
async fn test_update_refuses_a_destination_http_cannot_carry(pool: PgPool) {
    let app = build_app(pool).await;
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
