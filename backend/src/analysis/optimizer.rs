use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::{
    core::schema::EngineKind, drivers::DatabaseDriver, error::AppError,
    security::sql_guard::inspect_sql_statements,
};

#[derive(Debug, Clone, Deserialize)]
pub struct OptimizeExecuteRequest {
    pub connection_id: String,
    #[serde(default)]
    pub database_name: Option<String>,
    pub sql: String,
    #[serde(default)]
    pub confirm_destructive: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OptimizeResponse {
    pub executed: bool,
    pub sql: String,
    pub lock_risk: String,
    pub duration_ms: u128,
    pub message: String,
}

pub struct OptimizationAdvisor;

impl OptimizationAdvisor {
    pub fn classify_lock_risk(engine: EngineKind, sql: &str) -> (&'static str, bool, Vec<String>) {
        let uncommented: String = sql
            .lines()
            .filter(|line| !line.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        let upper = uncommented.trim().to_ascii_uppercase();
        let mut reasons = Vec::new();

        if upper.contains("VACUUM FULL") {
            reasons.push("VACUUM FULL acquires an exclusive table lock (ACCESS EXCLUSIVE)".into());
            return ("high", true, reasons);
        }
        if upper.contains("OPTIMIZE TABLE") {
            reasons.push("OPTIMIZE TABLE may rebuild the table and lock writes".into());
            return ("high", true, reasons);
        }
        if upper.starts_with("DROP INDEX") || upper.contains("DROP INDEX ") {
            if engine == EngineKind::Postgres && upper.contains("CONCURRENTLY") {
                reasons.push("DROP INDEX CONCURRENTLY removes an index".into());
                return ("low", true, reasons);
            }
            reasons.push("DROP INDEX removes an index and may lock table metadata".into());
            return ("high", true, reasons);
        }
        if upper.starts_with("CREATE INDEX")
            && !upper.contains("CONCURRENTLY")
            && engine != EngineKind::Sqlite
        {
            reasons.push("Non-concurrent CREATE INDEX may block writes during build".into());
            return ("high", true, reasons);
        }
        if upper == "VACUUM;" || upper == "VACUUM" {
            if engine == EngineKind::Sqlite {
                reasons.push(
                    "SQLite VACUUM rebuilds the database file under an exclusive lock".into(),
                );
                return ("high", true, reasons);
            }
            return ("low", false, reasons);
        }
        if upper.starts_with("ANALYZE") || upper.starts_with("PRAGMA OPTIMIZE") {
            return ("none", false, reasons);
        }

        (
            "low",
            true,
            vec!["DDL/maintenance statement modifies database state".into()],
        )
    }

    pub async fn execute_action(
        driver: &dyn DatabaseDriver,
        engine: EngineKind,
        is_read_only: bool,
        req: &OptimizeExecuteRequest,
    ) -> Result<OptimizeResponse, AppError> {
        if is_read_only {
            return Err(AppError::ReadOnlyViolation(
                "Cannot execute optimization or maintenance SQL on a Read-Only connection".into(),
            ));
        }

        let trimmed = req.sql.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation(
                "Optimization SQL cannot be empty".into(),
            ));
        }

        let classification = inspect_sql_statements(engine, trimmed)?;
        if classification.statement_count != 1 {
            return Err(AppError::Validation(
                "Optimization execution supports one statement at a time".into(),
            ));
        }

        let (lock_risk, needs_confirm, reasons) = Self::classify_lock_risk(engine, trimmed);
        if needs_confirm && !req.confirm_destructive {
            return Err(AppError::ConfirmationRequired {
                message: "This optimization/maintenance action modifies indexes or may acquire table locks. Confirm to execute.".into(),
                reasons,
            });
        }

        let started = Instant::now();
        driver.execute_ddl(trimmed).await?;
        let duration_ms = started.elapsed().as_millis();

        Ok(OptimizeResponse {
            executed: true,
            sql: trimmed.to_string(),
            lock_risk: lock_risk.to_string(),
            duration_ms,
            message: format!("Executed optimization statement in {duration_ms} ms"),
        })
    }
}
