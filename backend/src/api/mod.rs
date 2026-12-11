pub mod analysis;
pub mod backups;
pub mod connections;
pub mod health;
pub mod jobs;
pub mod lock;
pub mod migrations;
pub mod query;

use std::{net::SocketAddr, path::Path};

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, Method},
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post, put},
    Router,
};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

use crate::{
    error::AppError,
    security::request_guard::{host_allowed, is_loopback_peer, origin_allowed},
    state::AppState,
};

async fn request_boundary_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let host_header = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()));

    if !host_allowed(host_header, &state.config.allowed_hosts) {
        return Err(AppError::Forbidden(format!(
            "Host '{}' is not permitted (add to OTDB_ALLOWED_HOSTS if intentional)",
            host_header.unwrap_or("<missing>")
        )));
    }

    if matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        let origin_header = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok());
        if !origin_allowed(origin_header, host_header, &state.config.allowed_origins) {
            return Err(AppError::Forbidden(
                "Cross-origin state-changing request rejected (add to OTDB_ALLOWED_ORIGINS if intentional)"
                    .into(),
            ));
        }
    }

    Ok(next.run(req).await)
}

async fn require_unlocked_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let peer_is_loopback = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| is_loopback_peer(ci.0))
        .unwrap_or(false);

    let session = match lock::extract_session_cookie(req.headers()) {
        Some(token) => state.lock_manager.validate_and_touch(&token).await?,
        None if state.config.bypass_starter_lock
            && peer_is_loopback
            && state.lock_manager.list_profiles().await?.is_empty() =>
        {
            state.lock_manager.bypass_session(&state.vault)
        }
        None => {
            return Err(AppError::Locked(
                "Application is locked; please unlock to continue".into(),
            ));
        }
    };
    req.extensions_mut().insert(session);
    Ok(next.run(req).await)
}

pub fn build_router(state: AppState, static_dir: &Path) -> Router {
    let public_api = Router::new()
        .route("/health", get(health::get_health))
        .route("/lock/status", get(lock::get_lock_status))
        .route(
            "/lock/profiles",
            get(lock::list_profiles).post(lock::create_profile),
        )
        .route("/lock/unlock", post(lock::unlock_profile))
        .route("/lock/lock", post(lock::lock_now))
        .route("/lock/settings", put(lock::update_lock_settings))
        .route("/lock/change-pin", post(lock::change_pin))
        .route("/lock/forgot-wipe", post(lock::forgot_wipe_profile));

    let protected_api = Router::new()
        .route(
            "/connections",
            get(connections::list_connections).post(connections::create_connection),
        )
        .route(
            "/connections/reorder",
            axum::routing::put(connections::reorder_connections),
        )
        .route(
            "/connections/alerts",
            get(connections::list_connection_alerts),
        )
        .route(
            "/connections/alerts/dismiss-all",
            post(connections::dismiss_all_connection_alerts),
        )
        .route(
            "/connections/alerts/{id}/dismiss",
            post(connections::dismiss_connection_alert),
        )
        .route(
            "/connections/vault/export",
            post(connections::export_connections_vault),
        )
        .route(
            "/connections/vault/preview",
            post(connections::preview_connections_vault),
        )
        .route(
            "/connections/vault/restore",
            post(connections::restore_connections_vault),
        )
        .route(
            "/connections/{id}",
            get(connections::get_connection)
                .put(connections::update_connection)
                .delete(connections::delete_connection),
        )
        .route("/connections/{id}/test", post(connections::test_connection))
        .route(
            "/connections/{id}/disconnect",
            post(connections::disconnect_connection),
        )
        .route(
            "/connections/{id}/schema",
            get(connections::get_connection_schema),
        )
        .route(
            "/connections/{id}/databases",
            post(connections::create_database),
        )
        .route(
            "/connections/{id}/databases/{db}",
            delete(connections::drop_database),
        )
        .route(
            "/connections/{id}/databases/{db}/truncate",
            post(connections::truncate_database),
        )
        .route(
            "/connections/{id}/databases/{db}/empty",
            post(connections::empty_database),
        )
        .route(
            "/connections/{id}/tables/truncate",
            post(connections::truncate_table),
        )
        .route(
            "/connections/{id}/tables/drop",
            post(connections::drop_table),
        )
        .route(
            "/connections/{id}/tables/rename",
            post(connections::rename_table),
        )
        .route(
            "/connections/{id}/tables/auto-increment",
            post(connections::set_table_auto_increment),
        )
        .route("/query/execute", post(query::execute_query))
        .route("/query/magic-search", post(query::magic_search))
        .route("/query/export", post(query::export_query))
        .route(
            "/query/history",
            get(query::list_history).delete(query::clear_history),
        )
        .route("/grid/preview-dml", post(query::preview_dml))
        .route("/grid/commit-dml", post(query::commit_dml))
        .route(
            "/snippets",
            get(query::list_snippets).post(query::create_snippet),
        )
        .route("/snippets/{id}", delete(query::delete_snippet))
        .route("/migrations/plan", post(migrations::build_migration_plan))
        .route(
            "/presets",
            get(migrations::list_presets).post(migrations::create_preset),
        )
        .route(
            "/presets/{id}",
            put(migrations::update_preset).delete(migrations::delete_preset),
        )
        .route("/schema/diff", post(migrations::compute_schema_diff))
        .route(
            "/jobs",
            get(jobs::list_jobs)
                .post(jobs::start_job)
                .delete(jobs::clear_jobs_history),
        )
        .route("/jobs/{id}", get(jobs::get_job_detail))
        .route("/jobs/{id}/resume", post(jobs::resume_job))
        .route("/jobs/{id}/retry", post(jobs::retry_job))
        .route("/jobs/{id}/pause", post(jobs::pause_job))
        .route("/jobs/{id}/cancel", post(jobs::cancel_job))
        .route("/jobs/{id}/events", get(jobs::stream_job_events))
        .route("/connections/{id}/analyze", post(analysis::run_analysis))
        .route(
            "/connections/{id}/analysis-reports",
            get(analysis::list_analysis_reports),
        )
        .route(
            "/connections/{id}/analysis-reports/{report_id}",
            get(analysis::get_analysis_report).delete(analysis::delete_analysis_report),
        )
        .route("/analysis/explain", post(analysis::explain_query))
        .route("/analysis/optimize", post(analysis::execute_optimization))
        .route(
            "/schedules",
            get(backups::list_schedules).post(backups::create_schedule),
        )
        .route(
            "/schedules/{id}",
            put(backups::update_schedule).delete(backups::delete_schedule),
        )
        .route("/backups", get(backups::list_archives))
        .route("/backups/upload", post(backups::upload_archive))
        .route("/backups/{id}/manifest", get(backups::get_archive_manifest))
        .route("/backups/{id}/download", get(backups::download_archive))
        .route("/backups/{id}", delete(backups::delete_archive))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_unlocked_middleware,
        ));

    let api = public_api
        .merge(protected_api)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            request_boundary_middleware,
        ));

    let index_html = static_dir.join("index.html");
    let spa_service = ServeDir::new(static_dir).not_found_service(ServeFile::new(index_html));

    Router::new()
        .nest("/api", api)
        .fallback_service(spa_service)
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
