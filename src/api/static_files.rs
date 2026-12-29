//! Same file in Lynx, Serval and Eider. Page, as its build left it in `frontend/dist`: each file, and beside it as Brotli
//! where that is shorter.

use axum::http::header;
use axum::http::{HeaderMap, HeaderName, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rust_embed::RustEmbed;

use super::POLICY;

#[derive(RustEmbed)]
#[folder = "frontend/dist/"]
struct Dist;

const SECURITY: [(HeaderName, &str); 4] = [
    (HeaderName::from_static("content-security-policy"), POLICY),
    (HeaderName::from_static("x-content-type-options"), "nosniff"),
    (HeaderName::from_static("referrer-policy"), "no-referrer"),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    ),
];

pub async fn serve(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        let error = r#"{"error":"There is no such endpoint."}"#;
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "application/json")],
            error,
        )
            .into_response();
    }
    // Without a dot it is address of a screen: page's own router knows it.
    let path = if path.contains('.') {
        path
    } else {
        "index.html"
    };
    let short = reads_brotli(&headers).then(|| Dist::get(&format!("{path}.br")));
    let encoding = match &short {
        Some(Some(_)) => Some([(header::CONTENT_ENCODING, "br")]),
        _ => None,
    };
    let Some(file) = short.flatten().or_else(|| Dist::get(path)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tag = base64::Engine::encode(&URL_SAFE_NO_PAD, &file.metadata.sha256_hash()[..12]);
    let tag = format!("\"{tag}\"");
    // Proxy may have marked it as weak.
    let known = headers.get(header::IF_NONE_MATCH).map(|v| v.as_bytes());
    let is_known = known.is_some_and(|v| v.strip_prefix(b"W/").unwrap_or(v) == tag.as_bytes());
    let tag = [(header::ETAG, tag)];
    let vary = [(header::VARY, "accept-encoding")];
    let kept = kept(path).map(|age| [(header::CACHE_CONTROL, age)]);
    if is_known {
        return (StatusCode::NOT_MODIFIED, kept, tag, vary).into_response();
    }
    let kind = mime_guess::from_path(path).first_or_octet_stream();
    let kind = match kind.type_().as_str() {
        "text" => format!("{kind}; charset=utf-8"),
        _ => kind.to_string(),
    };
    let kind = [(header::CONTENT_TYPE, kind)];
    (kept, encoding, tag, vary, kind, SECURITY, file.data).into_response()
}

/// Browsers say so on HTTPS and localhost only.
fn reads_brotli(headers: &HeaderMap) -> bool {
    let read = headers.get_all(header::ACCEPT_ENCODING).iter();
    read.flat_map(|line| line.as_bytes().split(|byte| *byte == b','))
        .any(|name| name.trim_ascii() == b"br")
}

/// Vite puts hash of contents into names under `assets/`. Page names them: old one would ask for files that are gone, so it
/// is asked for anew each time, as browsers do with an answer that says nothing.
fn kept(path: &str) -> Option<&'static str> {
    if path.starts_with("assets/") {
        Some("public, max-age=31536000, immutable")
    } else if path.ends_with(".html") {
        None
    } else {
        Some("public, max-age=604800")
    }
}
