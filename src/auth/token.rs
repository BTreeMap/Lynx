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

/// Known key never waits: lock on `keys` is held for lookup and swap only, not for fetch.
pub struct TokenValidator {
    issuer: String,
    audience: String,
    /// `None`: issuer says.
    keys_url: Option<String>,
    client: Client,
    keys: RwLock<HashMap<String, Arc<DecodingKey>>>,
    /// Held during fetch, so that others who miss a key wait for its result.
    fetched: Mutex<Option<Instant>>,
}

impl TokenValidator {
    pub fn oauth(config: &OAuthConfig) -> Result<Arc<Self>> {
        let lifetime = config.jwks_cache_ttl_secs;
        Self::start(
            &config.issuer_url,
            &config.audience,
            config.jwks_url.clone(),
            lifetime,
        )
    }

    pub fn cloudflare(config: &CloudflareConfig) -> Result<Arc<Self>> {
        let team = config.team_domain.trim_end_matches('/');
        let keys_url = format!("{team}/cdn-cgi/access/certs");
        let lifetime = config.certs_cache_ttl_secs;
        Self::start(team, &config.audience, Some(keys_url), lifetime)
    }

    /// Does not wait for provider: redirects must work without it.
    fn start(
        issuer: &str,
        audience: &str,
        keys_url: Option<String>,
        lifetime: u64,
    ) -> Result<Arc<Self>> {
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
        let lifetime = Duration::from_secs(lifetime.max(60));
        tokio::spawn(Arc::clone(&validator).keep_keys_fresh(lifetime));
        Ok(validator)
    }

    pub async fn validate(self: &Arc<Self>, token: &str) -> Result<Value> {
        let header = decode_header(token).context("failed to parse token header")?;
        let id = header.kid.context("token header missing 'kid'")?;
        let key = self
            .key(&id)
            .await
            .with_context(|| format!("no key with id {id:?}"))?;

        let mut checks = Validation::new(header.alg);
        checks.set_issuer(&[&self.issuer]);
        checks.set_audience(&[&self.audience]);
        // Else claim that is missing passes.
        checks.set_required_spec_claims(&["exp", "iss", "aud"]);

        let token =
            decode(token, &key, &checks).context("wrong signature, issuer, audience or expiry")?;
        Ok(token.claims)
    }

    async fn key(self: &Arc<Self>, id: &str) -> Option<Arc<DecodingKey>> {
        let known = || self.keys.read().unwrap().get(id).cloned();
        if let Some(key) = known() {
            return Some(key);
        }
        // Provider may have new one. Task: client that leaves must not cancel fetch for all.
        let _ = tokio::spawn(Arc::clone(self).refresh(PAUSE)).await;
        known()
    }

    /// Withdrawn key is gone after `lifetime`.
    async fn keep_keys_fresh(self: Arc<Self>, lifetime: Duration) {
        loop {
            let fetched = Arc::clone(&self).refresh(Duration::ZERO).await;
            tokio::time::sleep(if fetched { lifetime } else { PAUSE }).await;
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
                Ok(key) => _ = keys.insert(id, Arc::new(key)),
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
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kid: Option<String>,
    #[serde(default)]
    kty: String,
    n: Option<String>,
    e: Option<String>,
}
