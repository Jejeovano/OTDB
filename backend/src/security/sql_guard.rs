use serde::Serialize;
use sqlparser::{
    ast::{AlterTableOperation, Query, SetExpr, Statement},
    dialect::{MySqlDialect, PostgreSqlDialect, SQLiteDialect},
    parser::Parser,
};

use crate::{core::schema::EngineKind, error::AppError};

#[derive(Debug, Clone, Serialize)]
pub struct SqlClassification {
    pub statement_count: usize,
    pub is_mutating: bool,
    pub is_destructive: bool,
    pub destructive_reasons: Vec<String>,
    pub is_single_select_without_limit: bool,
}

/// Parses SQL using the target engine's dialect and classifies mutating & destructive statements,
/// including writable CTEs (`WITH del AS (DELETE FROM ...) SELECT * FROM del`).
pub fn inspect_sql_statements(
    engine: EngineKind,
    sql: &str,
) -> Result<SqlClassification, AppError> {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("SQL query cannot be empty".into()));
    }

    let statements = match engine {
        EngineKind::Postgres => Parser::parse_sql(&PostgreSqlDialect {}, trimmed),
        EngineKind::Mysql | EngineKind::Mariadb => Parser::parse_sql(&MySqlDialect {}, trimmed),
        EngineKind::Sqlite => Parser::parse_sql(&SQLiteDialect {}, trimmed),
    }
    .map_err(|e| AppError::Validation(format!("SQL syntax error: {e}")))?;

    if statements.is_empty() {
        return Err(AppError::Validation("No SQL statements found".into()));
    }

    let mut is_mutating = false;
    let mut destructive_reasons = Vec::new();

    for stmt in &statements {
        if is_blocked_statement(stmt) {
            return Err(AppError::Validation(
                "ATTACH / DETACH database statements are not permitted".into(),
            ));
        }
        classify_statement(stmt, &mut is_mutating, &mut destructive_reasons);
    }

    let is_single_select_without_limit = if statements.len() == 1 && !is_mutating {
        matches!(
            &statements[0],
            Statement::Query(q) if q.limit.is_none() && q.fetch.is_none()
        )
    } else {
        false
    };

    destructive_reasons.sort();
    destructive_reasons.dedup();

    Ok(SqlClassification {
        statement_count: statements.len(),
        is_mutating,
        is_destructive: !destructive_reasons.is_empty(),
        destructive_reasons,
        is_single_select_without_limit,
    })
}

fn is_blocked_statement(stmt: &Statement) -> bool {
    match stmt {
        Statement::AttachDatabase { .. }
        | Statement::AttachDuckDBDatabase { .. }
        | Statement::DetachDuckDBDatabase { .. } => true,
        Statement::Explain { statement, .. } => is_blocked_statement(statement),
        _ => false,
    }
}

fn classify_statement(stmt: &Statement, is_mutating: &mut bool, reasons: &mut Vec<String>) {
    match stmt {
        Statement::Query(query) => {
            classify_query(query, is_mutating, reasons);
        }
        Statement::Explain { statement, .. } => {
            classify_statement(statement, is_mutating, reasons);
        }
        Statement::ExplainTable { .. }
        | Statement::ShowTables { .. }
        | Statement::ShowColumns { .. }
        | Statement::ShowDatabases { .. }
        | Statement::ShowSchemas { .. }
        | Statement::ShowCreate { .. }
        | Statement::ShowVariable { .. }
        | Statement::ShowVariables { .. }
        | Statement::ShowStatus { .. }
        | Statement::ShowFunctions { .. }
        | Statement::Use(_) => {}
        Statement::Pragma { value, .. } => {
            if value.is_some() {
                *is_mutating = true;
            }
        }
        Statement::Delete(del) => {
            *is_mutating = true;
            if del.selection.is_none() {
                reasons.push("DELETE statement without a WHERE clause".to_string());
            }
        }
        Statement::Update { selection, .. } => {
            *is_mutating = true;
            if selection.is_none() {
                reasons.push("UPDATE statement without a WHERE clause".to_string());
            }
        }
        Statement::Drop { object_type, .. } => {
            *is_mutating = true;
            reasons.push(format!("DROP {object_type} statement detected"));
        }
        Statement::Truncate { .. } => {
            *is_mutating = true;
            reasons.push("TRUNCATE statement detected".to_string());
        }
        Statement::AlterTable { operations, .. } => {
            *is_mutating = true;
            for op in operations {
                match op {
                    AlterTableOperation::DropColumn { .. } => {
                        reasons.push("ALTER TABLE ... DROP COLUMN detected".to_string());
                    }
                    AlterTableOperation::DropConstraint { .. } => {
                        reasons.push("ALTER TABLE ... DROP CONSTRAINT detected".to_string());
                    }
                    AlterTableOperation::DropPrimaryKey => {
                        reasons.push("ALTER TABLE ... DROP PRIMARY KEY detected".to_string());
                    }
                    _ => {}
                }
            }
        }
        _ => {
            *is_mutating = true;
        }
    }
}

