//! Sends ingest failure alerts to a Discord webhook.

use std::time::Duration;

use reqwest::Client;
use url::Url;
use wowbot_ingest_core::error::AlertError;
use wowbot_ingest_core::ports::{Alert, Alerter};

/// Discord's message length limit, in characters.
const LIMIT: usize = 2_000;

/// A Discord webhook. The URL is a secret and is never logged.
#[derive(Clone)]
pub struct DiscordWebhook {
    client: Client,
    url: Url,
}

impl std::fmt::Debug for DiscordWebhook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscordWebhook").finish_non_exhaustive()
    }
}

/// Cuts to `LIMIT` characters, ending in `…` when cut.
fn truncate(text: &str) -> String {
    if text.chars().count() <= LIMIT {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(LIMIT - 1).collect();
    out.push('…');
    out
}

impl DiscordWebhook {
    /// Builds the client (one attempt per alert, 10 s timeout).
    ///
    /// # Errors
    /// [`AlertError`] if the client cannot be built.
    pub fn new(url: Url, user_agent: &str) -> Result<Self, AlertError> {
        let client = Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| AlertError(e.to_string()))?;
        Ok(Self { client, url })
    }
}

impl Alerter for DiscordWebhook {
    async fn alert(&self, a: &Alert) -> Result<(), AlertError> {
        let content = truncate(&format!("**{}**\n{}", a.title, a.body));
        let body = serde_json::json!({ "content": content, "allowed_mentions": { "parse": [] } });
        let resp = self
            .client
            .post(self.url.clone())
            .json(&body)
            .send()
            .await
            .map_err(|e| AlertError(e.without_url().to_string()))?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(AlertError(format!(
                "webhook returned HTTP {}",
                resp.status().as_u16()
            )))
        }
    }
}
