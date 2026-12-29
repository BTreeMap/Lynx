use std::net::{IpAddr, SocketAddr};
use std::num::{NonZeroU32, NonZeroU64};

use anyhow::{anyhow, bail, Context};
use axum::http::StatusCode;
use ipnet::IpNet;

use crate::settings::{self, Settings};

impl<F: Fn(&str) -> Option<String>> Settings<F> {
    /// Lower case, empty if unset.
    fn choice(&self, name: &str) -> String {
        self.text(name).unwrap_or_default().to_lowercase()
    }

    fn switch(&self, name: &str) -> anyhow::Result<bool> {
        match self.choice(name).as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "" | "false" | "0" | "no" | "off" => Ok(false),
            other => bail!("{name} is '{other}'; it can be true or false"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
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

#[derive(Debug, Clone)]
pub struct Config {
    pub database: DatabaseConfig,
    pub api_addr: SocketAddr,
    pub redirect_addr: SocketAddr,
    pub redirect_base_url: String,
    pub auth: AuthConfig,
    pub cache: CacheConfig,
    pub pagination: PaginationConfig,
    pub analytics: AnalyticsConfig,
    pub redirect_status: RedirectMode,
}

#[derive(Debug, Clone)]
pub struct CacheConfig {
    pub max_entries: u64,
    pub flush_interval_secs: u64,
    pub actor_flush_interval_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PaginationConfig {
    /// None: random key, cursors die at restart.
    pub cursor_hmac_secret: Option<String>,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            max_entries: 500_000,
            flush_interval_secs: 5,
            actor_flush_interval_ms: 100,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub url: String,
    pub max_connections: u32,
}

#[derive(Debug, Clone)]
pub enum AuthMode {
    None,
    Oauth,
    Cloudflare,
}

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub mode: AuthMode,
    pub oauth: Option<OAuthConfig>,
    pub cloudflare: Option<CloudflareConfig>,
}

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub issuer_url: String,
    pub audience: String,
    pub client_id: String,
    pub scopes: String,
    pub redirect_uri: String,
    pub jwks_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct CloudflareConfig {
    pub team_domain: String,
    pub audience: String,
}

#[derive(Debug, Clone)]
pub struct AnalyticsConfig {
    pub enabled: bool,

    pub geoip_city_db_path: Option<String>,

    pub geoip_asn_db_path: Option<String>,

    pub ip_anonymization: bool,

    pub trusted_proxy_mode: TrustedProxyMode,

    pub trusted_proxies: Vec<IpNet>,

    /// Hops to skip from right in X-Forwarded-For.
    pub num_trusted_proxies: Option<usize>,

    pub flush_interval_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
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
            flush_interval_secs: 60,
        }
    }
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        dotenvy::dotenv().ok();
        Self::read(&settings::from_env())
    }

    fn read<F: Fn(&str) -> Option<String>>(settings: &Settings<F>) -> anyhow::Result<Self> {
        let database = DatabaseConfig {
            url: settings.required("DATABASE_URL")?,
            max_connections: settings
                .parsed("DATABASE_MAX_CONNECTIONS")?
                .map_or(30, NonZeroU32::get),
        };

        let defaults = CacheConfig::default();
        let cache = CacheConfig {
            max_entries: settings
                .parsed("CACHE_MAX_ENTRIES")?
                .unwrap_or(defaults.max_entries),
            flush_interval_secs: settings
                .parsed("CACHE_FLUSH_INTERVAL_SECS")?
                .map_or(defaults.flush_interval_secs, NonZeroU64::get),
            actor_flush_interval_ms: settings
                .parsed("ACTOR_FLUSH_INTERVAL_MS")?
                .map_or(defaults.actor_flush_interval_ms, NonZeroU64::get),
        };

        let api_addr = settings.address("API_ADDR", 8080)?;
        let redirect_addr = settings.address("REDIRECT_ADDR", 3000)?;
        let redirect_scheme = match settings.choice("REDIRECT_SCHEME").as_str() {
            "" if redirect_addr.port() == 443 => "https".to_owned(),
            "" => "http".to_owned(),
            scheme => scheme.to_owned(),
        };
        let redirect_base_url = settings.text("REDIRECT_BASE_URL").map_or_else(
            || local_url(&redirect_scheme, redirect_addr),
            |url| url.trim_end_matches('/').to_owned(),
        );

        let cursor_hmac_secret = settings.secret("LYNX_SERVER_SECRET");
        if cursor_hmac_secret.is_none() {
            tracing::warn!(
                "LYNX_SERVER_SECRET is not set. Using a dynamic key generated at runtime. \
                Previous cursors won't work after server restart. \
                For production, set LYNX_SERVER_SECRET in your environment."
            );
        }

        let redirect_status = match settings.parsed::<u16>("REDIRECT_STATUS_CODE")? {
            Some(code) => RedirectMode::try_from(code)
                .map_err(|allowed| anyhow!("REDIRECT_STATUS_CODE: {allowed}"))?,
            None => RedirectMode::default(),
        };

        Ok(Config {
            database,
            api_addr,
            redirect_addr,
            redirect_base_url,
            auth: AuthConfig::read(settings)?,
            cache,
            pagination: PaginationConfig { cursor_hmac_secret },
            analytics: AnalyticsConfig::read(settings)?,
            redirect_status,
        })
    }
}

