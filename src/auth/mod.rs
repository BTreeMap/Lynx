mod token;

use std::sync::Arc;

use axum::{
    extract::Request,
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;
use tracing::warn;

use crate::api::handlers::ErrorResponse;
use crate::config::{AuthConfig, AuthMode};

use self::token::TokenValidator;

pub struct AuthService {
    strategy: AuthStrategy,
}

enum AuthStrategy {
    None,
    OAuth(Arc<TokenValidator>),
    Cloudflare(Arc<TokenValidator>),
}

/// What Lynx reads of a token. All but `sub` may be missing, or of another type, which says nothing.
#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    email: Value,
    #[serde(default)]
    is_admin: Value,
    #[serde(default)]
    roles: Value,
    #[serde(default)]
    role: Value,
}

impl Claims {
    /// `is_admin`, else `roles`, else `role`.
    fn is_admin(&self) -> bool {
        let says = |role: &Value| {
            let role = role.as_str();
            role.is_some_and(|role| role.eq_ignore_ascii_case("admin"))
        };
        match (self.is_admin.as_bool(), self.roles.as_array()) {
            (Some(is_admin), _) => is_admin,
            (None, Some(roles)) => roles.iter().any(says),
            (None, None) => says(&self.role),
        }
    }
}

/// Who asks. Only a verified token makes one.
#[derive(Clone, Debug)]
pub struct Caller {
    /// `sub`. With `AUTH_MODE=none`: fixed UUID.
    pub id: String,
    /// For display only: never identity, never stored.
    pub email: Option<String>,
    /// So says token. Database may say it too.
    pub is_admin: bool,
    /// Part of identity: two providers can give same `sub`.
    pub method: &'static str,
}

impl Caller {
    fn new(claims: Claims, method: &'static str) -> Self {
        Self {
            email: claims.email.as_str().map(str::to_owned),
            is_admin: claims.is_admin(),
            id: claims.sub,
            method,
        }
    }
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("missing Authorization header")]
    MissingAuthorization,
    #[error("invalid Authorization header format")]
    InvalidAuthorization,
    #[error("token validation failed: {0:#}")]
    Token(anyhow::Error),
}

impl AuthService {
    pub async fn new(config: AuthConfig) -> anyhow::Result<Self> {
        let strategy = match config.mode {
            AuthMode::None => AuthStrategy::None,
            AuthMode::Oauth => {
                let oauth_config = config.oauth.ok_or_else(|| {
                    anyhow::anyhow!("AUTH_MODE=oauth but no OAuth configuration was provided")
                })?;
                AuthStrategy::OAuth(TokenValidator::start(
                    &oauth_config.issuer_url,
                    &oauth_config.audience,
                    oauth_config.jwks_url,
                )?)
            }
            AuthMode::Cloudflare => {
                let cloudflare_config = config.cloudflare.ok_or_else(|| {
                    anyhow::anyhow!(
                        "AUTH_MODE=cloudflare but no Cloudflare configuration was provided"
                    )
                })?;
                AuthStrategy::Cloudflare(TokenValidator::cloudflare(
                    &cloudflare_config.team_domain,
                    &cloudflare_config.audience,
                )?)
            }
        };

        Ok(Self { strategy })
    }

    pub async fn authenticate(&self, headers: &HeaderMap) -> Result<Caller, AuthError> {
        let (validator, token, method) = match &self.strategy {
            AuthStrategy::None => {
                return Ok(Caller {
                    id: "00000000-0000-0000-0000-000000000000".to_owned(),
                    email: None,
                    is_admin: true,
                    method: "none",
                });
            }
            AuthStrategy::OAuth(validator) => {
                // Name of scheme ignores case.
                let token = text(headers, "authorization")?
                    .split_once(' ')
                    .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
                    .map(|(_, token)| token.trim())
                    .ok_or(AuthError::InvalidAuthorization)?;
                (validator, token, "oauth")
            }
            AuthStrategy::Cloudflare(validator) => {
                let token = text(headers, "cf-access-jwt-assertion")?;
                (validator, token, "cloudflare")
            }
        };
        match validator.validate(token).await {
            Ok(claims) => Ok(Caller::new(claims, method)),
            Err(error) => Err(AuthError::Token(error)),
        }
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, AuthError> {
    let value = headers.get(name).ok_or(AuthError::MissingAuthorization)?;
    value.to_str().map_err(|_| AuthError::InvalidAuthorization)
}

pub async fn auth_middleware(
    auth_service: Arc<AuthService>,
    headers: HeaderMap,
    mut request: Request,
    next: Next,
) -> Response {
    match auth_service.authenticate(&headers).await {
        Ok(caller) => {
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
        Err(err) => {
            // Page asks before it knows how to sign in, and so does anyone: no news for operator.
            if !matches!(err, AuthError::MissingAuthorization) {
                warn!(error = %err, "Authentication failed");
            }
            let error = err.to_string();
            (StatusCode::UNAUTHORIZED, Json(ErrorResponse { error })).into_response()
        }
    }
}
