use std::time::Duration;

use chrono::Utc;
use tokio::time::timeout;
use uuid::Uuid;

use crate::{security::lock_manager::ConnectionDisconnectAlert, state::AppState};

pub const CONNECTION_HEALTH_CHECK_INTERVAL_SECS: u64 = 60;
const CONNECTION_PING_TIMEOUT_SECS: u64 = 10;

/// Spawns a background task that pings all session-tested connections every minute
/// and records disconnection alerts when any tested target becomes unreachable.
pub fn spawn_connection_health_monitor(state: AppState) {
    tokio::spawn(async move {
        let mut ticker =
            tokio::time::interval(Duration::from_secs(CONNECTION_HEALTH_CHECK_INTERVAL_SECS));
        // Skip the immediate first tick so startup is not delayed.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            run_health_check_cycle(&state).await;
        }
    });
}

pub async fn run_health_check_cycle(state: &AppState) {
    let targets = state.lock_manager.active_tested_targets().await;
    if targets.is_empty() {
        return;
    }

    let mut handles = Vec::new();
    for (profile_id, vault, conn_ids) in targets {
        for conn_id in conn_ids {
            let state = state.clone();
            let profile_id = profile_id.clone();
            let vault = vault.clone();
            handles.push(tokio::spawn(async move {
                check_single_connection(&state, &profile_id, vault, &conn_id).await;
            }));
        }
    }

    for handle in handles {
        let _ = handle.await;
    }
}

async fn check_single_connection(
    state: &AppState,
    profile_id: &str,
    vault: crate::security::crypto::CredentialVault,
    conn_id: &str,
) {
    let resolved = match state
        .connections
        .with_vault(vault)
        .get_resolved_for_profile(profile_id, conn_id)
        .await
    {
        Ok(r) => r,
        Err(_) => {
            // Connection was deleted or can no longer be resolved.
            state
                .lock_manager
                .unmark_connection_tested(profile_id, conn_id)
                .await;
            return;
        }
    };

    let ping_res = timeout(Duration::from_secs(CONNECTION_PING_TIMEOUT_SECS), async {
        let connected = state.drivers.connect(&resolved).await?;
        connected.driver.ping().await?;
        Ok::<(), crate::error::AppError>(())
    })
    .await;

    let error_msg = match ping_res {
        Ok(Ok(())) => return,
        Ok(Err(err)) => err.to_string(),
        Err(_) => {
            format!("Connection health check timed out after {CONNECTION_PING_TIMEOUT_SECS}s")
        }
    };

    tracing::warn!(
        profile_id = %profile_id,
        connection_id = %conn_id,
        connection_name = %resolved.name,
        "Background health check detected disconnection: {error_msg}"
    );

    state
        .lock_manager
        .unmark_connection_tested(profile_id, conn_id)
        .await;
    state
        .lock_manager
        .record_disconnect_alert(
            profile_id,
            ConnectionDisconnectAlert {
                id: Uuid::new_v4().to_string(),
                connection_id: resolved.id,
                connection_name: resolved.name,
                engine: resolved.engine.as_str().to_string(),
                host: resolved.host,
                error: error_msg,
                detected_at: Utc::now().to_rfc3339(),
            },
        )
        .await;
}
