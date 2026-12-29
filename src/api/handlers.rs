use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rand::distr::{Alphanumeric, Distribution};
use reqwest::Url;

use crate::api::code_param::decode_code_path_param;
use crate::api::finish::finish;
use crate::api::sent::Sent;
use crate::auth::AuthClaims;
use crate::cache::LinkCache;
use crate::config::Config;
use crate::db;
use crate::db::links::{Filter, Owner};
use crate::models::{
    location_header, CreateUrlRequest, ShortenedUrl, UpdateUrlRequest, UrlHistoryEntry,
    MAX_DESTINATION_BYTES, MAX_SHORT_CODE_BYTES,
};

pub struct AppState {
    pub db: PgPool,
    pub links: Arc<LinkCache>,
    pub config: Arc<Config>,
    /// Shortest codes were mostly taken at last look. Decides speed of next link, not its length.
    pub crowded: AtomicBool,
}

use crate::cursor::{create_cursor, verify_cursor, CursorData};

#[derive(Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Forbidden(String),
    NotFound(String),
    Conflict(String),
    TooLarge,
    Internal(String),
}

impl ApiError {
    pub fn status_code(&self) -> StatusCode {
        match self {
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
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
            ApiError::TooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "This request is too large. The limit is 2 MiB.".to_string(),
            ),
            ApiError::Internal(cause) => {
                tracing::error!("{cause}");
                let told = "The request failed.".to_string();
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
    pub cursor: Option<String>,
}

fn default_limit() -> i64 {
    50
}

/// Token says admin, or someone promoted them by hand.
async fn is_user_admin(db: &PgPool, claims: &Option<AuthClaims>) -> Result<bool, ApiError> {
    let Some(claims) = claims else {
        return Ok(false);
    };
    if claims.is_admin() {
        return Ok(true);
    }
    let (Some(user_id), Some(auth_method)) = (claims.user_id(), claims.auth_method()) else {
        return Ok(false);
    };
    db::users::is_admin(db, &user_id, &auth_method)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to look up an admin: {e}")))
}

const MIN_SHORT_CODE_LENGTH: usize = 3;
const MAX_SEARCH_BYTES: usize = 1 << 10;
/// Drawn at once, shortest first, this many of each length.
const CODES_PER_LENGTH: usize = 4;
const CODES: usize = 4 * CODES_PER_LENGTH;
/// Looks at longest length before giving up.
const LAST_LOOKS: usize = 4;

fn random_code(length: usize) -> String {
    let mut rng = rand::rng();
    (0..length)
        .map(|_| Alphanumeric.sample(&mut rng) as char)
        .collect()
}

pub(super) fn no_such_link() -> ApiError {
    ApiError::NotFound("This link does not exist.".to_string())
}

fn fits(text: &str, what: &str, most: usize) -> Result<(), ApiError> {
    if text.len() <= most {
        return Ok(());
    }
    Err(ApiError::BadRequest(format!(
        "The {what} is too long. The limit is {most} bytes."
    )))
}

/// Browser drops `.` and `..` from an address, percent-encoded too, and asks for another one.
fn openable(code: &str) -> Result<(), ApiError> {
    fits(code, "short code", MAX_SHORT_CODE_BYTES)?;
    if code.split('/').any(|part| part == "." || part == "..") {
        return Err(ApiError::BadRequest("Not a usable short code.".to_string()));
    }
    Ok(())
}

/// What browser can follow, wherever short link is opened.
fn destination(text: &str) -> Result<&str, ApiError> {
    let destination = text.trim();
    if destination.is_empty() {
        return Err(ApiError::BadRequest("Enter a destination.".to_string()));
    }
    fits(destination, "destination", MAX_DESTINATION_BYTES)?;
    if location_header(destination).is_none() {
        return Err(ApiError::BadRequest("Not percent-encoded.".to_string()));
    }
    // `example.com:80` parses: scheme with dot, then no slash.
    let absolute = Url::parse(destination)
        .is_ok_and(|url| !(url.cannot_be_a_base() && url.scheme().contains('.')));
    if !absolute {
        return Err(ApiError::BadRequest("Not a valid URL.".to_string()));
    }
    Ok(destination)
}

/// `None`: every code it drew was taken.
async fn create_with_random_code(
    state: &AppState,
    original_url: &str,
    created_by: Option<&str>,
) -> sqlx::Result<Option<ShortenedUrl>> {
    let links = &state.links;
    // Cheapest while most codes are free.
    if !state.crowded.load(Ordering::Relaxed) {
        let code = random_code(MIN_SHORT_CODE_LENGTH);
        let created = links.create(&code, original_url, created_by).await?;
        if created.is_some() {
            return Ok(created);
        }
    }
    // Nothing free, or another request took it first: go on one character longer.
    for longer in 0..MAX_SHORT_CODE_BYTES - MIN_SHORT_CODE_LENGTH + LAST_LOOKS {
        let codes: Vec<_> = (0..CODES)
            .map(|n| MIN_SHORT_CODE_LENGTH + longer + n / CODES_PER_LENGTH)
            .map(|length| random_code(length.min(MAX_SHORT_CODE_BYTES)))
            .collect();
        let created = links.create_first_free(&codes, original_url, created_by);
        if let Some(created) = created.await? {
            let crowded = longer > 0 || created.short_code != codes[0];
            state.crowded.store(crowded, Ordering::Relaxed);
            return Ok(Some(created));
        }
    }
    Ok(None)
}

pub async fn create_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Sent(payload): Sent<CreateUrlRequest>,
) -> Result<(StatusCode, Json<ShortenedUrlResponse>), ApiError> {
    let base = Some(state.config.redirect_base_url.as_str());

    let CreateUrlRequest { url, custom_code } = payload;

    let url = destination(&url)?.to_owned();

    let created_by = claims.as_ref().and_then(|c| c.user_id());

    let custom_code = custom_code
        .map(|code| code.trim().to_owned())
        .filter(|code| !code.is_empty());
    let (status, link) = if let Some(custom) = custom_code {
        openable(&custom)?;
        create_with_own_code(&state.links, custom, url, created_by).await?
    } else {
        let state = Arc::clone(&state);
        let created =
            finish(
                async move { create_with_random_code(&state, &url, created_by.as_deref()).await },
            )
            .await
            .map_err(|e| ApiError::Internal(format!("Failed to create URL: {}", e)))?
            .ok_or_else(|| ApiError::Internal("Every short code it drew was taken".into()))?;
        (StatusCode::CREATED, created)
    };

    Ok((status, Json(ShortenedUrlResponse::with_base(link, base))))
}

/// Same request again, since its answer was lost: finds what first one made.
async fn create_with_own_code(
    links: &Arc<LinkCache>,
    code: String,
    url: String,
    created_by: Option<String>,
) -> Result<(StatusCode, ShortenedUrl), ApiError> {
    let failed = |e: sqlx::Error| {
        // PostgreSQL text cannot hold NUL. It looks anyway, so nothing here does.
        if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("22021") {
            return ApiError::BadRequest("Contains a NUL character.".to_string());
        }
        ApiError::Internal(format!("Failed to create URL with custom code: {}", e))
    };
    let created = {
        let (links, code, url) = (Arc::clone(links), code.clone(), url.clone());
        let created_by = created_by.clone();
        finish(async move { links.create(&code, &url, created_by.as_deref()).await })
    };
    if let Some(created) = created.await.map_err(failed)? {
        return Ok((StatusCode::CREATED, created));
    }
    let there = links.get(&code).await.map_err(failed)?;
    there
        .filter(|link| link.created_by == created_by && link.original_url == url && link.is_active)
        .map(|link| (StatusCode::OK, link))
        .ok_or_else(|| ApiError::Conflict("Already taken.".to_string()))
}

pub async fn get_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<ShortenedUrlResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;
    let url = authorized_link(&state.db, &state.links, &claims, &code).await?;
    Ok(Json(ShortenedUrlResponse::with_base(
        url,
        Some(state.config.redirect_base_url.as_str()),
    )))
}