impl AuthConfig {
    fn read<F: Fn(&str) -> Option<String>>(settings: &Settings<F>) -> anyhow::Result<Self> {
        let disabled = settings.switch("DISABLE_AUTH")?;
        let mode = match settings.choice("AUTH_MODE").as_str() {
            _ if disabled => AuthMode::None,
            "" | "none" => AuthMode::None,
            "oauth" => AuthMode::Oauth,
            "cloudflare" => AuthMode::Cloudflare,
            other => bail!("AUTH_MODE is '{other}'; it can be none, oauth or cloudflare"),
        };
        let (mut oauth, mut cloudflare) = (None, None);
        match mode {
            AuthMode::None => {}
            AuthMode::Oauth => {
                let client_id = settings.required("OAUTH_CLIENT_ID")?;
                oauth = Some(OAuthConfig {
                    issuer_url: settings.required("OAUTH_ISSUER_URL")?,
                    audience: settings
                        .text("OAUTH_AUDIENCE")
                        .unwrap_or_else(|| client_id.clone()),
                    client_id,
                    scopes: settings
                        .text("OAUTH_SCOPES")
                        .unwrap_or_else(|| "openid profile email".to_owned()),
                    redirect_uri: settings.required("OAUTH_REDIRECT_URI")?,
                    jwks_url: settings.text("OAUTH_JWKS_URL"),
                });
            }
            AuthMode::Cloudflare => {
                cloudflare = Some(CloudflareConfig {
                    team_domain: settings.required("CLOUDFLARE_TEAM_DOMAIN")?,
                    audience: settings.required("CLOUDFLARE_AUDIENCE")?,
                });
            }
        }
        Ok(Self {
            mode,
            oauth,
            cloudflare,
        })
    }
}

impl AnalyticsConfig {
    fn read<F: Fn(&str) -> Option<String>>(settings: &Settings<F>) -> anyhow::Result<Self> {
        let defaults = Self::default();
        if !settings.switch("ANALYTICS_ENABLED")? {
            return Ok(defaults);
        }
        let trusted_proxy_mode = match settings.choice("ANALYTICS_TRUSTED_PROXY_MODE").as_str() {
            "" | "none" => TrustedProxyMode::None,
            "standard" => TrustedProxyMode::Standard,
            "cloudflare" => TrustedProxyMode::Cloudflare,
            other => bail!(
                "ANALYTICS_TRUSTED_PROXY_MODE is '{other}'; it can be none, standard or cloudflare"
            ),
        };
        let trusted_proxies = settings
            .choice("ANALYTICS_TRUSTED_PROXIES")
            .split(',')
            .map(str::trim)
            .filter(|range| !range.is_empty())
            .map(|range| {
                range.parse().with_context(|| {
                    format!("ANALYTICS_TRUSTED_PROXIES has '{range}'; write ranges like 10.0.0.0/8")
                })
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            enabled: true,
            geoip_city_db_path: settings.text("ANALYTICS_GEOIP_CITY_DB_PATH"),
            geoip_asn_db_path: settings.text("ANALYTICS_GEOIP_ASN_DB_PATH"),
            ip_anonymization: settings.switch("ANALYTICS_IP_ANONYMIZATION")?,
            trusted_proxy_mode,
            trusted_proxies,
            num_trusted_proxies: settings.parsed("ANALYTICS_NUM_TRUSTED_PROXIES")?,
            flush_interval_secs: settings
                .parsed("ANALYTICS_FLUSH_INTERVAL_SECS")?
                .map_or(defaults.flush_interval_secs, NonZeroU64::get),
        })
    }
}

/// How browser on this machine reaches it.
fn local_url(scheme: &str, addr: SocketAddr) -> String {
    let host = match addr.ip() {
        ip if ip.is_unspecified() => "localhost".to_owned(),
        IpAddr::V6(ip) => format!("[{ip}]"),
        IpAddr::V4(ip) => ip.to_string(),
    };
    match (scheme, addr.port()) {
        ("http", 80) | ("https", 443) => format!("{scheme}://{host}"),
        (_, port) => format!("{scheme}://{host}:{port}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::are_as_documented;

    #[test]
    fn settings_are_as_documented() {
        let database = ("DATABASE_URL", "x");
        let oauth = [
            database,
            ("AUTH_MODE", "oauth"),
            ("OAUTH_ISSUER_URL", "x"),
            ("OAUTH_CLIENT_ID", "x"),
            ("OAUTH_REDIRECT_URI", "x"),
        ];
        let cloudflare = [
            database,
            ("AUTH_MODE", "cloudflare"),
            ("CLOUDFLARE_TEAM_DOMAIN", "x"),
            ("CLOUDFLARE_AUDIENCE", "x"),
            ("ANALYTICS_ENABLED", "true"),
        ];
        are_as_documented(&[&[database], &oauth, &cloudflare], |settings| {
            Ok(format!("{:?}", Config::read(&settings)?))
        });
    }

    fn read(settings: &[(&str, &str)]) -> Config {
        let value = |name: &str| settings.iter().find(|(known, _)| *known == name);
        Config::read(&Settings(|name: &str| match name {
            "DATABASE_URL" => Some("x".to_owned()),
            _ => value(name).map(|(_, value)| (*value).to_owned()),
        }))
        .unwrap()
    }

    #[test]
    fn links_begin_with_the_address_that_answers_them() {
        for (scheme, addr, url) in [
            ("", "[::]:3000", "http://localhost:3000"),
            ("", "0.0.0.0:80", "http://localhost"),
            ("", "[::1]:443", "https://[::1]"),
            ("https", "127.0.0.1:3000", "https://127.0.0.1:3000"),
        ] {
            let config = read(&[("REDIRECT_SCHEME", scheme), ("REDIRECT_ADDR", addr)]);
            assert_eq!(config.redirect_base_url, url);
        }
    }

    #[test]
    fn sign_in_can_be_switched_off() {
        let config = read(&[("AUTH_MODE", "oauth"), ("DISABLE_AUTH", "true")]);
        assert!(matches!(config.auth.mode, AuthMode::None));
    }
}
