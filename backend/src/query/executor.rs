use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::EngineKind,
        value::CanonicalValue,
    },
    db::repo_queries::RecordHistoryInput,
    drivers::QueryColumnMeta,
    error::AppError,
    security::{
        crypto::CredentialVault, readonly::enforce_writable_connection,
        sql_guard::inspect_sql_statements,
    },
    state::AppState,
};

const DEFAULT_MAX_ROWS: usize = 1_000;
const HARD_MAX_ROWS: usize = 50_000;

#[derive(Debug, Deserialize)]
pub struct ExecuteQueryRequest {
    pub connection_id: String,
    pub sql: String,
    pub max_rows: Option<usize>,
    #[serde(default)]
    pub confirm_destructive: bool,
    pub database_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ExecuteQueryResponse {
    pub columns: Vec<QueryColumnMeta>,
    pub rows: Vec<Vec<JsonValue>>,
    pub rows_affected: u64,
    pub duration_ms: u128,
    pub truncated: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum GridDmlOp {
    Insert {
        values: Map<String, JsonValue>,
    },
    Update {
        #[serde(alias = "primary_key")]
        pk_values: Map<String, JsonValue>,
        #[serde(alias = "updates")]
        changes: Map<String, JsonValue>,
    },
    Delete {
        #[serde(alias = "primary_key")]
        pk_values: Map<String, JsonValue>,
    },
}

#[derive(Debug, Deserialize)]
pub struct PreviewDmlRequest {
    pub connection_id: Option<String>,
    pub engine: Option<EngineKind>,
    pub schema: Option<String>,
    pub table: String,
    pub operations: Vec<GridDmlOp>,
}

#[derive(Debug, Serialize)]
pub struct PreviewDmlResponse {
    pub statements: Vec<String>,
    pub combined_sql: String,
    pub statement_count: usize,
}

pub struct QueryExecutor;

impl QueryExecutor {
    pub async fn execute_sql(
        state: &AppState,
        profile_id: &str,
        vault: &CredentialVault,
        req: ExecuteQueryRequest,
    ) -> Result<ExecuteQueryResponse, AppError> {
        let trimmed = req.sql.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation("SQL query cannot be empty".into()));
        }

        let mut resolved = state
            .connections
            .with_vault(vault.clone())
            .get_resolved_for_profile(profile_id, &req.connection_id)
            .await?;
        if let Some(db) = req
            .database_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            resolved.database_name = Some(db.to_string());
        }
        let inspection = inspect_sql_statements(resolved.engine, trimmed)?;

        if resolved.is_read_only && inspection.is_mutating {
            enforce_writable_connection(&resolved.name, true, "mutating/DDL SQL execution")?;
        }

        if inspection.is_destructive && !req.confirm_destructive {
            return Err(AppError::ConfirmationRequired {
                message: "Destructive SQL detected. Confirm execution to proceed.".into(),
                reasons: inspection.destructive_reasons,
            });
        }

        let max_rows = req
            .max_rows
            .unwrap_or(DEFAULT_MAX_ROWS)
            .clamp(1, HARD_MAX_ROWS);

        let connected = state.drivers.connect(&resolved).await?;
        let start = Instant::now();
        let exec_res = connected.driver.execute_query(trimmed, max_rows).await;
        let duration_ms = start.elapsed().as_millis();

