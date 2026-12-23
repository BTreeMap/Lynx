use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;

use rand::distr::{Alphanumeric, Distribution};

use crate::api::code_param::decode_code_path_param;
use crate::api::finish::finish;
use crate::auth::AuthClaims;
use crate::cache::LinkCache;
use crate::config::Config;
use crate::db;
use crate::db::links::{Filter, Owner};
use crate::models::{
    location_header, CreateUrlRequest, ShortenedUrl, UpdateUrlRequest, UrlHistoryEntry,
};

pub struct AppState {
    pub db: PgPool,
    pub links: Arc<LinkCache>,
    pub config: Arc<Config>,
}

use crate::cursor::{create_cursor, verify_cursor, CursorData};

#[derive(Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

/// An API error that renders as a JSON [`ErrorResponse`] with the matching
/// HTTP status code. Handlers return `Result<_, ApiError>` and rely on the
/// [`IntoResponse`] implementation to serialize the failure.
#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    Conflict(String),
    Internal(String),
}

impl ApiError {
    /// The HTTP status code this error maps to.
    pub fn status_code(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            ApiError::Conflict(m) => (StatusCode::CONFLICT, m),
            ApiError::Internal(cause) => {
                tracing::error!("{cause}");
                let told = "Lynx could not finish this. Try again.".to_string();
                (StatusCode::INTERNAL_SERVER_ERROR, told)
            }
        };
        (status, Json(ErrorResponse { error })).into_response()
    }
}

#[derive(Serialize)]
pub struct SuccessResponse {
    pub message: String,
}

#[derive(Serialize)]
pub struct ShortenedUrlResponse {
    #[serde(flatten)]
    pub inner: ShortenedUrl,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirect_base_url: Option<String>,
}

impl ShortenedUrlResponse {
    fn with_base(url: ShortenedUrl, base: Option<&str>) -> Self {
        Self {
            inner: url,
            redirect_base_url: base.map(|value| value.to_owned()),
        }
    }
}

#[derive(Serialize)]
pub struct PaginatedUrlsResponse {
    pub urls: Vec<ShortenedUrlResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default = "default_limit")]
    pub limit: i64,
    /// Cursor for cursor-based pagination
    pub cursor: Option<String>,
}

fn default_limit() -> i64 {
    50
}

/// Helper to check if user is admin (combines JWT claims and manual promotion)
/// JWT claims take precedence - if JWT says admin, they're admin regardless of manual table
/// Manual promotion only applies when JWT doesn't grant admin status
async fn is_user_admin(db: &PgPool, claims: &Option<AuthClaims>) -> bool {
    if let Some(c) = claims {
        // First check JWT claims - these take precedence
        if c.is_admin() {
            return true;
        }

        // Only check manual promotion if JWT doesn't grant admin
        if let (Some(user_id), Some(auth_method)) = (c.user_id(), c.auth_method()) {
            if let Ok(promoted) = db::users::is_admin(db, &user_id, &auth_method).await {
                return promoted;
            }
        }
    }

    false
}

const MIN_SHORT_CODE_LENGTH: usize = 3;
const MIN_PROBES_BEFORE_ESCALATION: usize = 5;
const MAX_PROBES_PER_LENGTH: usize = 64;
/// Precomputed minimum number of successes required after each attempt
/// to keep the expected number of probes below the target threshold.
/// Generated in `build.rs` to avoid runtime statistical calculations.
const REQUIRED_SUCCESSES: [u8; MAX_PROBES_PER_LENGTH] =
    include!(concat!(env!("OUT_DIR"), "/required_successes.in"));

fn random_code(length: usize) -> String {
    let mut rng = rand::rng();
    (0..length)
        .map(|_| Alphanumeric.sample(&mut rng) as char)
        .collect()
}

/// Ensure the configured short code max length never dips below the minimum.
fn validated_short_code_max_length(max_length: usize) -> usize {
    max_length.max(MIN_SHORT_CODE_LENGTH)
}

fn no_such_link() -> ApiError {
    ApiError::NotFound("Lynx has no link with this short code.".to_string())
}

/// Refuses a destination the redirect server could not send as `Location`.
fn require_servable(destination: &str) -> Result<(), ApiError> {
    match location_header(destination) {
        Some(_) => Ok(()),
        None => Err(ApiError::BadRequest(
            "A destination can have only visible ASCII characters. Percent-encode the rest."
                .to_string(),
        )),
    }
}

