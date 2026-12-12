//! Polestar adapter: forever-db releases and the Polestar item database,
//! both read from GitHub.

mod forever_db;
mod forever_db_dto;
mod github;
mod item_db;
mod item_db_parse;

pub use item_db_parse::parse_item_db;

use std::time::Duration;

use url::Url;
use wowbot_ingest_core::error::SourceError;

use crate::github::GitHub;

/// Where and how to reach Polestar on GitHub.
#[derive(Debug, Clone)]
pub struct PolestarConfig {
    /// GitHub REST API base, e.g. `https://api.github.com`.
    pub api_base: Url,
    /// Raw file base, e.g. `https://raw.githubusercontent.com`.
    pub raw_base: Url,
    /// Repository, e.g. `fitzforge/polestar`.
    pub repo: String,
    /// Optional token, sent only to `api_base`.
    pub token: Option<String>,
    /// User-Agent header.
    pub user_agent: String,
    /// First retry delay; doubles per attempt.
    pub retry_delay: Duration,
}

/// Polestar's data on GitHub.
#[derive(Debug, Clone)]
pub struct Polestar {
    gh: GitHub,
    api_base: Url,
    raw_base: Url,
    repo: String,
}

impl Polestar {
    /// Builds the HTTP client.
    ///
    /// # Errors
    /// [`SourceError::Http`] if the client cannot be built.
    pub fn new(cfg: PolestarConfig) -> Result<Self, SourceError> {
        Ok(Self {
            gh: GitHub::new(&cfg)?,
            api_base: cfg.api_base,
            raw_base: cfg.raw_base,
            repo: cfg.repo,
        })
    }

    fn api(&self, path: &str) -> Result<Url, SourceError> {
        join(&self.api_base, &format!("repos/{}/{path}", self.repo))
    }

    fn raw(&self, path: &str) -> Result<Url, SourceError> {
        join(&self.raw_base, &format!("{}/{path}", self.repo))
    }
}

fn join(base: &Url, path: &str) -> Result<Url, SourceError> {
    let mut b = base.clone();
    if !b.path().ends_with('/') {
        b.set_path(&format!("{}/", b.path()));
    }
    b.join(path).map_err(|e| SourceError::Http {
        url: format!("{base}{path}"),
        message: e.to_string(),
    })
}
