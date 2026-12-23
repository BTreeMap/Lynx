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

pub struct TokenValidator {
    issuer: String,
    audience: String,
    keys_url: String,
    client: Client,
    keys: RwLock<HashMap<String, Arc<DecodingKey>>>,
    /// Held during fetch: others wait for its result.
    fetched: Mutex<Option<Instant>>,
}

impl TokenValidator {
    pub async fn oauth(config: &OAuthConfig) -> Result<Arc<Self>> {
        let client = client()?;
        let keys_url = match &config.jwks_url {
            Some(url) => url.clone(),
            None => discover_keys_url(&client, &config.issuer_url).await?,
        };
        let validator = Self::new(&config.issuer_url, &config.audience, keys_url, client);
        validator.fetch_keys().await?;
        validator.keep_keys_fresh(config.jwks_cache_ttl_secs.max(60));
        Ok(validator)
    }

    pub async fn cloudflare(config: &CloudflareConfig) -> Result<Arc<Self>> {
        let team = config.team_domain.trim_end_matches('/');
        let keys_url = format!("{team}/cdn-cgi/access/certs");
        let validator = Self::new(team, &config.audience, keys_url, client()?);
        validator.refresh().await;
        validator.keep_keys_fresh(config.certs_cache_ttl_secs.max(3600));
        Ok(validator)
    }

    fn new(issuer: &str, audience: &str, keys_url: String, client: Client) -> Arc<Self> {
        Arc::new(Self {
            issuer: issuer.to_owned(),
            audience: audience.to_owned(),
            keys_url,
            client,
            keys: RwLock::default(),
            fetched: Mutex::default(),
        })
    }

    pub async fn validate(&self, token: &str) -> Result<Value> {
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

    async fn key(&self, id: &str) -> Option<Arc<DecodingKey>> {
        let known = || self.keys.read().unwrap().get(id).cloned();
        if let Some(key) = known() {
            return Some(key);
        }
        // Provider may have new one.
        self.refresh().await;
        known()
    }

    async fn refresh(&self) {
        let mut fetched = self.fetched.lock().await;
        if fetched.is_none_or(|at| at.elapsed() >= PAUSE) {
            *fetched = Some(Instant::now());
            self.fetch_or_keep_keys().await;
        }
    }

    /// No request waits for it, and key that provider withdrew is gone after `lifetime`.
    fn keep_keys_fresh(self: &Arc<Self>, lifetime: u64) {
        let this = Arc::clone(self);
        let lifetime = Duration::from_secs(lifetime);
        tokio::spawn(async move {
            let mut wait = lifetime;
            loop {
                tokio::time::sleep(wait).await;
                let fetched = this.fetch_or_keep_keys().await;
                wait = if fetched { lifetime } else { PAUSE };
            }
        });
    }

    async fn fetch_or_keep_keys(&self) -> bool {
        let fetched = self.fetch_keys().await;
        if let Err(error) = &fetched {
            warn!("Could not fetch keys of identity provider: {error:#}");
        }
        fetched.is_ok()
    }

    async fn fetch_keys(&self) -> Result<()> {
        let set: KeySet = get(&self.client, &self.keys_url).await?;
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
            bail!("{} has no usable key", self.keys_url);
        }
        *self.keys.write().unwrap() = keys;
        Ok(())
    }
}

fn client() -> Result<Client> {
    Client::builder()
        .user_agent(concat!("lynx/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .build()
        .context("failed to build HTTP client for token validation")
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