/// `None` if every code it tried was taken.
async fn create_with_random_code(
    links: &LinkCache,
    original_url: &str,
    created_by: Option<&str>,
    max_length: usize,
) -> sqlx::Result<Option<ShortenedUrl>> {
    for length in MIN_SHORT_CODE_LENGTH..=max_length {
        let mut attempts = 0usize;
        let mut failures = 0usize;

        while attempts < MAX_PROBES_PER_LENGTH {
            let candidate = random_code(length);
            attempts += 1;

            let created = links.create(&candidate, original_url, created_by).await?;
            if created.is_some() {
                return Ok(created);
            }
            failures += 1;
            if attempts >= MIN_PROBES_BEFORE_ESCALATION {
                let successes = attempts - failures;
                let required = REQUIRED_SUCCESSES[attempts - 1];
                if required == u8::MAX || successes < required as usize {
                    break;
                }
            }
        }
    }

    Ok(None)
}

/// Create a new shortened URL
pub async fn create_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Json(payload): Json<CreateUrlRequest>,
) -> Result<(StatusCode, Json<ShortenedUrlResponse>), ApiError> {
    let base = Some(state.config.redirect_base_url.as_str());

    let CreateUrlRequest { url, custom_code } = payload;
    let max_short_code_length = validated_short_code_max_length(state.config.short_code_max_length);

    if url.is_empty() {
        return Err(ApiError::BadRequest("Enter a destination.".to_string()));
    }
    require_servable(&url)?;

    // Extract user ID from claims
    let created_by = claims.as_ref().and_then(|c| c.user_id());

    let created = if let Some(custom) = custom_code {
        if custom.is_empty() || custom.len() > max_short_code_length {
            return Err(ApiError::BadRequest(format!(
                "A short code can have 1 to {} bytes.",
                max_short_code_length
            )));
        }

        let links = Arc::clone(&state.links);
        finish(async move { links.create(&custom, &url, created_by.as_deref()).await })
            .await
            .map_err(|e| {
                ApiError::Internal(format!("Failed to create URL with custom code: {}", e))
            })?
            .ok_or_else(|| ApiError::Conflict("This short code is taken.".to_string()))?
    } else {
        create_with_random_code(
            &state.links,
            &url,
            created_by.as_deref(),
            max_short_code_length,
        )
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to create URL: {}", e)))?
        .ok_or_else(|| {
            ApiError::Internal("Failed to create URL: Failed to generate unique short code".into())
        })?
    };

    Ok((
        StatusCode::CREATED,
        Json(ShortenedUrlResponse::with_base(created, base)),
    ))
}

/// Get a shortened URL by code
pub async fn get_url(
    State(state): State<Arc<AppState>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<ShortenedUrlResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;

    match state.links.get(&code).await {
        Ok(Some(url)) => Ok(Json(ShortenedUrlResponse::with_base(
            url,
            Some(state.config.redirect_base_url.as_str()),
        ))),
        Ok(None) => Err(no_such_link()),
        Err(e) => Err(ApiError::Internal(format!("Failed to get URL: {}", e))),
    }
}

/// Deactivate a shortened URL (admin only)
pub async fn deactivate_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<SuccessResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;
    // Check if user is admin
    let is_admin = is_user_admin(&state.db, &claims).await;
    if !is_admin {
        return Err(ApiError::Forbidden(
            "Only an admin can deactivate a link.".to_string(),
        ));
    }

    let links = Arc::clone(&state.links);
    match finish(async move { links.set_active(&code, false).await }).await {
        Ok(true) => Ok(Json(SuccessResponse {
            message: "URL deactivated successfully".to_string(),
        })),
        Ok(false) => Err(no_such_link()),
        Err(e) => Err(ApiError::Internal(format!(
            "Failed to deactivate URL: {}",
            e
        ))),
    }
}

/// Reactivate a shortened URL (admin only)
pub async fn reactivate_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<SuccessResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;
    // Check if user is admin
    let is_admin = is_user_admin(&state.db, &claims).await;
    if !is_admin {
        return Err(ApiError::Forbidden(
            "Only an admin can reactivate a link.".to_string(),
        ));
    }

    let links = Arc::clone(&state.links);
    match finish(async move { links.set_active(&code, true).await }).await {
        Ok(true) => Ok(Json(SuccessResponse {
            message: "URL reactivated successfully".to_string(),
        })),
        Ok(false) => Err(no_such_link()),
        Err(e) => Err(ApiError::Internal(format!(
            "Failed to reactivate URL: {}",
            e
        ))),
    }
}

