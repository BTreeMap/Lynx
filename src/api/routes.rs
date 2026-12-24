use axum::{
    middleware,
    routing::{get, patch, post, put},
    Router,
};
use sqlx::PgPool;
use std::sync::Arc;

use crate::auth::{auth_middleware, AuthService};
use crate::cache::LinkCache;
use crate::config::Config;

use super::analytics::{get_analytics, get_analytics_aggregate, AnalyticsState};
use super::handlers::{
    create_url, deactivate_url, get_auth_mode, get_url, get_url_history, get_user_info,
    health_check, list_urls, reactivate_url, search_urls, update_url, AppState,
};
use super::static_files::serve_static;

pub fn create_api_router(
    db: PgPool,
    links: Arc<LinkCache>,
    auth_service: Arc<AuthService>,
    config: Arc<Config>,
    analytics_aggregator: Option<Arc<crate::analytics::AnalyticsAggregator>>,
) -> Router {
    let state = Arc::new(AppState {
        db: db.clone(),
        links: Arc::clone(&links),
        config,
        crowded: false.into(),
    });

    let analytics = Arc::new(AnalyticsState {
        db,
        links,
        aggregator: analytics_aggregator,
    });
    let signed_in = signed_in(Arc::clone(&state), analytics).route_layer(middleware::from_fn(
        move |headers, req, next| auth_middleware(Arc::clone(&auth_service), headers, req, next),
    ));

    let api_routes = Router::new()
        .route("/health", get(health_check))
        .route("/auth/mode", get(get_auth_mode))
        .with_state(state)
        .merge(signed_in);

    Router::new()
        .nest("/api", api_routes)
        .fallback(serve_static)
}

/// Routes that take `AuthClaims`. Caller adds sign-in.
pub fn signed_in(state: Arc<AppState>, analytics: Arc<AnalyticsState>) -> Router {
    let analytics = Router::new()
        .route("/analytics/{code}", get(get_analytics))
        .route("/analytics/{code}/aggregate", get(get_analytics_aggregate))
        .with_state(analytics);
    Router::new()
        .route("/urls", post(create_url))
        .route("/urls", get(list_urls))
        .route("/urls/search", get(search_urls))
        .route("/urls/{code}", get(get_url))
        .route("/urls/{code}", patch(update_url))
        .route("/urls/{code}/deactivate", put(deactivate_url))
        .route("/urls/{code}/reactivate", put(reactivate_url))
        .route("/urls/{code}/history", get(get_url_history))
        .route("/user/info", get(get_user_info))
        .with_state(state)
        .merge(analytics)
}
