//! No sign-in: every caller is admin.
#![allow(dead_code)]

use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{header::CONTENT_TYPE, Request, StatusCode},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use lynx::analytics::Visits;
use lynx::auth::AuthService;
use lynx::cache::LinkCache;
use lynx::config::{
    AnalyticsConfig, AuthConfig, AuthMode, CacheConfig, Config, DatabaseConfig, PaginationConfig,
    RedirectMode,
};
use lynx::db;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

pub fn config() -> Config {
    Config {
        database: DatabaseConfig {
            url: String::new(),
            max_connections: 5,
        },
        api_addr: ([127, 0, 0, 1], 0).into(),
        redirect_addr: ([127, 0, 0, 1], 0).into(),
        redirect_base_url: "http://localhost:3000".into(),
        auth: AuthConfig {
            mode: AuthMode::None,
            oauth: None,
            cloudflare: None,
        },
        cache: CacheConfig {
            max_entries: 10_000,
            flush_interval_secs: 5,
            actor_flush_interval_ms: 100,
        },
        pagination: PaginationConfig {
            cursor_hmac_secret: None,
        },
        analytics: AnalyticsConfig::default(),
        redirect_status: RedirectMode::default(),
    }
}

pub async fn api(db: &PgPool, config: Config, visits: Option<Arc<Visits>>) -> Router {
    let auth = AuthService::new(config.auth.clone()).await.unwrap();
    let links = LinkCache::new(db.clone(), &config.cache);
    lynx::api::create_api_router(
        db.clone(),
        Arc::new(links),
        Arc::new(auth),
        Arc::new(config),
        visits,
    )
}

/// `Value::Null`: request without body.
pub async fn send(app: &Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(CONTENT_TYPE, "application/json");
    let request = match body {
        Value::Null => request.body(Body::empty()),
        body => request.body(Body::from(body.to_string())),
    };
    let response = app.clone().oneshot(request.unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

pub async fn link(db: &PgPool, code: &str) {
    let created = db::links::create(db, code, "https://example.com", Some("owner")).await;
    assert!(created.unwrap().is_some(), "{code} is taken");
}

pub fn encoded(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(code)
}
