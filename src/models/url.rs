use axum::http::HeaderValue;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Longest short code Lynx creates or looks up, in bytes. The link cache holds
/// a fixed number of codes, unknown ones included, so this bounds its keys.
pub const MAX_SHORT_CODE_BYTES: usize = 256;

/// The `Location` header for a destination; `None` if HTTP cannot carry it.
/// A header value holds visible ASCII and tab only, so anything else must be
/// percent-encoded before it is stored.
pub fn location_header(destination: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(destination).ok()
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ShortenedUrl {
    pub id: i64,
    pub short_code: String,
    pub original_url: String,
    pub created_at: i64,
    pub created_by: Option<String>,
    pub clicks: i64,
    pub is_active: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreateUrlRequest {
    pub url: String,
    pub custom_code: Option<String>,
}

/// A historical destination for a shortened URL, recorded each time the
/// destination changes.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UrlHistoryEntry {
    pub id: i64,
    pub short_code: String,
    pub historic_url: String,
    pub changed_at: i64,
    pub changed_by: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUrlRequest {
    pub url: String,
}
