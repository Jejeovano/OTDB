use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use serde::Deserialize;

use crate::{
    copy::schema_diff::{SchemaDiffEngine, SchemaDiffReport},
    db::repo_presets::{CreatePresetRequest, MappingPreset, UpdatePresetRequest},
    error::AppError,
    migration::planner::{MigrationPlanRequest, MigrationPlanResponse, MigrationPlanner},
    security::{lock_manager::UnlockedSession, readonly::enforce_writable_connection},
    state::AppState,
};

pub async fn build_migration_plan(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<MigrationPlanRequest>,
) -> Result<Json<MigrationPlanResponse>, AppError> {
    let scoped = state.connections.with_vault(session.vault.clone());
    let mut src_conn = scoped
        .get_resolved_for_profile(&session.profile_id, &req.source_connection_id)
        .await?;
    if let Some(db) = req
        .source_database
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        src_conn.database_name = Some(db.to_string());
    }
    let dst_conn = scoped
        .get_resolved_for_profile(&session.profile_id, &req.target_connection_id)
        .await?;

    enforce_writable_connection(&dst_conn.name, dst_conn.is_read_only, "migration target")?;

    let src_connected = state.drivers.connect(&src_conn).await?;
    let src_schema = src_connected
        .driver
        .introspect_schema(&req.source_connection_id)
        .await?;

    let preset = match &req.preset_id {
        Some(pid) if !pid.trim().is_empty() => Some(
            state
                .presets
                .get_for_profile(&session.profile_id, pid)
                .await?,
        ),
        _ => None,
    };

    let plan = MigrationPlanner::build_plan(&src_schema, dst_conn.engine, preset.as_ref(), &req)?;
    Ok(Json(plan))
}

pub async fn list_presets(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<Json<Vec<MappingPreset>>, AppError> {
    let presets = state.presets.list_for_profile(&session.profile_id).await?;
    Ok(Json(presets))
}

pub async fn create_preset(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<CreatePresetRequest>,
) -> Result<(StatusCode, Json<MappingPreset>), AppError> {
    let preset = state
        .presets
        .create_for_profile(&session.profile_id, req)
        .await?;
    Ok((StatusCode::CREATED, Json(preset)))
}

pub async fn update_preset(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePresetRequest>,
) -> Result<Json<MappingPreset>, AppError> {
    let preset = state
        .presets
        .update_for_profile(&session.profile_id, &id, req)
        .await?;
    Ok(Json(preset))
}

pub async fn delete_preset(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    state
        .presets
        .delete_for_profile(&session.profile_id, &id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct SchemaDiffRequest {
    pub source_connection_id: String,
    pub target_connection_id: String,
    #[serde(default)]
    pub source_database: Option<String>,
    #[serde(default)]
    pub target_database: Option<String>,
    #[serde(default)]
    pub tables: Vec<String>,
}

pub async fn compute_schema_diff(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<SchemaDiffRequest>,
) -> Result<Json<SchemaDiffReport>, AppError> {
    let scoped = state.connections.with_vault(session.vault.clone());
    let mut src_conn = scoped
        .get_resolved_for_profile(&session.profile_id, &req.source_connection_id)
        .await?;
    if let Some(db) = req
        .source_database
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        src_conn.database_name = Some(db.to_string());
    }
    let mut dst_conn = scoped
        .get_resolved_for_profile(&session.profile_id, &req.target_connection_id)
        .await?;
    if let Some(db) = req
        .target_database
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        dst_conn.database_name = Some(db.to_string());
    }

    let src_connected = state.drivers.connect(&src_conn).await?;
    let dst_connected = state.drivers.connect(&dst_conn).await?;

    let src_schema = src_connected
        .driver
        .introspect_schema(&req.source_connection_id)
        .await?;
    let dst_schema = dst_connected
        .driver
        .introspect_schema(&req.target_connection_id)
        .await?;

    let report = SchemaDiffEngine::compare_tables(&src_schema, &dst_schema, &req.tables);
    Ok(Json(report))
}
