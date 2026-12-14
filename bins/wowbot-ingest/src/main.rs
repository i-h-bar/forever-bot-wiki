//! `wowbot-ingest`: pulls WoW Forever data from Polestar and wago.tools,
//! validates it and gracefully upserts it into Postgres. Exits 0 when the
//! catalog is current (unchanged or applied), 1 on any failure.

mod config;

use std::process::ExitCode;
use std::time::Duration;

use tracing_subscriber::EnvFilter;
use wowbot_adapter_alert_webhook::DiscordWebhook;
use wowbot_adapter_pfquest::{PfQuest, PfQuestConfig};
use wowbot_adapter_polestar::{Polestar, PolestarConfig};
use wowbot_adapter_postgres::PgCatalog;
use wowbot_adapter_wago::{Wago, WagoConfig};
use wowbot_ingest_core::run::{Ingest, RunOptions, RunOutcome};

use crate::config::Config;

const USER_AGENT: &str = concat!("wowbot-ingest/", env!("CARGO_PKG_VERSION"));
const RETRY_DELAY: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    std::panic::set_hook(Box::new(|info| tracing::error!(panic = %info, "panicked")));

    let config = match Config::from_env(|k| std::env::var(k).ok()) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "invalid configuration");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "cannot start the async runtime");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "ingest failed");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: Config) -> Result<(), String> {
    let polestar = Polestar::new(PolestarConfig {
        api_base: config.github_api_url.clone(),
        raw_base: config.github_raw_url.clone(),
        repo: config.polestar_repo.clone(),
        token: config.github_token.clone(),
        user_agent: USER_AGENT.to_owned(),
        retry_delay: RETRY_DELAY,
    })
    .map_err(|e| e.to_string())?;
    let wago = Wago::new(WagoConfig {
        base: config.wago_url.clone(),
        user_agent: USER_AGENT.to_owned(),
        retry_delay: RETRY_DELAY,
    })
    .map_err(|e| e.to_string())?;
    let pfquest = PfQuest::new(PfQuestConfig {
        raw_base: config.github_raw_url.clone(),
        user_agent: USER_AGENT.to_owned(),
        retry_delay: RETRY_DELAY,
    })
    .map_err(|e| e.to_string())?;
    let alerter = config
        .alert_webhook_url
        .clone()
        .map(|u| DiscordWebhook::new(u, USER_AGENT))
        .transpose()
        .map_err(|e| e.to_string())?;
    let catalog = PgCatalog::connect(&config.database_url)
        .await
        .map_err(|e| e.to_string())?;
    catalog.migrate().await.map_err(|e| e.to_string())?;

    let ingest = Ingest {
        forever_db: polestar.clone(),
        item_db: polestar,
        client: wago,
        loot: pfquest,
        writer: catalog,
        alerter,
    };
    let opts = RunOptions {
        force: config.force,
        skip_count_check: config.skip_count_check,
    };
    match ingest.run(opts).await.map_err(|e| e.to_string())? {
        RunOutcome::Unchanged(v) => {
            tracing::info!(forever_db = %v.forever_db.0, item_db = %v.item_db.0, outcome = "Unchanged", "catalog is current");
        }
        RunOutcome::Applied(summary) => {
            for (table, t) in &summary.tables {
                tracing::info!(
                    table,
                    inserted = t.inserted,
                    changed = t.changed,
                    removed = t.removed,
                    restored = t.restored,
                    "table changes"
                );
            }
            tracing::info!(
                run_id = summary.run_id,
                outcome = "Applied",
                "catalog applied"
            );
        }
    }
    Ok(())
}
