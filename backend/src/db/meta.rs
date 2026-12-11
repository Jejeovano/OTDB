use std::path::Path;

use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    SqlitePool,
};

use crate::error::AppError;

const INITIAL_SCHEMA_SQL: &str = include_str!("../../migrations/0001_otdb_meta.sql");
const APP_LOCK_SCHEMA_SQL: &str = include_str!("../../migrations/0002_app_lock.sql");
const ANALYSIS_REPORTS_SCHEMA_SQL: &str =
    include_str!("../../migrations/0003_analysis_reports.sql");

/// Initializes the embedded `otdb_meta.db` SQLite database in WAL mode,
/// applies the schema DDL, and marks any orphaned `running` jobs from a previous crash as `paused_error`.
pub async fn init_meta_pool(db_path: &Path) -> Result<SqlitePool, AppError> {
    if let Some(parent) = db_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::Config(format!("failed to create data directory: {e}")))?;
    }

    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(std::time::Duration::from_secs(10));

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;

    // Execute schema idempotently
    sqlx::raw_sql(INITIAL_SCHEMA_SQL).execute(&pool).await?;
    sqlx::raw_sql(APP_LOCK_SCHEMA_SQL).execute(&pool).await?;
    sqlx::raw_sql(ANALYSIS_REPORTS_SCHEMA_SQL)
        .execute(&pool)
        .await?;
    ensure_profile_id_columns(&pool).await?;
    ensure_connection_columns(&pool).await?;

    // Recover orphaned running jobs left behind by abrupt shutdowns
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE jobs
         SET status = 'paused_error',
             error_message = COALESCE(error_message, 'Process terminated unexpectedly; ready to resume from last checkpoint'),
             finished_at = ?1
         WHERE status = 'running'",
    )
    .bind(&now)
    .execute(&pool)
    .await?;

    seed_builtin_presets(&pool).await?;

    Ok(pool)
}

async fn seed_builtin_presets(pool: &SqlitePool) -> Result<(), AppError> {
    let now = chrono::Utc::now().to_rfc3339();
    let presets = [
        (
            "builtin-mysql-to-postgres",
            "MySQL / MariaDB → PostgreSQL (Standard)",
            "mysql",
            "postgres",
            r#"[{"source_family":"boolean","target_type":"BOOLEAN"},{"source_family":"tinyint_unsigned","target_type":"SMALLINT"},{"source_family":"int_unsigned","target_type":"BIGINT"},{"source_family":"bigint_unsigned","target_type":"NUMERIC(20,0)"},{"source_family":"datetime","target_type":"TIMESTAMP WITHOUT TIME ZONE"},{"source_family":"json","target_type":"JSONB"},{"source_family":"blob","target_type":"BYTEA"}]"#,
        ),
        (
            "builtin-postgres-to-mysql",
            "PostgreSQL → MySQL 8+ (Standard)",
            "postgres",
            "mysql",
            r#"[{"source_family":"boolean","target_type":"TINYINT(1)"},{"source_family":"uuid","target_type":"CHAR(36)"},{"source_family":"jsonb","target_type":"JSON"},{"source_family":"bytea","target_type":"LONGBLOB"},{"source_family":"timestamptz","target_type":"DATETIME(6)"},{"source_family":"text","target_type":"LONGTEXT"}]"#,
        ),
        (
            "builtin-postgres-to-sqlite",
            "PostgreSQL → SQLite (Portable)",
            "postgres",
            "sqlite",
            r#"[{"source_family":"boolean","target_type":"INTEGER"},{"source_family":"bigint","target_type":"INTEGER"},{"source_family":"decimal","target_type":"TEXT"},{"source_family":"jsonb","target_type":"TEXT"},{"source_family":"uuid","target_type":"TEXT"},{"source_family":"bytea","target_type":"BLOB"}]"#,
        ),
        (
            "builtin-sqlite-to-postgres",
            "SQLite → PostgreSQL (Standard)",
            "sqlite",
            "postgres",
            r#"[{"source_family":"integer","target_type":"BIGINT"},{"source_family":"real","target_type":"DOUBLE PRECISION"},{"source_family":"text","target_type":"TEXT"},{"source_family":"blob","target_type":"BYTEA"}]"#,
        ),
    ];

    for (id, name, src, dst, rules_json) in presets {
        sqlx::query(
            "INSERT INTO mapping_presets (id, name, source_engine, target_engine, is_builtin, rules_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7)
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(id)
        .bind(name)
        .bind(src)
        .bind(dst)
        .bind(rules_json)
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await?;
    }

    Ok(())
}

async fn ensure_profile_id_columns(pool: &SqlitePool) -> Result<(), AppError> {
    let tables = [
        "connections",
        "mapping_presets",
        "jobs",
        "backup_schedules",
        "backup_archives",
        "saved_snippets",
        "query_history",
        "audit_events",
        "analysis_reports",
    ];

    for table in tables {
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = 'profile_id'"
        ))
        .fetch_one(pool)
        .await?;

        if count == 0 {
            sqlx::query(&format!("ALTER TABLE {table} ADD COLUMN profile_id TEXT"))
                .execute(pool)
                .await?;
        }

        sqlx::query(&format!(
            "CREATE INDEX IF NOT EXISTS idx_{table}_profile_id ON {table}(profile_id)"
        ))
        .execute(pool)
        .await?;
    }

    Ok(())
}

async fn ensure_connection_columns(pool: &SqlitePool) -> Result<(), AppError> {
    let columns = [
        ("timezone", "TEXT"),
        ("ssh_host_key_sha256", "TEXT"),
        ("sort_order", "INTEGER NOT NULL DEFAULT 0"),
    ];
    for (col_name, col_type) in columns {
        let count: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM pragma_table_info('connections') WHERE name = '{col_name}'"
        ))
        .fetch_one(pool)
        .await?;

        if count == 0 {
            sqlx::query(&format!(
                "ALTER TABLE connections ADD COLUMN {col_name} {col_type}"
            ))
            .execute(pool)
            .await?;
        }
    }

    Ok(())
}
/// other profiles and built-in mapping presets intact.
pub async fn wipe_profile_data(pool: &SqlitePool, profile_id: &str) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;

    // jobs -> cascades to job_checkpoints and job_logs
    sqlx::query("DELETE FROM jobs WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM query_history WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM saved_snippets WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM backup_archives WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM backup_schedules WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM connections WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM mapping_presets WHERE profile_id = ?1 AND is_builtin = 0")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM audit_events WHERE profile_id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM vault_profiles WHERE id = ?1")
        .bind(profile_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}
