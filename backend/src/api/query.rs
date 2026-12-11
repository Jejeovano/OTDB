use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Extension, Json,
};
use serde::{Deserialize, Serialize};

use crate::{
    db::repo_queries::{CreateSnippetInput, QueryHistoryEntry, SavedSnippet},
    error::AppError,
    query::{
        executor::{
            ExecuteQueryRequest, ExecuteQueryResponse, PreviewDmlRequest, PreviewDmlResponse,
            QueryExecutor,
        },
        exporter::{ExportFormat, ResultExporter},
        magic_search::{run_magic_search, MagicSearchRequest, MagicSearchResponse},
    },
    security::{
        lock_manager::UnlockedSession, readonly::enforce_writable_connection,
        sql_guard::inspect_sql_statements,
    },
    state::AppState,
};

#[derive(Deserialize)]
pub struct ExportQueryRequest {
    pub connection_id: String,
    pub sql: String,
    pub format: ExportFormat,
    pub max_rows: Option<usize>,
}

#[derive(Deserialize)]
pub struct SnippetsQueryParams {
    pub connection_id: Option<String>,
}

#[derive(Deserialize)]
pub struct HistoryQueryParams {
    pub connection_id: Option<String>,
    pub limit: Option<i64>,
}

pub async fn execute_query(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<ExecuteQueryRequest>,
) -> Result<Json<ExecuteQueryResponse>, AppError> {
    let res = QueryExecutor::execute_sql(&state, &session.profile_id, &session.vault, req).await?;
    Ok(Json(res))
}

pub async fn magic_search(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<MagicSearchRequest>,
) -> Result<Json<MagicSearchResponse>, AppError> {
    let res = run_magic_search(&state, &session.profile_id, &session.vault, req).await?;
    Ok(Json(res))
}

pub async fn export_query(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<ExportQueryRequest>,
) -> Result<impl IntoResponse, AppError> {
    let trimmed = req.sql.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("SQL query cannot be empty".into()));
    }

    let resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &req.connection_id)
        .await?;
    let inspection = inspect_sql_statements(resolved.engine, trimmed)?;
    if resolved.is_read_only && inspection.is_mutating {
        enforce_writable_connection(&resolved.name, true, "mutating SQL export")?;
    }
    if inspection.is_destructive {
        return Err(AppError::Validation(
            "Destructive statements cannot be run via export".into(),
        ));
    }

    let max_rows = req.max_rows.unwrap_or(50_000).clamp(1, 200_000);
    let connected = state.drivers.connect(&resolved).await?;
    let out = connected.driver.execute_query(trimmed, max_rows).await?;

    let (bytes, content_type, filename) = match req.format {
        ExportFormat::Csv => (
            ResultExporter::to_csv_bytes(&out.columns, &out.rows)?,
            "text/csv; charset=utf-8",
            "otdb_export.csv",
        ),
        ExportFormat::Json => (
            ResultExporter::to_json_bytes(&out.columns, &out.rows)?,
            "application/json; charset=utf-8",
            "otdb_export.json",
        ),
    };

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, content_type.parse().unwrap());
    headers.insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"{filename}\"")
            .parse()
            .unwrap(),
    );

    Ok((StatusCode::OK, headers, bytes))
}

pub async fn preview_dml(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(mut req): Json<PreviewDmlRequest>,
) -> Result<Json<PreviewDmlResponse>, AppError> {
    if req.engine.is_none() {
        let conn_id = req.connection_id.as_deref().ok_or_else(|| {
            AppError::Validation("Either engine or connection_id must be provided".into())
        })?;
        let conn = state
            .connections
            .with_vault(session.vault.clone())
            .get_resolved_for_profile(&session.profile_id, conn_id)
            .await?;
        req.engine = Some(conn.engine);
    }
    let res = QueryExecutor::preview_dml(req)?;
    Ok(Json(res))
}

#[derive(Deserialize)]
pub struct CommitDmlRequest {
    pub connection_id: String,
    pub database_name: Option<String>,
    #[serde(flatten)]
    pub preview: PreviewDmlRequest,
    #[serde(default)]
    pub confirm_destructive: bool,
}

pub async fn commit_dml(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(mut req): Json<CommitDmlRequest>,
) -> Result<Json<ExecuteQueryResponse>, AppError> {
    if req.preview.engine.is_none() {
        let conn = state
            .connections
            .with_vault(session.vault.clone())
            .get_resolved_for_profile(&session.profile_id, &req.connection_id)
            .await?;
        req.preview.engine = Some(conn.engine);
    }
    let plan = QueryExecutor::preview_dml(req.preview)?;
    let res = QueryExecutor::execute_sql(
        &state,
        &session.profile_id,
        &session.vault,
        ExecuteQueryRequest {
            connection_id: req.connection_id,
            sql: plan.combined_sql,
            max_rows: Some(1),
            confirm_destructive: req.confirm_destructive,
            database_name: req.database_name,
        },
    )
    .await?;
    Ok(Json(res))
}

pub async fn list_snippets(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Query(params): Query<SnippetsQueryParams>,
) -> Result<Json<Vec<SavedSnippet>>, AppError> {
    let items = state
        .queries
        .list_snippets_for_profile(
            &session.profile_id,
            &session.vault,
            params.connection_id.as_deref(),
        )
        .await?;
    Ok(Json(items))
}

pub async fn create_snippet(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(input): Json<CreateSnippetInput>,
) -> Result<(StatusCode, Json<SavedSnippet>), AppError> {
    let created = state
        .queries
        .create_snippet_for_profile(&session.profile_id, &session.vault, input)
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn delete_snippet(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    state
        .queries
        .delete_snippet_for_profile(&session.profile_id, &id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_history(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Query(params): Query<HistoryQueryParams>,
) -> Result<Json<Vec<QueryHistoryEntry>>, AppError> {
    let limit = params.limit.unwrap_or(100).clamp(1, 500);
    let items = state
        .queries
        .list_history_for_profile(
            &session.profile_id,
            &session.vault,
            params.connection_id.as_deref(),
            limit,
        )
        .await?;
    Ok(Json(items))
}

#[derive(Deserialize)]
pub struct ClearHistoryQueryParams {
    pub connection_id: Option<String>,
}

#[derive(Serialize)]
pub struct ClearHistoryResponse {
    pub deleted_count: u64,
}

pub async fn clear_history(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Query(params): Query<ClearHistoryQueryParams>,
) -> Result<Json<ClearHistoryResponse>, AppError> {
    let deleted_count = state
        .queries
        .clear_history_for_profile(&session.profile_id, params.connection_id.as_deref())
        .await?;
    Ok(Json(ClearHistoryResponse { deleted_count }))
}