/// Ensure the caller may mutate the given URL: they must be the owner or an admin.
/// Returns the existing URL on success so callers can reuse it without a second fetch.
async fn authorize_url_mutation(
    db: &PgPool,
    links: &LinkCache,
    claims: &Option<AuthClaims>,
    code: &str,
) -> Result<ShortenedUrl, ApiError> {
    let url = match links.get(code).await {
        Ok(Some(url)) => url,
        Ok(None) => {
            return Err(no_such_link());
        }
        Err(e) => {
            return Err(ApiError::Internal(format!("Failed to load URL: {}", e)));
        }
    };

    if is_user_admin(db, claims).await {
        return Ok(url);
    }

    let caller = claims.as_ref().and_then(|c| c.user_id());
    if let (Some(caller), Some(owner)) = (caller.as_deref(), url.created_by.as_deref()) {
        if caller == owner {
            return Ok(url);
        }
    }

    Err(ApiError::Forbidden(
        "Only an admin or the user who created this link can change it.".to_string(),
    ))
}

/// Update the destination of a shortened URL (owner or admin).
/// The previous destination is recorded in the URL's history.
pub async fn update_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
    Json(payload): Json<UpdateUrlRequest>,
) -> Result<Json<ShortenedUrlResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;

    let new_url = payload.url.trim();
    if new_url.is_empty() {
        return Err(ApiError::BadRequest("Enter a destination.".to_string()));
    }
    require_servable(new_url)?;

    authorize_url_mutation(&state.db, &state.links, &claims, &code).await?;

    let updated_by = claims.as_ref().and_then(|c| c.user_id());

    let links = Arc::clone(&state.links);
    let new_url = new_url.to_owned();
    let updated = finish(async move { links.update(&code, &new_url, updated_by.as_deref()).await });
    match updated.await {
        Ok(Some(url)) => Ok(Json(ShortenedUrlResponse::with_base(
            url,
            Some(state.config.redirect_base_url.as_str()),
        ))),
        Ok(None) => Err(no_such_link()),
        Err(e) => Err(ApiError::Internal(format!("Failed to update URL: {}", e))),
    }
}

/// Get the history of previous destinations for a shortened URL (owner or admin).
pub async fn get_url_history(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<Vec<UrlHistoryEntry>>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;

    authorize_url_mutation(&state.db, &state.links, &claims, &code).await?;

    match db::links::history(&state.db, &code).await {
        Ok(history) => Ok(Json(history)),
        Err(e) => Err(ApiError::Internal(format!(
            "Failed to load URL history: {}",
            e
        ))),
    }
}

