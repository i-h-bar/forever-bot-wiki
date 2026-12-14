//! pfQuest adapter: Classic Era drop tables from pfQuest's database, read at
//! a pinned commit, as a fallback for drops forever-db lacks.
//!
//! pfQuest (`shagu/pfQuest`, MIT) is no longer updated; a maintained,
//! Forever-specific source would be better (issue #3).

pub mod loot;
pub mod lua;

use std::time::Duration;

use reqwest::{Client, Response};
use url::Url;
use wowbot_ingest_core::error::SourceError;
use wowbot_ingest_core::ports::LootSource;
use wowbot_ingest_core::records::LootData;

/// The pfQuest commit read (2025-08-25, the latest at the time of writing).
/// Pinned so the data only changes with a reviewed code change.
pub const COMMIT: &str = "104f35678ca39ab1fb78b655f815cc7016f5e0c8";

const REPO: &str = "shagu/pfQuest";
const ATTEMPTS: u32 = 3;

/// Where and how to reach pfQuest's files.
#[derive(Debug, Clone)]
pub struct PfQuestConfig {
    /// Raw file base, e.g. `https://raw.githubusercontent.com`.
    pub raw_base: Url,
    /// User-Agent header.
    pub user_agent: String,
    /// First retry delay; doubles per attempt.
    pub retry_delay: Duration,
}

/// pfQuest's database on GitHub.
#[derive(Debug, Clone)]
pub struct PfQuest {
    client: Client,
    raw_base: Url,
    retry_delay: Duration,
}

fn http_err(url: &Url, e: &impl std::fmt::Display) -> SourceError {
    SourceError::Http {
        url: url.to_string(),
        message: e.to_string(),
    }
}

/// A request error as its cause chain, without the URL inside reqwest's message.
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

impl PfQuest {
    /// Builds the HTTP client.
    ///
    /// # Errors
    /// [`SourceError::Http`] if the client cannot be built.
    pub fn new(cfg: PfQuestConfig) -> Result<Self, SourceError> {
        let client = Client::builder()
            .user_agent(cfg.user_agent)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| http_err(&cfg.raw_base, &e))?;
        Ok(Self {
            client,
            raw_base: cfg.raw_base,
            retry_delay: cfg.retry_delay,
        })
    }

    async fn send(&self, url: &Url) -> Result<Response, SourceError> {
        let mut delay = self.retry_delay;
        let mut attempt = 1;
        loop {
            let result = self.client.get(url.clone()).send().await;
            let retryable = match &result {
                Ok(r) => r.status().is_server_error(),
                Err(e) => e.is_connect() || e.is_timeout(),
            };
            if !retryable || attempt >= ATTEMPTS {
                let resp = result.map_err(|e| request_err(url, e))?;
                let status = resp.status();
                return if status.is_success() {
                    Ok(resp)
                } else {
                    Err(SourceError::Status {
                        url: url.to_string(),
                        status: status.as_u16(),
                    })
                };
            }
            tracing::warn!(%url, attempt, "request failed; retrying");
            tokio::time::sleep(delay).await;
            delay *= 2;
            attempt += 1;
        }
    }

    /// One `db/<file>` at [`COMMIT`], parsed.
    async fn file(&self, file: &str) -> Result<lua::Value, SourceError> {
        let url = self
            .raw_base
            .join(&format!("{REPO}/{COMMIT}/db/{file}"))
            .map_err(|e| http_err(&self.raw_base, &e))?;
        let text = self
            .send(&url)
            .await?
            .text()
            .await
            .map_err(|e| request_err(&url, e))?;
        lua::parse_assignment(&text).map_err(|message| SourceError::Parse {
            what: file.to_owned(),
            line: None,
            message,
        })
    }
}

impl LootSource for PfQuest {
    async fn load(&self) -> Result<LootData, SourceError> {
        let items = self.file("items.lua").await?;
        let refloot = self.file("refloot.lua").await?;
        let sources = loot::drops(&items, &refloot).map_err(|message| SourceError::Parse {
            what: "pfQuest loot".to_owned(),
            line: None,
            message,
        })?;
        Ok(LootData {
            origin: format!("pfQuest@{}", COMMIT.get(..7).unwrap_or(COMMIT)),
            sources,
        })
    }
}