pub async fn deactivate_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<SuccessResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;
    let is_admin = is_user_admin(&state.db, &claims).await?;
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

pub async fn reactivate_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<SuccessResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;
    let is_admin = is_user_admin(&state.db, &claims).await?;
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

/// Creator or admin. Creator first: database is asked only about someone else's link.
pub(super) async fn authorized_link(
    db: &PgPool,
    links: &LinkCache,
    claims: &Option<AuthClaims>,
    code: &str,
) -> Result<ShortenedUrl, ApiError> {
    let url = match links.get(code).await {
        Ok(Some(url)) => url,
        Ok(None) => return Err(no_such_link()),
        Err(e) => return Err(ApiError::Internal(format!("Failed to load URL: {}", e))),
    };

    let caller = claims.as_ref().and_then(AuthClaims::user_id);
    let own = caller.is_some() && caller == url.created_by;
    if own || is_user_admin(db, claims).await? {
        return Ok(url);
    }
    Err(ApiError::Forbidden(
        "Only an admin or the user who created this link can open or change it.".to_string(),
    ))
}

/// Old destination goes to history.
pub async fn update_url(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
    Sent(payload): Sent<UpdateUrlRequest>,
) -> Result<Json<ShortenedUrlResponse>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;

    let new_url = destination(&payload.url)?;

    authorized_link(&state.db, &state.links, &claims, &code).await?;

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

pub async fn get_url_history(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Path(encoded_code): Path<String>,
) -> Result<Json<Vec<UrlHistoryEntry>>, ApiError> {
    let code = decode_code_path_param(&encoded_code)?;

    authorized_link(&state.db, &state.links, &claims, &code).await?;

    match db::links::history(&state.db, &code).await {
        Ok(history) => Ok(Json(history)),
        Err(e) => Err(ApiError::Internal(format!(
            "Failed to load URL history: {}",
            e
        ))),
    }
}

