use serde::{Deserialize, Serialize};

use crate::{
    core::{schema::EngineKind, value::CanonicalValue},
    drivers::DatabaseDriver,
    error::AppError,
    security::sql_guard::inspect_sql_statements,
};

#[derive(Debug, Clone, Deserialize)]
pub struct ExplainRequest {
    pub connection_id: String,
    #[serde(default)]
    pub database_name: Option<String>,
    pub sql: String,
    #[serde(default)]
    pub analyze: bool,
    #[serde(default)]
    pub confirm_destructive: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExplainNode {
    pub operation: String,
    pub relation: Option<String>,
    pub startup_cost: Option<f64>,
    pub total_cost: Option<f64>,
    pub plan_rows: Option<f64>,
    pub actual_time_ms: Option<f64>,
    pub actual_rows: Option<f64>,
    pub detail: Option<String>,
    pub children: Vec<ExplainNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExplainResult {
    pub engine: EngineKind,
    pub analyzed: bool,
    pub rolled_back: bool,
    pub explain_sql: String,
    pub nodes: Vec<ExplainNode>,
    pub warnings: Vec<String>,
    pub raw_output: String,
}

pub struct ExplainAnalyzer;

impl ExplainAnalyzer {
    pub async fn run_explain(
        driver: &dyn DatabaseDriver,
        engine: EngineKind,
        is_read_only: bool,
        req: &ExplainRequest,
    ) -> Result<ExplainResult, AppError> {
        let trimmed = req.sql.trim().trim_end_matches(';').trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation("SQL query cannot be empty".into()));
        }

        let classification = inspect_sql_statements(engine, trimmed)?;
        if classification.statement_count != 1 {
            return Err(AppError::Validation(
                "EXPLAIN supports exactly one SQL statement at a time".into(),
            ));
        }

        if is_read_only && classification.is_mutating {
            return Err(AppError::ReadOnlyViolation(
                "Cannot EXPLAIN mutating SQL on a Read-Only connection".into(),
            ));
        }

        if req.analyze && classification.is_mutating && !req.confirm_destructive {
            return Err(AppError::ConfirmationRequired {
                message: "EXPLAIN ANALYZE executes the mutating statement (inside a ROLLBACK transaction). Confirm to proceed.".into(),
                reasons: vec!["EXPLAIN ANALYZE on mutating DML".into()],
            });
        }

        let explain_sql = match engine {
            EngineKind::Postgres => {
                if req.analyze {
                    format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {trimmed}")
                } else {
                    format!("EXPLAIN (FORMAT JSON) {trimmed}")
                }
            }
            EngineKind::Mysql | EngineKind::Mariadb => {
                if req.analyze {
                    format!("EXPLAIN ANALYZE {trimmed}")
                } else {
                    format!("EXPLAIN FORMAT=JSON {trimmed}")
                }
            }
            EngineKind::Sqlite => format!("EXPLAIN QUERY PLAN {trimmed}"),
        };

        let use_rollback = req.analyze || classification.is_mutating;
        let output = if use_rollback {
            driver.execute_explain_rolled_back(&explain_sql).await?
        } else {
            driver.execute_query(&explain_sql, 0).await?
        };

        let raw_lines: Vec<String> = output
            .rows
            .iter()
            .map(|r| {
                r.values
                    .iter()
                    .map(canonical_to_text)
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .collect();
        let raw_output = raw_lines.join("\n");

        let mut warnings = Vec::new();
        let nodes = match engine {
            EngineKind::Postgres => parse_postgres_plan(&raw_output, &mut warnings),
            EngineKind::Mysql | EngineKind::Mariadb => {
                parse_mysql_plan(&raw_output, req.analyze, &mut warnings)
            }
            EngineKind::Sqlite => parse_sqlite_plan(&output.rows, &mut warnings),
        };

        Ok(ExplainResult {
            engine,
            analyzed: req.analyze,
            rolled_back: use_rollback,
            explain_sql,
            nodes,
            warnings,
            raw_output,
        })
    }
}

fn canonical_to_text(v: &CanonicalValue) -> String {
    match v {
        CanonicalValue::Null => "NULL".into(),
        other => other.to_display_string(),
    }
}

fn parse_postgres_plan(raw: &str, warnings: &mut Vec<String>) -> Vec<ExplainNode> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return vec![ExplainNode {
            operation: "Plan Output".into(),
            relation: None,
            startup_cost: None,
            total_cost: None,
            plan_rows: None,
            actual_time_ms: None,
            actual_rows: None,
            detail: Some(raw.to_string()),
            children: vec![],
        }];
    };

