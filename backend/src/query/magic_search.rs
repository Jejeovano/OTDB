use std::{sync::Arc, time::Instant};

use serde::{Deserialize, Serialize};
use tokio::{sync::Semaphore, task::JoinSet};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::EngineKind,
        value::CanonicalValue,
    },
    error::AppError,
    security::crypto::CredentialVault,
    state::AppState,
};

const DEFAULT_ROWS_PER_TABLE: usize = 100;
const MAX_ROWS_PER_TABLE: usize = 1_000;
const SEARCH_CONCURRENCY: usize = 8;

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MagicSearchMode {
    #[default]
    AnyWord,
    AllWords,
    ExactPhrase,
    ExactMatch,
    Regex,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MagicSearchTableTarget {
    pub schema: Option<String>,
    pub table: String,
    #[serde(default)]
    pub columns: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct MagicSearchRequest {
    pub connection_id: String,
    pub database_name: Option<String>,
    pub query: String,
    #[serde(default)]
    pub mode: MagicSearchMode,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub fast_mode: bool,
    #[serde(default)]
    pub tables: Vec<MagicSearchTableTarget>,
    pub max_rows_per_table: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct MagicSearchTableResult {
    pub schema: String,
    pub table: String,
    pub match_count: u64,
    pub generated_sql: String,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MagicSearchResponse {
    pub query: String,
    pub mode: MagicSearchMode,
    pub fast_mode: bool,
    pub total_matches: u64,
    pub tables_searched: usize,
    pub tables_matched: usize,
    pub duration_ms: u128,
    pub results: Vec<MagicSearchTableResult>,
}

fn escape_sql_literal(engine: EngineKind, input: &str) -> String {
    match engine {
        EngineKind::Mysql | EngineKind::Mariadb => input.replace('\\', "\\\\").replace('\'', "''"),
        EngineKind::Postgres | EngineKind::Sqlite => input.replace('\'', "''"),
    }
}

fn escape_like_pattern(engine: EngineKind, input: &str) -> String {
    let escaped_wildcards = input
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    escape_sql_literal(engine, &escaped_wildcards)
}

fn cast_column_expr(engine: EngineKind, col: &str) -> String {
    let quoted = quote_ident(engine, col);
    match engine {
        EngineKind::Postgres | EngineKind::Sqlite => format!("CAST({quoted} AS TEXT)"),
        EngineKind::Mysql | EngineKind::Mariadb => format!("CAST({quoted} AS CHAR)"),
    }
}

fn build_column_predicate(
    engine: EngineKind,
    col: &str,
    term: &str,
    mode: MagicSearchMode,
    case_sensitive: bool,
) -> String {
    let col_expr = cast_column_expr(engine, col);

    match mode {
        MagicSearchMode::ExactMatch => {
            let lit = escape_sql_literal(engine, term);
            match (engine, case_sensitive) {
                (EngineKind::Postgres, true) | (EngineKind::Sqlite, true) => {
                    format!("{col_expr} = '{lit}'")
                }
                (EngineKind::Mysql | EngineKind::Mariadb, true) => {
                    format!("BINARY {col_expr} = '{lit}'")
                }
                (_, false) => format!("LOWER({col_expr}) = LOWER('{lit}')"),
            }
        }
        MagicSearchMode::Regex => {
            let lit = escape_sql_literal(engine, term);
            match (engine, case_sensitive) {
                (EngineKind::Postgres, true) => format!("{col_expr} ~ '{lit}'"),
                (EngineKind::Postgres, false) => format!("{col_expr} ~* '{lit}'"),
                (EngineKind::Mysql | EngineKind::Mariadb, true) => {
                    format!("{col_expr} REGEXP BINARY '{lit}'")
                }
                (EngineKind::Mysql | EngineKind::Mariadb, false) => {
                    format!("{col_expr} REGEXP '{lit}'")
                }
                (EngineKind::Sqlite, _) => format!("{col_expr} REGEXP '{lit}'"),
            }
        }
        MagicSearchMode::AnyWord | MagicSearchMode::AllWords | MagicSearchMode::ExactPhrase => {
            let pat = escape_like_pattern(engine, term);
            match (engine, case_sensitive) {
                (EngineKind::Postgres, true) => {
                    format!("{col_expr} LIKE '%{pat}%' ESCAPE '!'")
                }
                (EngineKind::Postgres, false) => {
                    format!("{col_expr} ILIKE '%{pat}%' ESCAPE '!'")
                }
                (EngineKind::Mysql | EngineKind::Mariadb, true) => {
                    format!("{col_expr} LIKE BINARY '%{pat}%' ESCAPE '!'")
                }
                (EngineKind::Mysql | EngineKind::Mariadb, false) => {
                    format!("LOWER({col_expr}) LIKE LOWER('%{pat}%') ESCAPE '!'")
                }
                (EngineKind::Sqlite, true) => {
                    let lit = escape_sql_literal(engine, term);
                    format!("INSTR({col_expr}, '{lit}') > 0")
                }
                (EngineKind::Sqlite, false) => {
                    format!("LOWER({col_expr}) LIKE LOWER('%{pat}%') ESCAPE '!'")
                }
            }
        }
    }
}

pub fn build_table_where_clause(
    engine: EngineKind,
    columns: &[String],
    query: &str,
    mode: MagicSearchMode,
    case_sensitive: bool,
) -> Result<String, AppError> {
    if columns.is_empty() {
        return Err(AppError::Validation(
            "At least one column is required to build a search predicate".into(),
        ));
    }

    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("Search query cannot be empty".into()));
    }

    let terms: Vec<&str> = match mode {
        MagicSearchMode::AnyWord | MagicSearchMode::AllWords => {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.is_empty() {
                vec![trimmed]
            } else {
                parts
            }
        }
        MagicSearchMode::ExactPhrase | MagicSearchMode::ExactMatch | MagicSearchMode::Regex => {
            vec![trimmed]
        }
    };

    let per_term_clauses: Vec<String> = terms
        .iter()
        .map(|term| {
            let col_preds: Vec<String> = columns
                .iter()
                .map(|col| build_column_predicate(engine, col, term, mode, case_sensitive))
                .collect();
            if col_preds.len() == 1 {
                col_preds.into_iter().next().unwrap()
            } else {
                format!("({})", col_preds.join(" OR "))
            }
        })
        .collect();

    let joiner = match mode {
        MagicSearchMode::AllWords => " AND ",
        _ => " OR ",
    };

    Ok(per_term_clauses.join(joiner))
}

fn format_table_ref(engine: EngineKind, schema: Option<&str>, table: &str) -> String {
    let clean_schema = schema
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "main");
    quote_qualified(engine, clean_schema, table)
}

fn extract_count(val: Option<&CanonicalValue>) -> u64 {
    match val {
        Some(CanonicalValue::I64(n)) => (*n).max(0) as u64,
        Some(CanonicalValue::U64(n)) => *n,
        Some(CanonicalValue::F64(f)) => (*f).max(0.0) as u64,
        Some(CanonicalValue::Decimal(d)) => d.parse::<u64>().unwrap_or(0),
        Some(CanonicalValue::String(s)) => s.parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

pub async fn run_magic_search(
    state: &AppState,
    profile_id: &str,
    vault: &CredentialVault,
    req: MagicSearchRequest,
) -> Result<MagicSearchResponse, AppError> {
    let trimmed_query = req.query.trim();
    if trimmed_query.is_empty() {
        return Err(AppError::Validation("Search query cannot be empty".into()));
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

    let engine = resolved.engine;
    let limit = req
        .max_rows_per_table
        .unwrap_or(DEFAULT_ROWS_PER_TABLE)
        .clamp(1, MAX_ROWS_PER_TABLE);

    let connected = Arc::new(state.drivers.connect(&resolved).await?);
    let start = Instant::now();

    let mut targets = req.tables;
    if targets.is_empty() {
        let schema = connected.driver.introspect_schema(&resolved.id).await?;
        for ns in schema.namespaces {
            for t in ns.tables {
                let cols = t.columns.into_iter().map(|c| c.name).collect();
                targets.push(MagicSearchTableTarget {
                    schema: Some(t.schema),
                    table: t.name,
                    columns: cols,
                });
            }
        }
    }

    let tables_searched = targets.len();
    let fast_mode = req.fast_mode;
    let mode = req.mode;
    let case_sensitive = req.case_sensitive;
    let query_owned = trimmed_query.to_string();

    let semaphore = Arc::new(Semaphore::new(SEARCH_CONCURRENCY));
    let mut join_set = JoinSet::new();

    for (idx, target) in targets.into_iter().enumerate() {
        let sem = Arc::clone(&semaphore);
        let conn = Arc::clone(&connected);
        let q = query_owned.clone();

        join_set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            let schema_name = target.schema.clone().unwrap_or_default();

            if target.columns.is_empty() {
                return (
                    idx,
                    MagicSearchTableResult {
                        schema: schema_name,
                        table: target.table,
                        match_count: 0,
                        generated_sql: String::new(),
                        error: Some("Table has no searchable columns".into()),
                    },
                );
            }

            let table_ref = format_table_ref(engine, target.schema.as_deref(), &target.table);
            let where_clause =
                match build_table_where_clause(engine, &target.columns, &q, mode, case_sensitive) {
                    Ok(w) => w,
                    Err(err) => {
                        return (
                            idx,
                            MagicSearchTableResult {
                                schema: schema_name,
                                table: target.table,
                                match_count: 0,
                                generated_sql: String::new(),
                                error: Some(err.to_string()),
                            },
                        );
                    }
                };

            let probe_sql = if fast_mode {
                format!("SELECT 1 AS hit FROM {table_ref} WHERE {where_clause} LIMIT 1")
            } else {
                format!("SELECT COUNT(*) AS match_count FROM {table_ref} WHERE {where_clause}")
            };
            let select_sql =
                format!("SELECT * FROM {table_ref} WHERE {where_clause} LIMIT {limit};");

            match conn.driver.execute_query(&probe_sql, 1).await {
                Ok(out) => {
                    let count = if fast_mode {
                        if out.rows.is_empty() {
                            0
                        } else {
                            1
                        }
                    } else {
                        out.rows
                            .first()
                            .and_then(|r| r.values.first())
                            .map(|v| extract_count(Some(v)))
                            .unwrap_or(0)
                    };
                    (
                        idx,
                        MagicSearchTableResult {
                            schema: schema_name,
                            table: target.table,
                            match_count: count,
                            generated_sql: select_sql,
                            error: None,
                        },
                    )
                }
                Err(err) => (
                    idx,
                    MagicSearchTableResult {
                        schema: schema_name,
                        table: target.table,
                        match_count: 0,
                        generated_sql: select_sql,
                        error: Some(err.to_string()),
                    },
                ),
            }
        });
    }

    let mut indexed_results = Vec::with_capacity(tables_searched);
    while let Some(res) = join_set.join_next().await {
        if let Ok(item) = res {
            indexed_results.push(item);
        }
    }
    indexed_results.sort_by_key(|(idx, _)| *idx);

    let mut results = Vec::with_capacity(indexed_results.len());
    let mut total_matches: u64 = 0;
    let mut tables_matched: usize = 0;

    for (_, item) in indexed_results {
        if item.match_count > 0 {
            total_matches = total_matches.saturating_add(item.match_count);
            tables_matched += 1;
        }
        results.push(item);
    }

    Ok(MagicSearchResponse {
        query: query_owned,
        mode,
        fast_mode,
        total_matches,
        tables_searched,
        tables_matched,
        duration_ms: start.elapsed().as_millis(),
        results,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_any_word_predicate_postgres_with_like_escaping() {
        let cols = vec!["name".to_string(), "email".to_string()];
        let sql = build_table_where_clause(
            EngineKind::Postgres,
            &cols,
            "100% O'Brien",
            MagicSearchMode::AnyWord,
            false,
        )
        .unwrap();

        assert!(sql.contains("CAST(\"name\" AS TEXT) ILIKE '%100!%%' ESCAPE '!'"));
        assert!(sql.contains("CAST(\"email\" AS TEXT) ILIKE '%O''Brien%' ESCAPE '!'"));
        assert!(sql.contains(") OR ("));
    }

    #[test]
    fn builds_all_words_predicate_mysql() {
        let cols = vec!["title".to_string(), "body".to_string()];
        let sql = build_table_where_clause(
            EngineKind::Mysql,
            &cols,
            "foo bar",
            MagicSearchMode::AllWords,
            false,
        )
        .unwrap();

        assert!(sql.contains("LOWER(CAST(`title` AS CHAR)) LIKE LOWER('%foo%') ESCAPE '!'"));
        assert!(sql.contains(") AND ("));
        assert!(sql.contains("LOWER(CAST(`body` AS CHAR)) LIKE LOWER('%bar%') ESCAPE '!'"));
    }

    #[test]
    fn builds_case_sensitive_sqlite_instr() {
        let cols = vec!["code".to_string()];
        let sql = build_table_where_clause(
            EngineKind::Sqlite,
            &cols,
            "ABC_123",
            MagicSearchMode::ExactPhrase,
            true,
        )
        .unwrap();

        assert_eq!(sql, "INSTR(CAST(\"code\" AS TEXT), 'ABC_123') > 0");
    }

    #[test]
    fn builds_exact_match_and_regex() {
        let cols = vec!["status".to_string()];
        let exact = build_table_where_clause(
            EngineKind::Postgres,
            &cols,
            "active",
            MagicSearchMode::ExactMatch,
            true,
        )
        .unwrap();
        assert_eq!(exact, "CAST(\"status\" AS TEXT) = 'active'");

        let regex = build_table_where_clause(
            EngineKind::Mysql,
            &cols,
            "^act.*",
            MagicSearchMode::Regex,
            false,
        )
        .unwrap();
        assert_eq!(regex, "CAST(`status` AS CHAR) REGEXP '^act.*'");
    }
}
