use axum::http::HeaderValue;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Bounds keys of link cache: it counts codes, unknown ones too, and anyone can ask for any.
pub const MAX_SHORT_CODE_BYTES: usize = 256;

/// Redirect sends it as header, and Cloudflare takes 128 KB of those.
pub const MAX_DESTINATION_BYTES: usize = 64 << 10;

/// Header holds visible ASCII and tab only. `None`: anything else.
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
