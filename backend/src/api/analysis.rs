use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use serde::Deserialize;

use crate::{
    analysis::{
        explain::{ExplainAnalyzer, ExplainRequest, ExplainResult},
        optimizer::{OptimizationAdvisor, OptimizeExecuteRequest, OptimizeResponse},
        AnalysisFinding, AnalysisReportPayload, AnalysisSummary, RunAnalysisRequest,
    },
    db::repo_analysis::AnalysisReportSummaryItem,
    error::AppError,
    security::lock_manager::UnlockedSession,
    state::AppState,
};

#[derive(Deserialize)]
pub struct ListReportsQuery {
    #[serde(default = "default_report_limit")]
    pub limit: i64,
}

fn default_report_limit() -> i64 {
    25
}

pub async fn run_analysis(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(req): Json<RunAnalysisRequest>,
) -> Result<Json<AnalysisReportPayload>, AppError> {
    let report = state
        .analysis_service
        .run_analysis(&session.profile_id, session.vault.clone(), &id, &req)
        .await?;
    Ok(Json(report))
}

pub async fn list_analysis_reports(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Query(query): Query<ListReportsQuery>,
) -> Result<Json<Vec<AnalysisReportSummaryItem>>, AppError> {
    // Verify connection belongs to profile
    let _ = state
        .connections
        .with_vault(session.vault.clone())
        .get_public_for_profile(&session.profile_id, &id)
        .await?;

    let items = state
        .analysis_repo
        .list_reports_for_profile(&session.profile_id, &id, query.limit)
        .await?;
    Ok(Json(items))
}

pub async fn get_analysis_report(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path((id, report_id)): Path<(String, String)>,
) -> Result<Json<AnalysisReportPayload>, AppError> {
    let conn = state
        .connections
        .with_vault(session.vault.clone())
        .get_public_for_profile(&session.profile_id, &id)
        .await?;

    let row = state
        .analysis_repo
        .get_report_for_profile(&session.profile_id, &id, &report_id)
        .await?;

    let summary: AnalysisSummary = serde_json::from_str(&row.summary_json)
        .map_err(|e| AppError::Internal(format!("corrupt analysis summary_json: {e}")))?;
    let findings: Vec<AnalysisFinding> = serde_json::from_str(&row.findings_json)
        .map_err(|e| AppError::Internal(format!("corrupt analysis findings_json: {e}")))?;

    Ok(Json(AnalysisReportPayload {
        id: row.id,
        connection_id: row.connection_id,
        engine: conn.engine,
        database_name: row.database_name.unwrap_or_default(),
        health_score: row.health_score,
        summary,
        findings,
        created_at: row.created_at,
    }))
}

pub async fn delete_analysis_report(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path((id, report_id)): Path<(String, String)>,
) -> Result<StatusCode, AppError> {
    state
        .analysis_repo
        .delete_report_for_profile(&session.profile_id, &id, &report_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn explain_query(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<ExplainRequest>,
) -> Result<Json<ExplainResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &req.connection_id)
        .await?;

    if let Some(db) = req
        .database_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        resolved.database_name = Some(db.trim().to_string());
    }

    let connected = state.drivers.connect(&resolved).await?;
    let result = ExplainAnalyzer::run_explain(
        &*connected.driver,
        resolved.engine,
        resolved.is_read_only,
        &req,
    )
    .await?;
    Ok(Json(result))
}

pub async fn execute_optimization(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<OptimizeExecuteRequest>,
) -> Result<Json<OptimizeResponse>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &req.connection_id)
        .await?;

    if let Some(db) = req
        .database_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        resolved.database_name = Some(db.trim().to_string());
    }

    let connected = state.drivers.connect(&resolved).await?;
    let result = OptimizationAdvisor::execute_action(
        &*connected.driver,
        resolved.engine,
        resolved.is_read_only,
        &req,
    )
    .await?;
    Ok(Json(result))
}
