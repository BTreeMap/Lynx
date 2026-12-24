//! Signed tokens of identity provider, for both token modes.

use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use jsonwebtoken::{decode, decode_header, DecodingKey, Validation};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use tokio::{sync::Mutex, time::Instant};
use tracing::warn;

use crate::config::{CloudflareConfig, OAuthConfig};

/// Forged key ids cause at most one fetch in this time, and new key may wait this long.
const PAUSE: Duration = Duration::from_secs(30);
/// Withdrawn key stays valid this long at most, unless provider is down. New key does not wait for it.
const RENEW: Duration = Duration::from_secs(3600);

/// Known key never waits: lock on `keys` is held for lookup and swap only, not for fetch.
pub struct TokenValidator {
    issuer: String,
    audience: String,
    /// `None`: issuer says.
    keys_url: Option<String>,
    client: Client,
    keys: RwLock<HashMap<String, Arc<Key>>>,
    /// Held during fetch, so that others who miss a key wait for its result.
    fetched: Mutex<Option<Instant>>,
}

/// Key with what it accepts, built once: not per request.
struct Key {
    key: DecodingKey,
    checks: Validation,
}

impl Key {
    fn new(key: DecodingKey, issuer: &str, audience: &str) -> Self {
        let mut checks = Validation::new_for_family(key.family());
        checks.set_issuer(&[issuer]);
        checks.set_audience(&[audience]);
        // Else claim that is missing passes.
        checks.set_required_spec_claims(&["exp", "iss", "aud"]);
        Self { key, checks }
    }
}

impl TokenValidator {
    pub fn oauth(config: &OAuthConfig) -> Result<Arc<Self>> {
        Self::start(
            &config.issuer_url,
            &config.audience,
            config.jwks_url.clone(),
        )
    }

    pub fn cloudflare(config: &CloudflareConfig) -> Result<Arc<Self>> {
        let team = config.team_domain.trim_end_matches('/');
        let keys_url = format!("{team}/cdn-cgi/access/certs");
        Self::start(team, &config.audience, Some(keys_url))
    }

    /// Does not wait for provider: redirects must work without it.
    fn start(issuer: &str, audience: &str, keys_url: Option<String>) -> Result<Arc<Self>> {
        let client = Client::builder()
            .user_agent(concat!("lynx/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(5))
            .build()
            .context("failed to build HTTP client for token validation")?;
        let validator = Arc::new(Self {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            keys_url,
            client,
            keys: RwLock::default(),
            fetched: Mutex::default(),
        });
        tokio::spawn(Arc::clone(&validator).keep_keys_fresh());
        Ok(validator)
    }

    pub async fn validate(self: &Arc<Self>, token: &str) -> Result<Value> {
        let header = decode_header(token).context("failed to parse token header")?;
        let id = header.kid.context("token header missing 'kid'")?;
        let key = self
            .key(&id)
            .await
            .with_context(|| format!("no key with id {id:?}"))?;
        let token = decode(token, &key.key, &key.checks)
            .context("wrong signature, issuer, audience or expiry")?;
        Ok(token.claims)
    }

    async fn key(self: &Arc<Self>, id: &str) -> Option<Arc<Key>> {
        let known = || self.keys.read().unwrap().get(id).cloned();
        if let Some(key) = known() {
            return Some(key);
        }
        // Provider may have new one. Task: client that leaves must not cancel fetch for all.
        let _ = tokio::spawn(Arc::clone(self).refresh(PAUSE)).await;
        known()
    }

    async fn keep_keys_fresh(self: Arc<Self>) {
        loop {
            let fetched = Arc::clone(&self).refresh(Duration::ZERO).await;
            tokio::time::sleep(if fetched { RENEW } else { PAUSE }).await;
        }
    }

    /// Unless last one began less than `pause` ago. Old keys stay if it fails.
    async fn refresh(self: Arc<Self>, pause: Duration) -> bool {
        let mut last = self.fetched.lock().await;
        if last.is_some_and(|at| at.elapsed() < pause) {
            return false;
        }
        *last = Some(Instant::now());
        let fetched = self.fetch_keys().await;
        if let Err(error) = &fetched {
            warn!("Could not fetch keys of identity provider: {error:#}");
        }
        fetched.is_ok()
    }

    async fn fetch_keys(&self) -> Result<()> {
        let url = match &self.keys_url {
            Some(url) => url.clone(),
            None => discover_keys_url(&self.client, &self.issuer).await?,
        };
        let set: KeySet = get(&self.client, &url).await?;
        let mut keys = HashMap::new();
        for key in set.keys {
            let Some(id) = key.kid else {
                warn!("Skipping key without 'kid'");
                continue;
            };
            let (Some(n), Some(e), "RSA") = (&key.n, &key.e, key.kty.as_str()) else {
                warn!("Skipping key '{id}' of type '{}'", key.kty);
                continue;
            };
            match DecodingKey::from_rsa_components(n, e) {
                Ok(key) => {
                    let key = Key::new(key, &self.issuer, &self.audience);
                    keys.insert(id, Arc::new(key));
                }
                Err(error) => warn!("Skipping key '{id}': {error}"),
            }
        }
        if keys.is_empty() {
            bail!("{url} has no usable key");
        }
        *self.keys.write().unwrap() = keys;
        Ok(())
    }
}

async fn get<T: serde::de::DeserializeOwned>(client: &Client, url: &str) -> Result<T> {
    let answer = async {
        let response = client.get(url).send().await?.error_for_status()?;
        response.json().await
    };
    answer.await.with_context(|| format!("cannot read {url}"))
}

async fn discover_keys_url(client: &Client, issuer: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Metadata {
        jwks_uri: String,
    }
    let issuer = issuer.trim_end_matches('/');
    let url = format!("{issuer}/.well-known/openid-configuration");
    Ok(get::<Metadata>(client, &url).await?.jwks_uri)
}

#[derive(Deserialize)]
struct KeySet {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    #[serde(default)]
    kty: String,
    n: Option<String>,
    e: Option<String>,
}
