use axum::body::to_bytes;
use axum::extract::{FromRequest, Request};
use axum::http::header::CONTENT_TYPE;
use serde::de::DeserializeOwned;

use super::handlers::ApiError;

const MAX_BODY: usize = 2 << 20;

/// In place of `axum::Json`: limit costs nothing extra, and refusal is JSON too.
pub struct Sent<T>(pub T);

impl<S: Sync, T: DeserializeOwned> FromRequest<S> for Sent<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, _: &S) -> Result<Self, ApiError> {
        const JSON: &[u8] = b"application/json";
        // Page of another site cannot send this type: browser asks us first.
        let declared = req.headers().get(CONTENT_TYPE).map(|kind| kind.as_bytes());
        if !declared
            .and_then(|kind| kind.get(..JSON.len()))
            .is_some_and(|kind| kind.eq_ignore_ascii_case(JSON))
        {
            return Err(ApiError::BadRequest(
                "The request needs the content type application/json.".to_owned(),
            ));
        }
        let sent = to_bytes(req.into_body(), MAX_BODY)
            .await
            .map_err(|_| ApiError::TooLarge)?;
        serde_json::from_slice(&sent).map(Self).map_err(|e| {
            ApiError::BadRequest(format!("The server could not read this request: {e}."))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    #[tokio::test]
    async fn only_what_is_declared_as_json_is_read() {
        let read = async |kind: &str| {
            let req = Request::post("/").header(CONTENT_TYPE, kind);
            let sent: Result<Sent<u8>, _> =
                Sent::from_request(req.body(Body::from("1")).unwrap(), &()).await;
            sent.is_ok()
        };
        assert!(read("application/json").await);
        assert!(read("Application/JSON; charset=utf-8").await);
        // what a form of another site can send
        for kind in ["text/plain", "application/x-www-form-urlencoded", ""] {
            assert!(!read(kind).await, "{kind}");
        }
    }
}
