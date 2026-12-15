//! Keeps the searchable names up to date.

use std::sync::Arc;
use std::time::Duration;

use crate::{App, Catalog, Names};

/// How often names are read again.
pub const REFRESH: Duration = Duration::from_secs(600);
/// How soon to try again when there were none, or reading them failed.
pub const RETRY: Duration = Duration::from_secs(60);

/// Loads the names now and then again every [`REFRESH`]. Never returns.
pub async fn keep_names_fresh<C: Catalog + Names + 'static>(app: Arc<App<C>>) {
    loop {
        let wait = match app.reload_names().await {
            Ok(0) => {
                tracing::warn!("no names to search yet");
                RETRY
            }
            Ok(names) => {
                tracing::info!(names, "names loaded");
                REFRESH
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not load names");
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}