/// List all shortened URLs
pub async fn list_urls(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Query(query): Query<ListQuery>,
) -> Result<Json<PaginatedUrlsResponse>, ApiError> {
    let filter = Filter {
        owner: visible_owner(&state.db, &claims, None).await?,
        after: query.cursor.as_deref().map(position).transpose()?,
        ..Filter::default()
    };
    let (urls, next_cursor) = page(&state, &filter, query.limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to list URLs: {}", e)))?;
    Ok(Json(PaginatedUrlsResponse {
        urls,
        has_more: next_cursor.is_some(),
        next_cursor,
    }))
}

/// Whose links the caller asked for: admins may ask for anyone's, everyone
/// else gets their own.
async fn visible_owner(
    db: &PgPool,
    claims: &Option<AuthClaims>,
    created_by: Option<String>,
) -> Result<Owner, ApiError> {
    if is_user_admin(db, claims).await {
        return Ok(match created_by {
            None => Owner::Anyone,
            Some(id) if id == "__null__" => Owner::Nobody,
            Some(id) => Owner::User(id),
        });
    }
    claims
        .as_ref()
        .and_then(AuthClaims::user_id)
        .map(Owner::User)
        .ok_or_else(|| {
            ApiError::Forbidden("Your sign-in names no user. Sign in again.".to_string())
        })
}

/// Where a page starts, from the cursor the previous page returned.
fn position(cursor: &str) -> Result<(i64, i64), ApiError> {
    let CursorData { created_at, id } = verify_cursor(cursor).map_err(|_| {
        ApiError::BadRequest("This list is out of date. Reload the page.".to_string())
    })?;
    Ok((created_at, id))
}

/// One page, and the cursor of the next one if there is more.
async fn page(
    state: &AppState,
    filter: &Filter,
    limit: i64,
) -> anyhow::Result<(Vec<ShortenedUrlResponse>, Option<String>)> {
    let limit = limit.max(0);
    let mut urls = state.links.find(filter, limit.saturating_add(1)).await?;
    let has_more = urls.len() as i64 > limit;
    urls.truncate(limit as usize);
    let next_cursor = match urls.last() {
        Some(last) if has_more => Some(create_cursor(&CursorData {
            created_at: last.created_at,
            id: last.id,
        })?),
        _ => None,
    };
    let base = Some(state.config.redirect_base_url.as_str());
    let urls = urls
        .into_iter()
        .map(|url| ShortenedUrlResponse::with_base(url, base))
        .collect();
    Ok((urls, next_cursor))
}

/// Health check endpoint
pub async fn health_check() -> Json<SuccessResponse> {
    Json(SuccessResponse {
        message: "OK".to_string(),
    })
}

#[derive(Serialize)]
pub struct UserInfo {
    pub user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub is_admin: bool,
}

/// Get current user information from token
pub async fn get_user_info(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
) -> Json<UserInfo> {
    let user_id = claims.as_ref().and_then(AuthClaims::user_id);
    let auth_method = claims.as_ref().and_then(AuthClaims::auth_method);
    let mut is_admin = claims.as_ref().is_some_and(AuthClaims::is_admin);
    if let (Some(user_id), Some(auth_method)) = (&user_id, &auth_method) {
        match db::users::seen(&state.db, user_id, auth_method).await {
            Ok(promoted) => is_admin |= promoted,
            Err(error) => tracing::warn!(%error, "failed to record a sign-in"),
        }
    }

    Json(UserInfo {
        user_id,
        email: claims.as_ref().and_then(AuthClaims::email),
        is_admin,
    })
}

#[derive(Serialize)]
pub struct AuthModeResponse {
    pub mode: String,
    pub short_code_max_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oauth: Option<OAuthFrontendConfig>,
}

#[derive(Serialize)]
pub struct OAuthFrontendConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub scopes: String,
    pub redirect_uri: String,
}

/// Get the authentication mode configured for this instance
/// This endpoint is public (no auth required) so frontend can determine auth flow
pub async fn get_auth_mode(State(state): State<Arc<AppState>>) -> Json<AuthModeResponse> {
    let mode = match state.config.auth.mode {
        crate::config::AuthMode::None => "none",
        crate::config::AuthMode::Oauth => "oauth",
        crate::config::AuthMode::Cloudflare => "cloudflare",
    };

    let oauth = state
        .config
        .auth
        .oauth
        .as_ref()
        .map(|oauth| OAuthFrontendConfig {
            issuer_url: oauth.issuer_url.clone(),
            client_id: oauth.client_id.clone(),
            scopes: oauth.scopes.clone(),
            redirect_uri: oauth.redirect_uri.clone(),
        });

    Json(AuthModeResponse {
        mode: mode.to_string(),
        short_code_max_length: state.config.short_code_max_length,
        oauth,
    })
}

#[cfg(test)]
mod tests {
    use super::{validated_short_code_max_length, MIN_SHORT_CODE_LENGTH};

    #[test]
    fn test_validated_short_code_max_length_uses_minimum() {
        assert_eq!(validated_short_code_max_length(1), MIN_SHORT_CODE_LENGTH);
        assert_eq!(validated_short_code_max_length(0), MIN_SHORT_CODE_LENGTH);
    }

    #[test]
    fn test_validated_short_code_max_length_keeps_config_value() {
        assert_eq!(validated_short_code_max_length(50), 50);
    }

    #[test]
    fn test_validated_short_code_max_length_allows_minimum() {
        assert_eq!(
            validated_short_code_max_length(MIN_SHORT_CODE_LENGTH),
            MIN_SHORT_CODE_LENGTH
        );
    }
}

#[cfg(test)]
mod authorization_tests {
    use super::*;
    use crate::config::CacheConfig;
    use serde_json::json;

    async fn owned_link(db: &PgPool, owner: &str) -> LinkCache {
        let links = LinkCache::new(db.clone(), &CacheConfig::default());
        links
            .create("authz", "https://example.com", Some(owner))
            .await
            .unwrap();
        links
    }