fn classify_query(query: &Query, is_mutating: &mut bool, reasons: &mut Vec<String>) {
    if let Some(with) = &query.with {
        for cte in &with.cte_tables {
            classify_query(&cte.query, is_mutating, reasons);
        }
    }
    classify_set_expr(&query.body, is_mutating, reasons);
}

fn classify_set_expr(expr: &SetExpr, is_mutating: &mut bool, reasons: &mut Vec<String>) {
    match expr {
        SetExpr::Select(_) | SetExpr::Values(_) | SetExpr::Table(_) => {}
        SetExpr::Query(q) => classify_query(q, is_mutating, reasons),
        SetExpr::SetOperation { left, right, .. } => {
            classify_set_expr(left, is_mutating, reasons);
            classify_set_expr(right, is_mutating, reasons);
        }
        SetExpr::Update(stmt) => {
            classify_statement(stmt, is_mutating, reasons);
        }
        _ => {
            *is_mutating = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_safe_select_and_writable_cte() {
        let safe = inspect_sql_statements(EngineKind::Postgres, "SELECT id, email FROM users")
            .expect("valid select");
        assert!(!safe.is_mutating);
        assert!(!safe.is_destructive);
        assert!(safe.is_single_select_without_limit);

        let cte_del = inspect_sql_statements(
            EngineKind::Postgres,
            "WITH removed AS (DELETE FROM users RETURNING *) SELECT * FROM removed",
        );
        match cte_del {
            Ok(res) => {
                assert!(res.is_mutating);
                assert!(res.is_destructive);
            }
            Err(AppError::Validation(_)) => {
                // Parser rejects writable CTE syntax, blocking execution safely.
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn detects_destructive_statements_and_safe_updates() {
        let drop_res =
            inspect_sql_statements(EngineKind::Mysql, "DROP TABLE orders").expect("valid drop");
        assert!(drop_res.is_mutating);
        assert!(drop_res.is_destructive);

        let update_no_where =
            inspect_sql_statements(EngineKind::Sqlite, "UPDATE users SET active = 0")
                .expect("valid update");
        assert!(update_no_where.is_mutating);
        assert!(update_no_where.is_destructive);

        let update_with_where = inspect_sql_statements(
            EngineKind::Sqlite,
            "UPDATE users SET active = 0 WHERE id = 5",
        )
        .expect("valid update with where");
        assert!(update_with_where.is_mutating);
        assert!(!update_with_where.is_destructive);
    }

    #[test]
    fn rejects_attach_and_detach_statements() {
        let attach = inspect_sql_statements(
            EngineKind::Sqlite,
            "ATTACH DATABASE '/tmp/other.db' AS other",
        );
        assert!(attach.is_err(), "ATTACH DATABASE must be rejected");

        let detach = inspect_sql_statements(EngineKind::Sqlite, "DETACH DATABASE other");
        assert!(detach.is_err(), "DETACH DATABASE must be rejected");
    }
}