        match exec_res {
            Ok(out) => {
                let row_count = if out.rows.is_empty() {
                    Some(out.rows_affected as i64)
                } else {
                    Some(out.rows.len() as i64)
                };

                let _ = state
                    .queries
                    .record_history_for_profile(
                        profile_id,
                        vault,
                        RecordHistoryInput {
                            connection_id: &resolved.id,
                            database_name: resolved.database_name.as_deref(),
                            sql_text: trimmed,
                            duration_ms: duration_ms as i64,
                            row_count,
                            status: "success",
                            error_message: None,
                        },
                    )
                    .await;

                let json_rows = out
                    .rows
                    .into_iter()
                    .map(|r| r.values.into_iter().map(|v| v.to_json_value()).collect())
                    .collect();

                Ok(ExecuteQueryResponse {
                    columns: out.columns,
                    rows: json_rows,
                    rows_affected: out.rows_affected,
                    duration_ms,
                    truncated: out.truncated,
                })
            }
            Err(err) => {
                let err_msg = err.to_string();
                let _ = state
                    .queries
                    .record_history_for_profile(
                        profile_id,
                        vault,
                        RecordHistoryInput {
                            connection_id: &resolved.id,
                            database_name: resolved.database_name.as_deref(),
                            sql_text: trimmed,
                            duration_ms: duration_ms as i64,
                            row_count: None,
                            status: "error",
                            error_message: Some(&err_msg),
                        },
                    )
                    .await;
                Err(err)
            }
        }
    }

    /// Generates reviewable SQL statements for staged Data Grid inline edits.
    pub fn preview_dml(req: PreviewDmlRequest) -> Result<PreviewDmlResponse, AppError> {
        if req.table.trim().is_empty() {
            return Err(AppError::Validation("Table name is required".into()));
        }
        if req.operations.is_empty() {
            return Err(AppError::Validation(
                "At least one grid operation is required".into(),
            ));
        }

        let engine = req.engine.ok_or_else(|| {
            AppError::Validation("Target engine or connection_id is required".into())
        })?;
        let target = quote_qualified(engine, req.schema.as_deref(), &req.table);
        let mut statements = Vec::with_capacity(req.operations.len());

        for op in req.operations {
            match op {
                GridDmlOp::Insert { values } => {
                    if values.is_empty() {
                        return Err(AppError::Validation(
                            "Insert operation has no columns".into(),
                        ));
                    }
                    let mut cols = Vec::with_capacity(values.len());
                    let mut vals = Vec::with_capacity(values.len());
                    for (k, v) in values {
                        cols.push(quote_ident(engine, &k));
                        vals.push(CanonicalValue::from_json_value(&v).to_sql_literal());
                    }
                    statements.push(format!(
                        "INSERT INTO {target} ({}) VALUES ({});",
                        cols.join(", "),
                        vals.join(", ")
                    ));
                }
                GridDmlOp::Update { pk_values, changes } => {
                    if pk_values.is_empty() {
                        return Err(AppError::Validation(
                            "Inline UPDATE requires primary key values".into(),
                        ));
                    }
                    if changes.is_empty() {
                        return Err(AppError::Validation(
                            "Inline UPDATE requires at least one changed column".into(),
                        ));
                    }
                    let set_clauses: Vec<String> = changes
                        .into_iter()
                        .map(|(k, v)| {
                            format!(
                                "{} = {}",
                                quote_ident(engine, &k),
                                CanonicalValue::from_json_value(&v).to_sql_literal()
                            )
                        })
                        .collect();
                    let where_clauses = build_pk_where(engine, pk_values);
                    statements.push(format!(
                        "UPDATE {target} SET {} WHERE {};",
                        set_clauses.join(", "),
                        where_clauses.join(" AND ")
                    ));
                }
                GridDmlOp::Delete { pk_values } => {
                    if pk_values.is_empty() {
                        return Err(AppError::Validation(
                            "Inline DELETE requires primary key values".into(),
                        ));
                    }
                    let where_clauses = build_pk_where(engine, pk_values);
                    statements.push(format!(
                        "DELETE FROM {target} WHERE {};",
                        where_clauses.join(" AND ")
                    ));
                }
            }
        }

        let statement_count = statements.len();
        let combined_sql = statements.join("\n");
        Ok(PreviewDmlResponse {
            statements,
            combined_sql,
            statement_count,
        })
    }
}

fn build_pk_where(engine: EngineKind, pk_values: Map<String, JsonValue>) -> Vec<String> {
    pk_values
        .into_iter()
        .map(|(k, v)| {
            let ident = quote_ident(engine, &k);
            if v.is_null() {
                format!("{ident} IS NULL")
            } else {
                format!(
                    "{ident} = {}",
                    CanonicalValue::from_json_value(&v).to_sql_literal()
                )
            }
        })
        .collect()
}
