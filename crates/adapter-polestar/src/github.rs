//! A polite, retrying HTTP client for GitHub.

use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::{Client, Response, StatusCode};
use serde::de::DeserializeOwned;
use url::Url;
use wowbot_ingest_core::error::SourceError;

use crate::PolestarConfig;

const ATTEMPTS: u32 = 3;

#[derive(Debug, Clone)]
pub struct GitHub {
    client: Client,
    api_base: Url,
    auth: Option<HeaderValue>,
    retry_delay: Duration,
}

fn http_err(url: &Url, e: &impl std::fmt::Display) -> SourceError {
    SourceError::Http {
        url: url.to_string(),
        message: e.to_string(),
    }
}

/// A request error as its cause chain, without any URL: redirect targets are
/// signed and change every run, which would make every failure look new.
fn request_err(url: &Url, e: reqwest::Error) -> SourceError {
    let e = e.without_url();
    let mut message = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(cause) = source {
        message.push_str(": ");
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    SourceError::Http {
        url: url.to_string(),
        message,
    }
}

impl GitHub {
    pub fn new(cfg: &PolestarConfig) -> Result<Self, SourceError> {
        let client = Client::builder()
            .user_agent(cfg.user_agent.clone())
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| http_err(&cfg.api_base, &e))?;
        let auth = cfg
            .token
            .as_ref()
            .map(|t| {
                let mut v = HeaderValue::from_str(&format!("Bearer {t}"))
                    .map_err(|e| http_err(&cfg.api_base, &e))?;
                v.set_sensitive(true);
                Ok(v)
            })
            .transpose()?;
        Ok(Self {
            client,
            api_base: cfg.api_base.clone(),
            auth,
            retry_delay: cfg.retry_delay,
        })
    }

    async fn send(&self, url: &Url) -> Result<Response, SourceError> {
        let mut delay = self.retry_delay;
        let mut attempt = 1;
        loop {
            let mut req = self.client.get(url.clone());
            if let Some(auth) = self
                .auth
                .as_ref()
                .filter(|_| url.as_str().starts_with(self.api_base.as_str()))
            {
                req = req.header(AUTHORIZATION, auth.clone());
            }
            let result = req.send().await;
            let retryable = match &result {
                Ok(r) => r.status().is_server_error(),
                Err(e) => e.is_connect() || e.is_timeout(),
            };
            if !retryable || attempt >= ATTEMPTS {
                let resp = result.map_err(|e| request_err(url, e))?;
                return check(url, resp);
            }
            tracing::warn!(%url, attempt, "request failed; retrying");
            tokio::time::sleep(delay).await;
            delay *= 2;
            attempt += 1;
        }
    }

    pub async fn get_json<T: DeserializeOwned>(&self, url: &Url) -> Result<T, SourceError> {
        let bytes = self.get_bytes(url).await?;
        serde_json::from_slice(&bytes).map_err(|e| SourceError::Parse {
            what: url.to_string(),
            line: None,
            message: e.to_string(),
        })
    }

    pub async fn get_bytes(&self, url: &Url) -> Result<Vec<u8>, SourceError> {
        let resp = self.send(url).await?;
        let bytes = resp.bytes().await.map_err(|e| request_err(url, e))?;
        Ok(bytes.to_vec())
    }
}

fn check(url: &Url, resp: Response) -> Result<Response, SourceError> {
    let status = resp.status();
    if status == StatusCode::OK || status.is_success() {
        Ok(resp)
    } else {
        Err(SourceError::Status {
            url: url.to_string(),
            status: status.as_u16(),
        })
    }
}
