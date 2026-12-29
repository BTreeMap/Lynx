pub mod analytics;
pub mod code_param;
mod finish;
pub mod handlers;
pub mod routes;
mod sent;
pub mod static_files;

pub use routes::{create_api_router, signed_in};

/// Page's own files only, in no other site's frame. It reads what identity provider of any address says.
const POLICY: &str = "default-src 'self'; connect-src *; img-src 'self' data:; object-src 'none'; \
     base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
