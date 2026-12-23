mod listen;

use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::str::FromStr;

use anyhow::{anyhow, bail, Context};
use axum::http::StatusCode;
use ipnet::IpNet;
use serde::{Deserialize, Serialize};

/// `None`: not set, or empty. Value that does not parse stops start.
fn setting<T>(name: &str) -> anyhow::Result<Option<T>>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    let text = std::env::var(name).unwrap_or_default();
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value = text.parse();
    value
        .map(Some)
        .with_context(|| format!("{name} is '{text}'"))
}

/// Lower case, empty if not set.
fn choice(name: &str) -> anyhow::Result<String> {
    Ok(setting::<String>(name)?.unwrap_or_default().to_lowercase())
}

fn switch(name: &str) -> anyhow::Result<bool> {
    match choice(name)?.as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "" | "false" | "0" | "no" | "off" => Ok(false),
        other => bail!("{name} is '{other}'; it can be true or false"),
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "u16")]
#[derive(Default)]
pub enum RedirectMode {
    /// 308. Keeps method and body.
    #[default]
    Permanent,

    /// 307. Keeps method and body.
    Temporary,

    /// 303. Always becomes GET.
    SeeOther,

    /// 301. POST may become GET.
    MovedPermanently,

    /// 302. POST may become GET.
    Found,
}

impl TryFrom<u16> for RedirectMode {
    type Error = String;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        match value {
            308 => Ok(RedirectMode::Permanent),
            307 => Ok(RedirectMode::Temporary),
            303 => Ok(RedirectMode::SeeOther),
            301 => Ok(RedirectMode::MovedPermanently),
            302 => Ok(RedirectMode::Found),
            other => Err(format!(
                "Invalid redirect code: {}. Allowed: 301, 302, 303, 307, 308",
                other
            )),
        }
    }
}

