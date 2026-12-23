use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

use super::handlers::{no_such_link, ApiError};

pub fn decode_code_path_param(code: &str) -> Result<String, ApiError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(code)
        .map_err(|_| ApiError::BadRequest("Invalid encoded short code".to_string()))?;

    let code = String::from_utf8(bytes)
        .map_err(|_| ApiError::BadRequest("Invalid encoded short code".to_string()))?;
    // PostgreSQL text cannot hold NUL, so no link has one
    if code.contains('\0') {
        return Err(no_such_link());
    }
    Ok(code)
}
