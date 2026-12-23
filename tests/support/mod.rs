//! The management API as the tests start it: no sign-in, every caller an admin.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use lynx::analytics::{AnalyticsAggregator, AnalyticsKey, AnalyticsValue};
use lynx::auth::AuthService;
use lynx::cache::LinkCache;
use lynx::config::{
    AnalyticsConfig, AuthConfig, AuthMode, CacheConfig, Config, DatabaseConfig, FrontendConfig,
    PaginationConfig, RedirectMode,
};
use lynx::db;
use sqlx::PgPool;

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
        frontend: FrontendConfig { static_dir: None },
        cache: CacheConfig {
            max_entries: 10_000,
            flush_interval_secs: 5,
            actor_buffer_size: 100_000,
            actor_flush_interval_ms: 100,
        },
        pagination: PaginationConfig {
            cursor_hmac_secret: None,
        },
        short_code_max_length: 50,
        analytics: AnalyticsConfig::default(),
        redirect_status: RedirectMode::default(),
    }
}

pub async fn api(
    db: &PgPool,
    config: Config,
    aggregator: Option<Arc<AnalyticsAggregator>>,
) -> Router {
    let auth = AuthService::new(config.auth.clone()).await.unwrap();
    let links = LinkCache::new(db.clone(), &config.cache);
    lynx::api::create_api_router(
        db.clone(),
        Arc::new(links),
        Arc::new(auth),
        Arc::new(config),
        aggregator,
    )
}

pub async fn link(db: &PgPool, code: &str) {
    let created = db::links::create(db, code, "https://example.com", Some("owner")).await;
    assert!(created.unwrap().is_some(), "{code} is taken");
}

pub fn visit(
    short_code: &str,
    time_bucket: i64,
    country_code: Option<&str>,
    region: Option<&str>,
    city: Option<&str>,
    asn: Option<u32>,
    count: i64,
) -> (AnalyticsKey, AnalyticsValue) {
    let key = AnalyticsKey {
        short_code: short_code.into(),
        time_bucket,
        country_code: country_code.map(str::to_owned),
        region: region.map(str::to_owned),
        city: city.map(str::to_owned),
        asn,
        ip_version: 4,
    };
    (key, AnalyticsValue { count })
}

/// A short code as API paths carry it.
pub fn encoded(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(code)
}
