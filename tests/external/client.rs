use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{redirect::Policy, Client, Response, StatusCode};
use serde::{
    de::{DeserializeOwned, IgnoredAny},
    Deserialize,
};
use serde_json::json;
use std::time::Duration;

use super::config::{Endpoint, ExternalConfig};

#[derive(Clone)]
pub struct ExternalService {
    api: Endpoint,
    redirect: Endpoint,
    client: Client,
}

#[derive(Debug, Deserialize)]
pub struct HealthResponse {
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct AuthModeResponse {
    pub mode: String,
}

#[derive(Debug, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
}

impl ExternalService {
    pub fn new(config: &ExternalConfig) -> Result<Self> {
        let client = Client::builder()
            // Test checks redirect itself, must not follow it out of here.
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(config.request_timeout)
            // One live request per worker: pool that evicts would be measured too.
            .pool_max_idle_per_host(usize::MAX)
            .build()
            .context("build external test HTTP client")?;

        Ok(Self {
            api: config.api.clone(),
            redirect: config.redirect.clone(),
            client,
        })
    }

    pub fn api_base(&self) -> &str {
        self.api.as_str()
    }

    pub fn redirect_base(&self) -> &str {
        self.redirect.as_str()
    }

    pub async fn health(&self) -> Result<HealthResponse> {
        let response = self.client.get(self.api_url("api/health")?).send().await?;
        decode_expected(response, StatusCode::OK, "GET /api/health").await
    }

    pub async fn auth_mode(&self) -> Result<AuthModeResponse> {
        let response = self
            .client
            .get(self.api_url("api/auth/mode")?)
            .send()
            .await?;
        decode_expected(response, StatusCode::OK, "GET /api/auth/mode").await
    }

    pub async fn wait_until_ready(&self, timeout: Duration) -> Result<()> {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut last_error = None;

        while tokio::time::Instant::now() < deadline {
            match self.health().await {
                Ok(health) if health.message == "OK" => return Ok(()),
                Ok(health) => {
                    last_error = Some(format!("unexpected health message {:?}", health.message));
                }
                Err(error) => last_error = Some(format!("{error:#}")),
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }

        bail!(
            "service did not become ready within {:?}: {}",
            timeout,
            last_error.unwrap_or_else(|| "no health response".to_owned())
        )
    }

    pub async fn create(&self, original_url: &str, custom_code: &str) -> Result<()> {
        let response = self
            .client
            .post(self.api_url("api/urls")?)
            .json(&json!({ "url": original_url, "custom_code": custom_code }))
            .send()
            .await?;
        decode_expected::<IgnoredAny>(response, StatusCode::CREATED, "POST /api/urls")
            .await
            .map(drop)
    }

    pub async fn reactivate(&self, code: &str) -> Result<()> {
        let response = self
            .client
            .put(self.api_code_action_url("api/urls", code, "reactivate")?)
            .send()
            .await?;
        let operation = "PUT /api/urls/{code}/reactivate";
        decode_expected::<IgnoredAny>(response, StatusCode::OK, operation)
            .await
            .map(drop)
    }

    pub async fn redirect_status(&self, code: &str) -> Result<StatusCode> {
        let response = self.client.get(self.redirect_url(code)?).send().await?;
        Ok(response.status())
    }

    pub async fn url_status_for_traffic(&self, code: &str) -> Result<StatusCode> {
        Ok(self
            .client
            .get(self.api_code_url("api/urls", code)?)
            .send()
            .await?
            .status())
    }

    pub async fn list_status_for_traffic(&self) -> Result<StatusCode> {
        Ok(self
            .client
            .get(self.api_url("api/urls?limit=50")?)
            .send()
            .await?
            .status())
    }

    pub async fn health_status_for_traffic(&self) -> Result<StatusCode> {
        Ok(self
            .client
            .get(self.api_url("api/health")?)
            .send()
            .await?
            .status())
    }

    pub async fn create_status_for_traffic(&self, sequence: u64) -> Result<StatusCode> {
        Ok(self
            .client
            .post(self.api_url("api/urls")?)
            .json(&json!({ "url": format!("https://example.com/native-load/{sequence}") }))
            .send()
            .await?
            .status())
    }

    pub async fn deactivate_status_for_traffic(&self, code: &str) -> Result<StatusCode> {
        Ok(self
            .client
            .put(self.api_code_action_url("api/urls", code, "deactivate")?)
            .send()
            .await?
            .status())
    }

    pub async fn analytics_status_for_traffic(&self, code: &str) -> Result<StatusCode> {
        Ok(self
            .client
            .get(self.api_code_url("api/analytics", code)?)
            .send()
            .await?
            .status())
    }

    fn api_url(&self, path: &str) -> Result<reqwest::Url> {
        self.api.url(path)
    }

    fn api_code_url(&self, collection: &str, code: &str) -> Result<reqwest::Url> {
        self.api.url(&format!("{collection}/{}", encode_code(code)))
    }

    fn api_code_action_url(
        &self,
        collection: &str,
        code: &str,
        action: &str,
    ) -> Result<reqwest::Url> {
        self.api
            .url(&format!("{collection}/{}/{action}", encode_code(code)))
    }

    fn redirect_url(&self, code: &str) -> Result<reqwest::Url> {
        // Redirect port takes code raw, API paths take it base64url.
        self.redirect.url(code)
    }
}

fn encode_code(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(code)
}

async fn decode_expected<T: DeserializeOwned>(
    response: Response,
    expected: StatusCode,
    operation: &str,
) -> Result<T> {
    let status = response.status();
    let body = response.text().await.context("read HTTP response body")?;
    if status != expected {
        let detail = serde_json::from_str::<ErrorResponse>(&body)
            .map(|error| error.error)
            .unwrap_or(body);
        bail!("{operation} returned {status}, expected {expected}: {detail}");
    }
    serde_json::from_str(&body).with_context(|| format!("decode {operation} success response"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> ExternalConfig {
        ExternalConfig {
            api: Endpoint::parse("http://api.test", "TEST_API_URL").unwrap(),
            redirect: Endpoint::parse("http://redirect.test", "TEST_REDIRECT_URL").unwrap(),
            request_timeout: Duration::from_secs(1),
            readiness_timeout: Duration::from_secs(1),
        }
    }

    #[test]
    fn redirect_url_uses_the_raw_short_code() {
        let service = ExternalService::new(&test_config()).unwrap();

        assert_eq!(
            service.redirect_url("redirect-code").unwrap().as_str(),
            "http://redirect.test/redirect-code"
        );
    }
}