    let plan = val
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|obj| obj.get("Plan"));

    match plan {
        Some(p) => vec![build_pg_node(p, warnings)],
        None => vec![],
    }
}

fn build_pg_node(val: &serde_json::Value, warnings: &mut Vec<String>) -> ExplainNode {
    let node_type = val
        .get("Node Type")
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let relation = val
        .get("Relation Name")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let plan_rows = val.get("Plan Rows").and_then(|v| v.as_f64());

    if node_type == "Seq Scan" && plan_rows.unwrap_or(0.0) >= 1000.0 {
        warnings.push(format!(
            "Sequential Scan on '{}' (est. {:.0} rows) — consider adding an index on filter/join columns.",
            relation.as_deref().unwrap_or("table"),
            plan_rows.unwrap_or(0.0)
        ));
    }
    if node_type == "Sort" {
        if let Some(method) = val.get("Sort Method").and_then(|v| v.as_str()) {
            if method.contains("external") {
                warnings.push(format!("External disk Sort detected ({method})."));
            }
        }
    }

    let children = val
        .get("Plans")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(|c| build_pg_node(c, warnings)).collect())
        .unwrap_or_default();

    ExplainNode {
        operation: node_type,
        relation,
        startup_cost: val.get("Startup Cost").and_then(|v| v.as_f64()),
        total_cost: val.get("Total Cost").and_then(|v| v.as_f64()),
        plan_rows,
        actual_time_ms: val.get("Actual Total Time").and_then(|v| v.as_f64()),
        actual_rows: val.get("Actual Rows").and_then(|v| v.as_f64()),
        detail: val
            .get("Filter")
            .and_then(|v| v.as_str())
            .map(|f| format!("Filter: {f}")),
        children,
    }
}

fn parse_mysql_plan(raw: &str, analyzed: bool, warnings: &mut Vec<String>) -> Vec<ExplainNode> {
    if !analyzed {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
            if raw.contains("\"access_type\": \"ALL\"") {
                warnings.push(
                    "Full table scan (access_type: ALL) detected in MySQL execution plan.".into(),
                );
            }
            if raw.contains("\"using_filesort\": true") {
                warnings.push("Filesort detected in MySQL execution plan.".into());
            }
            return vec![ExplainNode {
                operation: "MySQL JSON Plan".into(),
                relation: val
                    .pointer("/query_block/table/table_name")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string),
                startup_cost: None,
                total_cost: val
                    .pointer("/query_block/cost_info/query_cost")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok()),
                plan_rows: None,
                actual_time_ms: None,
                actual_rows: None,
                detail: Some("See raw JSON plan for full nested loop tree.".into()),
                children: vec![],
            }];
        }
    }

    if raw.to_ascii_lowercase().contains("table scan") {
        warnings.push("Table scan detected in MySQL EXPLAIN ANALYZE output.".into());
    }
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| ExplainNode {
            operation: line.trim().to_string(),
            relation: None,
            startup_cost: None,
            total_cost: None,
            plan_rows: None,
            actual_time_ms: None,
            actual_rows: None,
            detail: None,
            children: vec![],
        })
        .collect()
}

fn parse_sqlite_plan(
    rows: &[crate::core::value::CanonicalRow],
    warnings: &mut Vec<String>,
) -> Vec<ExplainNode> {
    rows.iter()
        .map(|r| {
            let detail = r.values.last().map(canonical_to_text).unwrap_or_default();
            if detail.starts_with("SCAN ")
                && !detail.contains("USING INDEX")
                && !detail.contains("USING COVERING INDEX")
            {
                warnings.push(format!("SQLite full table scan: {detail}"));
            }
            ExplainNode {
                operation: detail,
                relation: None,
                startup_cost: None,
                total_cost: None,
                plan_rows: None,
                actual_time_ms: None,
                actual_rows: None,
                detail: None,
                children: vec![],
            }
        })
        .collect()
}
