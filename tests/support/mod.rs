//! The management API as the tests start it: no sign-in, every caller an admin.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use lynx::analytics::AnalyticsAggregator;
use lynx::auth::AuthService;
use lynx::config::{
    AnalyticsConfig, AuthConfig, AuthMode, CacheConfig, Config, DatabaseConfig, FrontendConfig,
    PaginationConfig, RedirectMode,
};
use lynx::storage::Storage;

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
    storage: &Arc<dyn Storage>,
    config: Config,
    aggregator: Option<Arc<AnalyticsAggregator>>,
) -> Router {
    let auth = AuthService::new(config.auth.clone()).await.unwrap();
    let (storage, auth, config) = (Arc::clone(storage), Arc::new(auth), Arc::new(config));
    lynx::api::create_api_router(storage, auth, config, aggregator)
}

/// A short code as API paths carry it.
pub fn encoded(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(code)
}
