//! wago.tools adapter: Blizzard client tables (DB2 exported as CSV).

mod client;
mod tables;

use std::time::Duration;

use url::Url;

pub use client::Wago;

/// Where and how to reach wago.tools.
#[derive(Debug, Clone)]
pub struct WagoConfig {
    /// Base URL, e.g. `https://wago.tools`.
    pub base: Url,
    /// User-Agent header.
    pub user_agent: String,
    /// First retry delay; doubles per attempt.
    pub retry_delay: Duration,
}