pub async fn list_urls(
    State(state): State<Arc<AppState>>,
    Extension(claims): Extension<Option<AuthClaims>>,
    Query(query): Query<ListQuery>,
) -> Result<Json<PaginatedUrlsResponse>, ApiError> {
    let filter = Filter {
        visible_to: visible_to(&state.db, &claims).await?,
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

/// Admin sees everyone's links (`None`), others only their own.
async fn visible_to(db: &PgPool, claims: &Option<AuthClaims>) -> Result<Option<String>, ApiError> {
    if is_user_admin(db, claims).await? {
        return Ok(None);
    }
    let caller = claims.as_ref().and_then(AuthClaims::user_id);
    caller
        .map(Some)
        .ok_or_else(|| ApiError::Forbidden("Your sign-in has no user ID.".to_string()))
}

fn position(cursor: &str) -> Result<(i64, i64), ApiError> {
    let CursorData { created_at, id } = verify_cursor(cursor).map_err(|_| {
        ApiError::BadRequest("This list is out of date. Reload the page.".to_string())
    })?;
    Ok((created_at, id))
}

async fn page(
    state: &AppState,
    filter: &Filter,
    limit: i64,
) -> anyhow::Result<(Vec<ShortenedUrlResponse>, Option<String>)> {
    let limit = limit.clamp(1, 1000);
    let mut urls = state.links.find(filter, limit + 1).await?;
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

/// Public: page needs it to know how to sign in.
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
        oauth,
    })
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    /// Absent when there is filter only.
    #[serde(default)]
    pub q: String,
    /// "__null__": links without creator.
    pub created_by: Option<String>,
    /// Inclusive.
    pub created_from: Option<i64>,
    /// Exclusive.
    pub created_to: Option<i64>,
    pub is_active: Option<bool>,
    #[serde(default = "default_limit")]
    pub limit: i64,
    pub cursor: Option<String>,
}

#[derive(Serialize)]
pub struct SearchResponse {
    pub items: Vec<ShortenedUrlResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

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
            "Enter a search term or choose a filter.".to_string(),
        ));
    }

    fits(q, "search", MAX_SEARCH_BYTES)?;

    let filter = Filter {
        visible_to: visible_to(&state.db, &claims).await?,
        owner: match query.created_by {
            None => Owner::Anyone,
            Some(id) if id == "__null__" => Owner::Nobody,
            Some(id) => Owner::User(id),
        },
        text: (!q.is_empty()).then(|| q.to_string()),
        created_from: query.created_from,
        created_to: query.created_to,
        active: query.is_active,
        after: query.cursor.as_deref().map(position).transpose()?,
    };
    let (items, next_cursor) = page(&state, &filter, query.limit)
        .await
        .map_err(|e| ApiError::Internal(format!("Search failed: {}", e)))?;
    Ok(Json(SearchResponse {
        items,
        has_more: next_cursor.is_some(),
        next_cursor,
    }))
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
    async fn creator_may_open_and_change_their_link(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let result = authorized_link(&db, &links, &claims("owner-1", false), "authz").await;
        assert!(result.is_ok());
    }

    #[sqlx::test]
    async fn admin_may_open_and_change_any_link(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let result = authorized_link(&db, &links, &claims("someone-else", true), "authz").await;
        assert!(result.is_ok());
    }

    #[sqlx::test]
    async fn non_owner_non_admin_is_forbidden(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorized_link(&db, &links, &claims("intruder", false), "authz")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);
    }

    #[sqlx::test]
    async fn unauthenticated_caller_is_forbidden(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorized_link(&db, &links, &None, "authz")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);
    }

    #[sqlx::test]
    async fn missing_url_is_not_found(db: PgPool) {
        let links = owned_link(&db, "owner-1").await;
        let err = authorized_link(&db, &links, &claims("owner-1", false), "ghost")
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::NOT_FOUND);
    }
    #[sqlx::test]
    async fn only_an_admin_sees_other_peoples_links(db: PgPool) {
        let ann = claims("ann", false);
        assert_eq!(visible_to(&db, &ann).await.unwrap().as_deref(), Some("ann"));
        assert_eq!(visible_to(&db, &claims("root", true)).await.unwrap(), None);
        db::users::promote(&db, "ann", "oauth").await.unwrap();
        assert_eq!(visible_to(&db, &ann).await.unwrap(), None);
    }

    #[sqlx::test]
    async fn a_token_without_an_id_sees_no_links(db: PgPool) {
        let nameless = AuthClaims(Arc::new(json!({ "auth_method": "oauth" })));
        let refused = visible_to(&db, &Some(nameless)).await.unwrap_err();
        assert_eq!(refused.status_code(), StatusCode::FORBIDDEN);
    }
}
