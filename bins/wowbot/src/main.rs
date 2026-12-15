//! The Discord bot: expands WoW Forever Wowhead links into views.

mod config;
mod probes;

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tracing_subscriber::EnvFilter;
use wowbot_adapter_discord::{Health, run};
use wowbot_adapter_postgres::PgReader;
use wowbot_app::{App, keep_names_fresh};
use wowbot_domain::{BracketNameExtractor, WowheadLinkExtractor};

use config::Config;
use probes::ReadyCheck;

/// How long readiness waits for the database to answer.
const PING_TIMEOUT: Duration = Duration::from_secs(1);

fn main() -> ExitCode {
    // Local runs read `.env`; variables already set in the environment win.
    // Loaded before tracing so `RUST_LOG` in `.env` applies, and before any thread starts.
    let dotenv = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    std::panic::set_hook(Box::new(|info| tracing::error!(panic = %info, "panicked")));
    // The workspace enables more than one rustls backend; pick aws-lc-rs explicitly.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    match dotenv {
        Ok(path) => tracing::info!(path = %path.display(), "loaded .env"),
        Err(e) if e.not_found() => {}
        // The error text can quote the offending line, which may hold a secret.
        Err(_) => tracing::warn!("ignoring unreadable .env"),
    }

    let config = match Config::from_env() {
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
            tracing::error!(error = %e, "could not start the runtime");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(serve(config))
}

async fn serve(config: Config) -> ExitCode {
    let reader = match PgReader::connect(&config.database_url).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "database unreachable");
            return ExitCode::FAILURE;
        }
    };
    let app = Arc::new(App::new(
        reader,
        vec![
            Box::new(WowheadLinkExtractor),
            Box::new(BracketNameExtractor),
        ],
    ));
    let health = Arc::new(Health::default());

    let listener = match tokio::net::TcpListener::bind(config.probe_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, addr = %config.probe_addr, "could not bind the probe address");
            return ExitCode::FAILURE;
        }
    };
    let ready: ReadyCheck = {
        let (app, health) = (Arc::clone(&app), Arc::clone(&health));
        Arc::new(move || {
            let (app, health) = (Arc::clone(&app), Arc::clone(&health));
            Box::pin(async move {
                health.gateway_up.load(Ordering::Relaxed)
                    && tokio::time::timeout(PING_TIMEOUT, app.ping())
                        .await
                        .unwrap_or(false)
            })
        })
    };
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, probes::router(ready)).await {
            tracing::error!(error = %e, "probe server stopped");
        }
    });

    tokio::spawn(keep_names_fresh(Arc::clone(&app)));

    tracing::info!(probe_addr = %config.probe_addr, "starting");
    match run(config.discord_token, app, health, shutdown_signal()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "gateway stopped");
            ExitCode::FAILURE
        }
    }
}

/// Resolves on SIGTERM (Kubernetes) or Ctrl-C.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %e, "cannot listen for Ctrl-C");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
    tracing::info!("shutting down");
}