    fn claims(sub: &str, is_admin: bool) -> Option<AuthClaims> {
        Some(AuthClaims(Arc::new(json!({
            "sub": sub,
            "is_admin": is_admin,
            "auth_method": "oauth",
        }))))
    }

    #[sqlx::test]
    async fn owner_may_mutate_their_url(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let result = authorize_url_mutation(&db, &links, &claims("owner-1", false), "authz").await;
        assert!(result.is_ok());
    }

    #[sqlx::test]
    async fn admin_may_mutate_any_url(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let result =
            authorize_url_mutation(&db, &links, &claims("someone-else", true), "authz").await;
        assert!(result.is_ok());
    }

    #[sqlx::test]
    async fn non_owner_non_admin_is_forbidden(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorize_url_mutation(&db, &links, &claims("intruder", false), "authz")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);
    }

    #[sqlx::test]
    async fn unauthenticated_caller_is_forbidden(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorize_url_mutation(&db, &links, &None, "authz")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);
    }

    #[sqlx::test]
    async fn missing_url_is_not_found(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorize_url_mutation(&db, &links, &claims("owner-1", false), "ghost")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::NOT_FOUND);
    }
    #[sqlx::test]
    async fn only_an_admin_may_ask_for_other_peoples_links(db: PgPool) {
        let ask = |claims, created_by: Option<&str>| {
            let (db, created_by) = (db.clone(), created_by.map(str::to_owned));
            async move { visible_owner(&db, &claims, created_by).await }
        };

        let own = ask(claims("ann", false), Some("joe")).await.unwrap();
        assert!(matches!(own, Owner::User(id) if id == "ann"));
        let other = ask(claims("root", true), Some("joe")).await.unwrap();
        assert!(matches!(other, Owner::User(id) if id == "joe"));
        let all = ask(claims("root", true), None).await.unwrap();
        assert!(matches!(all, Owner::Anyone));

        db::users::promote(&db, "ann", "oauth").await.unwrap();
        let nobody = ask(claims("ann", false), Some("__null__")).await.unwrap();
        assert!(matches!(nobody, Owner::Nobody));
    }

    #[sqlx::test]
    async fn a_token_without_an_id_sees_no_links(db: PgPool) {
        let nameless = AuthClaims(Arc::new(json!({ "auth_method": "oauth" })));
        let refused = visible_owner(&db, &Some(nameless), None).await.unwrap_err();
        assert_eq!(refused.status_code(), StatusCode::FORBIDDEN);
    }
}

/// Query parameters for search endpoint
#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    /// Search query string; may be absent if there is a filter
    #[serde(default)]
    pub q: String,
    /// Filter by creator (use "__null__" for NULL created_by)
    pub created_by: Option<String>,
    /// Filter by created_at >= this value (inclusive)
    pub created_from: Option<i64>,
    /// Filter by created_at < this value (exclusive)
    pub created_to: Option<i64>,
    /// Filter by is_active status
    pub is_active: Option<bool>,
    /// Maximum number of results (default 50, max 200)
    #[serde(default = "default_search_limit")]
    pub limit: u32,
    /// Cursor for pagination
    pub cursor: Option<String>,
}

fn default_search_limit() -> u32 {
    50
}

/// Response for search endpoint
#[derive(Serialize)]
pub struct SearchResponse {
    pub items: Vec<ShortenedUrlResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// Search for URLs matching a query string
pub async fn search_urls(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<SearchResponse>, ApiError> {
    let q = query.q.trim();
    let filtered = query.created_by.is_some()
        || query.created_from.is_some()
        || query.created_to.is_some()
        || query.is_active.is_some();
    if q.is_empty() && !filtered {
        return Err(ApiError::BadRequest(
            "Enter something to search for, or choose a filter.".to_string(),
        ));
    }

    // Clamp limit to valid range
    let limit = query.limit.clamp(1, 200) as i64;

    let filter = Filter {
        owner: visible_owner(&state.db, &claims, query.created_by).await?,
        text: (!q.is_empty()).then(|| q.to_string()),
        created_from: query.created_from,
        created_to: query.created_to,
        active: query.is_active,
        after: query.cursor.as_deref().map(position).transpose()?,
    };
    let (items, next_cursor) = page(&state, &filter, limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Search failed: {}", e)))?;
    Ok(Json(SearchResponse {
        items,
        has_more: next_cursor.is_some(),
        next_cursor,
    }))
}