impl From<RedirectMode> for StatusCode {
    fn from(mode: RedirectMode) -> Self {
        match mode {
            RedirectMode::Permanent => StatusCode::PERMANENT_REDIRECT,
            RedirectMode::Temporary => StatusCode::TEMPORARY_REDIRECT,
            RedirectMode::SeeOther => StatusCode::SEE_OTHER,
            RedirectMode::MovedPermanently => StatusCode::MOVED_PERMANENTLY,
            RedirectMode::Found => StatusCode::FOUND,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub database: DatabaseConfig,
    pub api_addr: SocketAddr,
    pub redirect_addr: SocketAddr,
    pub redirect_base_url: String,
    pub auth: AuthConfig,
    pub cache: CacheConfig,
    pub pagination: PaginationConfig,
    #[serde(default = "Config::default_short_code_max_length")]
    pub short_code_max_length: usize,
    #[serde(default)]
    pub analytics: AnalyticsConfig,
    #[serde(default)]
    pub redirect_status: RedirectMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheConfig {
    #[serde(default = "CacheConfig::default_max_entries")]
    pub max_entries: u64,
    #[serde(default = "CacheConfig::default_flush_interval_secs")]
    pub flush_interval_secs: u64,
    #[serde(default = "CacheConfig::default_actor_buffer_size")]
    pub actor_buffer_size: usize,
    #[serde(default = "CacheConfig::default_actor_flush_interval_ms")]
    pub actor_flush_interval_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginationConfig {
    /// None: random key, cursors die at restart.
    pub cursor_hmac_secret: Option<String>,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            max_entries: Self::default_max_entries(),
            flush_interval_secs: Self::default_flush_interval_secs(),
            actor_buffer_size: Self::default_actor_buffer_size(),
            actor_flush_interval_ms: Self::default_actor_flush_interval_ms(),
        }
    }
}

impl CacheConfig {
    const fn default_max_entries() -> u64 {
        500_000
    }

    const fn default_flush_interval_secs() -> u64 {
        5
    }

    const fn default_actor_buffer_size() -> usize {
        1_000_000
    }

    const fn default_actor_flush_interval_ms() -> u64 {
        100
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    pub url: String,
    #[serde(default = "DatabaseConfig::default_max_connections")]
    pub max_connections: u32,
}

impl DatabaseConfig {
    const fn default_max_connections() -> u32 {
        30
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMode {
    None,
    Oauth,
    Cloudflare,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    pub mode: AuthMode,
    #[serde(default)]
    pub oauth: Option<OAuthConfig>,
    #[serde(default)]
    pub cloudflare: Option<CloudflareConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub issuer_url: String,
    pub audience: String,
    pub client_id: String,
    #[serde(default = "OAuthConfig::default_scopes")]
    pub scopes: String,
    pub redirect_uri: String,
    #[serde(default)]
    pub jwks_url: Option<String>,
    #[serde(default = "OAuthConfig::default_cache_ttl_secs")]
    pub jwks_cache_ttl_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudflareConfig {
    pub team_domain: String,
    pub audience: String,
    #[serde(default = "CloudflareConfig::default_cache_ttl_secs")]
    pub certs_cache_ttl_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsConfig {
    #[serde(default)]
    pub enabled: bool,

    pub geoip_city_db_path: Option<String>,

    pub geoip_asn_db_path: Option<String>,

    #[serde(default)]
    pub ip_anonymization: bool,

    #[serde(default)]
    pub trusted_proxy_mode: TrustedProxyMode,

    #[serde(default)]
    pub trusted_proxies: Vec<IpNet>,

    /// Hops to skip from right in X-Forwarded-For.
    pub num_trusted_proxies: Option<usize>,

    #[serde(default = "AnalyticsConfig::default_flush_interval_secs")]
    pub flush_interval_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum TrustedProxyMode {
    /// Socket address only.
    #[default]
    None,
    /// Forwarded, X-Forwarded-For.
    Standard,
    /// CF-Connecting-IP.
    Cloudflare,
}

impl Default for AnalyticsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            geoip_city_db_path: None,
            geoip_asn_db_path: None,
            ip_anonymization: false,
            trusted_proxy_mode: TrustedProxyMode::None,
            trusted_proxies: Vec::new(),
            num_trusted_proxies: None,
            flush_interval_secs: Self::default_flush_interval_secs(),
        }
    }
}

impl AnalyticsConfig {
    const fn default_flush_interval_secs() -> u64 {
        60
    }
}

impl OAuthConfig {
    const fn default_cache_ttl_secs() -> u64 {
        300
    }

    fn default_scopes() -> String {
        "openid profile email".to_string()
    }
}

impl CloudflareConfig {
    const fn default_cache_ttl_secs() -> u64 {
        86400
    }
}

impl Config {
    const fn default_short_code_max_length() -> usize {
        50
    }

    pub fn from_env() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();

        let database_url = std::env::var("DATABASE_URL").context("DATABASE_URL must be set")?;

        let database_max_connections = setting::<NonZeroU32>("DATABASE_MAX_CONNECTIONS")?
            .map_or_else(DatabaseConfig::default_max_connections, NonZeroU32::get);

        let cache_max_entries =
            setting("CACHE_MAX_ENTRIES")?.unwrap_or_else(CacheConfig::default_max_entries);

        let cache_flush_interval_secs = setting::<NonZeroU64>("CACHE_FLUSH_INTERVAL_SECS")?
            .map_or_else(CacheConfig::default_flush_interval_secs, NonZeroU64::get);

        let actor_buffer_size = setting::<NonZeroUsize>("ACTOR_BUFFER_SIZE")?
            .map_or_else(CacheConfig::default_actor_buffer_size, NonZeroUsize::get);

        let actor_flush_interval_ms = setting::<NonZeroU64>("ACTOR_FLUSH_INTERVAL_MS")?
            .map_or_else(
                CacheConfig::default_actor_flush_interval_ms,
                NonZeroU64::get,
            );

        let api_addr = listen::from_env("API_ADDR", 8080)?;
        let redirect_addr = listen::from_env("REDIRECT_ADDR", 3000)?;
        let redirect_scheme = std::env::var("REDIRECT_SCHEME")
            .ok()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if redirect_addr.port() == 443 {
                    "https"
                } else {
                    "http"
                }
                .to_string()
            });

        let redirect_base_url = std::env::var("REDIRECT_BASE_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| listen::local_url(&redirect_scheme, redirect_addr));

        let disable_auth = switch("DISABLE_AUTH")?;

        let auth_mode = match choice("AUTH_MODE")?.as_str() {
            _ if disable_auth => AuthMode::None,
            "" | "none" => AuthMode::None,
            "oauth" => AuthMode::Oauth,
            "cloudflare" => AuthMode::Cloudflare,
            other => bail!("AUTH_MODE is '{other}'; it can be none, oauth or cloudflare"),
        };

        let oauth = if matches!(auth_mode, AuthMode::Oauth) {
            let issuer_url = std::env::var("OAUTH_ISSUER_URL")
                .context("OAUTH_ISSUER_URL must be set when AUTH_MODE=oauth")?;
            let client_id = std::env::var("OAUTH_CLIENT_ID")
                .context("OAUTH_CLIENT_ID must be set when AUTH_MODE=oauth")?;
            let audience = std::env::var("OAUTH_AUDIENCE").unwrap_or_else(|_| client_id.clone());
            let scopes =
                std::env::var("OAUTH_SCOPES").unwrap_or_else(|_| OAuthConfig::default_scopes());
            let redirect_uri = std::env::var("OAUTH_REDIRECT_URI")
                .context("OAUTH_REDIRECT_URI must be set when AUTH_MODE=oauth")?;
            let jwks_url = std::env::var("OAUTH_JWKS_URL").ok();
            let jwks_cache_ttl_secs = setting("OAUTH_JWKS_CACHE_SECS")?
                .unwrap_or_else(OAuthConfig::default_cache_ttl_secs);

            Some(OAuthConfig {
                issuer_url,
                audience,
                client_id,
                scopes,
                redirect_uri,
                jwks_url,
                jwks_cache_ttl_secs,
            })
        } else {
            None
        };

        let cloudflare = if matches!(auth_mode, AuthMode::Cloudflare) {
            let team_domain = std::env::var("CLOUDFLARE_TEAM_DOMAIN")
                .context("CLOUDFLARE_TEAM_DOMAIN must be set when AUTH_MODE=cloudflare")?;
            let audience = std::env::var("CLOUDFLARE_AUDIENCE")
                .context("CLOUDFLARE_AUDIENCE must be set when AUTH_MODE=cloudflare")?;
            let certs_cache_ttl_secs = setting("CLOUDFLARE_CERTS_CACHE_SECS")?
                .unwrap_or_else(CloudflareConfig::default_cache_ttl_secs);

            Some(CloudflareConfig {
                team_domain,
                audience,
                certs_cache_ttl_secs,
            })
        } else {
            None
        };

        let cursor_hmac_secret = std::env::var("LYNX_SERVER_SECRET")
            .ok()
            .filter(|secret| !secret.is_empty());

        let short_code_max_length = setting("SHORT_CODE_MAX_LENGTH")?
            .unwrap_or_else(Config::default_short_code_max_length)
            .min(crate::models::MAX_SHORT_CODE_BYTES);

        if cursor_hmac_secret.is_none() {
            tracing::warn!(
                "LYNX_SERVER_SECRET is not set. Using a dynamic key generated at runtime. \
                Previous cursors won't work after server restart. \
                For production, set LYNX_SERVER_SECRET in your environment."
            );
        }

        let analytics_enabled = switch("ANALYTICS_ENABLED")?;

        let analytics = if analytics_enabled {
            let geoip_city_db_path = std::env::var("ANALYTICS_GEOIP_CITY_DB_PATH").ok();
            let geoip_asn_db_path = std::env::var("ANALYTICS_GEOIP_ASN_DB_PATH").ok();

            let ip_anonymization = switch("ANALYTICS_IP_ANONYMIZATION")?;

            let trusted_proxy_mode = match choice("ANALYTICS_TRUSTED_PROXY_MODE")?.as_str() {
                "" | "none" => TrustedProxyMode::None,
                "standard" => TrustedProxyMode::Standard,
                "cloudflare" => TrustedProxyMode::Cloudflare,
                other => bail!(
                    "ANALYTICS_TRUSTED_PROXY_MODE is '{other}'; it can be none, standard or cloudflare"
                ),
            };

            let trusted_proxies = choice("ANALYTICS_TRUSTED_PROXIES")?
                .split(',')
                .map(str::trim)
                .filter(|range| !range.is_empty())
                .map(|range| {
                    let parsed = range.parse();
                    parsed.with_context(|| {
                        format!(
                            "ANALYTICS_TRUSTED_PROXIES has '{range}'; write ranges like 10.0.0.0/8"
                        )
                    })
                })
                .collect::<anyhow::Result<_>>()?;

            let num_trusted_proxies = setting("ANALYTICS_NUM_TRUSTED_PROXIES")?;

            let flush_interval_secs = setting::<NonZeroU64>("ANALYTICS_FLUSH_INTERVAL_SECS")?
                .map_or_else(
                    AnalyticsConfig::default_flush_interval_secs,
                    NonZeroU64::get,
                );

            AnalyticsConfig {
                enabled: true,
                geoip_city_db_path,
                geoip_asn_db_path,
                ip_anonymization,
                trusted_proxy_mode,
                trusted_proxies,
                num_trusted_proxies,
                flush_interval_secs,
            }
        } else {
            AnalyticsConfig::default()
        };

        let redirect_status = match setting::<u16>("REDIRECT_STATUS_CODE")? {
            Some(code) => RedirectMode::try_from(code)
                .map_err(|allowed| anyhow!("REDIRECT_STATUS_CODE: {allowed}"))?,
            None => RedirectMode::default(),
        };

        Ok(Config {
            database: DatabaseConfig {
                url: database_url,
                max_connections: database_max_connections,
            },
            api_addr,
            redirect_addr,
            redirect_base_url,
            auth: AuthConfig {
                mode: auth_mode,
                oauth,
                cloudflare,
            },
            cache: CacheConfig {
                max_entries: cache_max_entries,
                flush_interval_secs: cache_flush_interval_secs,
                actor_buffer_size,
                actor_flush_interval_ms,
            },
            pagination: PaginationConfig { cursor_hmac_secret },
            short_code_max_length,
            analytics,
            redirect_status,
        })
    }
}
