mod analysis;
mod api;
mod backup;
mod config;
mod copy;
mod core;
mod db;
mod drivers;
mod error;
mod extensions;
mod jobs;
mod migration;
mod query;
mod security;
mod state;

use std::net::SocketAddr;

use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::{api::build_router, config::AppConfig, db::meta::init_meta_pool, state::AppState};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,otdb_server=debug")),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cfg = AppConfig::from_env()?;
    let meta_pool = init_meta_pool(&cfg.meta_db_path()).await?;
    let state = AppState::new(cfg.clone(), meta_pool);
    if cfg.bypass_starter_lock {
        state.lock_manager.claim_legacy_for_bypass().await?;
    }
    state.cron_backups.start().await?;
    crate::drivers::health_monitor::spawn_connection_health_monitor(state.clone());

    let app = build_router(state, &cfg.static_dir);

    let listener = TcpListener::bind(&cfg.bind_addr).await?;
    tracing::info!("OTDB server listening on http://{}", cfg.bind_addr);
    tracing::info!(
        "OTDB recovery code (for remote profile creation / forgot-PIN wipe): {}",
        cfg.recovery_code.as_str()
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("Shutdown signal received, stopping OTDB server...");
}
