//! Same file in Lynx and Serval. Signed tokens of an identity provider.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use jsonwebtoken::{DecodingKey, Validation};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;
use tokio::time::Instant;
use tracing::warn;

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
        // Else claim that is missing passes. `sub` as well: without it token names nobody.
        checks.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        Self { key, checks }
    }
}

impl TokenValidator {
    /// Does not wait for provider: public side must work without it.
    pub fn start(issuer: &str, audience: &str, keys_url: Option<String>) -> Result<Arc<Self>> {
        let client = Client::builder()
            .user_agent(concat!(
                env!("CARGO_PKG_NAME"),
                "/",
                env!("CARGO_PKG_VERSION")
            ))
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

    /// Issuer and keys follow from domain of team.
    pub fn cloudflare(team_domain: &str, audience: &str) -> Result<Arc<Self>> {
        let team = team_domain.trim_end_matches('/');
        Self::start(team, audience, Some(format!("{team}/cdn-cgi/access/certs")))
    }

    /// `C`: claims that app reads.
    pub async fn validate<C: serde::de::DeserializeOwned>(
        self: &Arc<Self>,
        token: &str,
    ) -> Result<C> {
        let header = jsonwebtoken::decode_header(token).context("not a signed token")?;
        let id = header.kid.context("token names no key")?;
        let key = self.key(&id).await;
        let key = key.with_context(|| format!("no key with id {id:?}"))?;
        Ok(jsonwebtoken::decode(token, &key.key, &key.checks)?.claims)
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
            // RSA only. Symmetric key in a public set would let everyone sign.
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
        anyhow::ensure!(!keys.is_empty(), "{url} has no usable key");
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Provider that answers with each of `sets` in turn, and hangs up after last one.
    async fn provider(sets: Vec<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for keys in sets {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = stream.read(&mut [0; 4096]).await.unwrap();
                let body = format!(r#"{{"keys":[{keys}]}}"#);
                let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length:";
                let answer = format!("{head} {}\r\n\r\n{body}", body.len());
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        format!("http://{address}")
    }

    fn rsa(id: &str) -> String {
        let n = "w".repeat(342);
        format!(r#"{{"kid":"{id}","kty":"RSA","n":"{n}","e":"AQAB"}}"#)
    }

    /// Waits until these are the keys, then an hour goes by.
    async fn has(validator: &TokenValidator, expected: &[&str]) {
        let known = || {
            let mut ids: Vec<_> = validator.keys.read().unwrap().keys().cloned().collect();
            ids.sort();
            ids
        };
        while known() != expected {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        tokio::time::pause();
        tokio::time::advance(RENEW).await;
        tokio::time::resume();
    }

    #[tokio::test]
    async fn a_withdrawn_key_is_forgotten_within_the_hour() {
        let sets = vec![rsa("a"), [rsa("a"), rsa("b")].join(","), rsa("b")];
        let validator = TokenValidator::start("issuer", "audience", Some(provider(sets).await));
        let validator = validator.unwrap();
        has(&validator, &["a"]).await;
        has(&validator, &["a", "b"]).await;
        has(&validator, &["b"]).await;
    }

    #[tokio::test]
    async fn only_rsa_keys_count_and_a_set_without_one_changes_nothing() {
        let others = [
            r#"{"kid":"secret","kty":"oct","k":"c2VjcmV0"}"#,
            r#"{"kid":"curve","kty":"EC","crv":"P-256","x":"eA","y":"eQ"}"#,
            r#"{"kty":"RSA","n":"nameless","e":"AQAB"}"#,
            r#"{"kid":"broken","kty":"RSA","n":"!","e":"AQAB"}"#,
        ];
        let others = others.join(",");
        let sets = vec![format!("{others},{}", rsa("a")), others];
        let validator = TokenValidator::start("issuer", "audience", Some(provider(sets).await));
        let validator = validator.unwrap();
        has(&validator, &["a"]).await;
        // Set without a key is no answer, and then provider is gone.
        for _ in 0..2 {
            assert!(!Arc::clone(&validator).refresh(Duration::ZERO).await);
            assert!(validator.keys.read().unwrap().contains_key("a"));
        }
    }
}
