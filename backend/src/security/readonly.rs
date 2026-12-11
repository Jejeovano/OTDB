use crate::{core::schema::EngineKind, error::AppError};

/// Enforces `is_read_only` connection locks before executing mutating queries, DDL, restores, or target writes.
#[allow(dead_code)]
pub fn enforce_writable_connection(
    connection_name: &str,
    is_read_only: bool,
    operation: &str,
) -> Result<(), AppError> {
    if is_read_only {
        return Err(AppError::ReadOnlyViolation(format!(
            "Connection '{connection_name}' is marked read-only; '{operation}' is blocked."
        )));
    }
    Ok(())
}

/// Returns the session-level SQL statement used to enforce read-only transactions on the target engine.
pub fn read_only_session_init_sql(engine: EngineKind) -> Option<&'static str> {
    match engine {
        EngineKind::Postgres => Some("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY"),
        EngineKind::Mysql | EngineKind::Mariadb => Some("SET SESSION transaction_read_only = 1"),
        EngineKind::Sqlite => None, // Enforced at open time via SqliteConnectOptions::read_only(true)
    }
}
