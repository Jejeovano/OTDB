pub mod health_monitor;
pub mod mysql;
pub mod postgres;
pub mod sqlite;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::{
    core::{
        schema::{EngineKind, NormalizedSchema},
        value::{CanonicalRow, CanonicalValue},
    },
    db::repo_connections::ResolvedConnection,
    error::AppError,
    security::{
        request_guard::SqlitePathPolicy,
        ssh_tunnel::{SshAuth, SshTunnelConfig, SshTunnelHandle, TunnelManager},
    },
};

use self::{mysql::MySqlMariaDriver, postgres::PostgresDriver, sqlite::SqliteDriver};

#[derive(Debug, Clone, Serialize)]
pub struct QueryColumnMeta {
    pub name: String,
    pub type_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DriverQueryOutput {
    pub columns: Vec<QueryColumnMeta>,
    pub rows: Vec<CanonicalRow>,
    pub rows_affected: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferOptions {
    #[serde(default = "default_true")]
    pub use_transaction: bool,
    /// Commit every N rows (None or Some(0) = single transaction per table when use_transaction is true).
    #[serde(default = "default_commit_every")]
    pub commit_every_rows: Option<usize>,
    #[serde(default)]
    pub disable_foreign_keys: bool,
    #[serde(default = "default_true")]
    pub defer_constraints: bool,
    /// When true, checks already-migrated rows (`pk <= last_pk`) for updates and upserts them before continuing.
    #[serde(default)]
    pub transaction_check: bool,
}

fn default_true() -> bool {
    true
}

fn default_commit_every() -> Option<usize> {
    Some(10_000)
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self {
            use_transaction: true,
            commit_every_rows: Some(10_000),
            disable_foreign_keys: false,
            defer_constraints: true,
            transaction_check: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum InsertMode<'a> {
    Insert,
    IgnoreConflicts,
    Upsert { pk_columns: &'a [String] },
}

/// Pinned-connection write session supporting explicit transactions, commit intervals, and FK toggles.
#[async_trait]
pub trait WriteSession: Send {
    async fn begin_tx(&mut self) -> Result<(), AppError>;
    async fn insert_batch(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        mode: InsertMode<'_>,
    ) -> Result<u64, AppError>;
    async fn commit(&mut self) -> Result<(), AppError>;
    async fn rollback(&mut self) -> Result<(), AppError>;
    async fn finish(self: Box<Self>) -> Result<(), AppError>;
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TableTelemetry {
    pub schema: String,
    pub table: String,
    pub data_bytes: Option<i64>,
    pub index_bytes: Option<i64>,
    pub total_bytes: Option<i64>,
    pub dead_tuples_or_free_bytes: Option<i64>,
    pub live_tuples_or_rows: Option<i64>,
    pub seq_scans: Option<i64>,
    pub idx_scans: Option<i64>,
    pub last_analyzed_at: Option<String>,
    pub last_vacuumed_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexTelemetry {
    pub schema: String,
    pub table: String,
    pub index_name: String,
    pub scans: Option<i64>,
    pub size_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityNotice {
    pub capability: String,
    pub available: bool,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnalysisTelemetry {
    pub tables: Vec<TableTelemetry>,
    pub indexes: Vec<IndexTelemetry>,
    pub notices: Vec<CapabilityNotice>,
    pub database_freelist_bytes: Option<i64>,
    pub database_total_bytes: Option<i64>,
}

#[async_trait]
pub trait DatabaseDriver: Send + Sync {
    /// Verifies connectivity and returns the database server version string.
    async fn ping(&self) -> Result<String, AppError>;

    /// Introspects catalogs into an engine-neutral `NormalizedSchema` representation.
    async fn introspect_schema(&self, connection_id: &str) -> Result<NormalizedSchema, AppError>;

    /// Executes a SQL statement or batch, returning decoded rows up to `max_rows` (0 = unlimited).
    async fn execute_query(
        &self,
        sql: &str,
        max_rows: usize,
    ) -> Result<DriverQueryOutput, AppError>;

    /// Executes a DDL or administrative SQL script (multiple statements supported).
    async fn execute_ddl(&self, sql: &str) -> Result<(), AppError>;

    /// Executes a DDL script with foreign key checks temporarily disabled on the session.
    async fn execute_ddl_no_fk(&self, sql: &str) -> Result<(), AppError> {
        self.execute_ddl(sql).await
    }

    /// Counts rows matching an optional WHERE clause.
    async fn count_rows(
        &self,
        schema: Option<&str>,
        table: &str,
        where_clause: Option<&str>,
    ) -> Result<i64, AppError>;

    /// Reads a keyset-paginated (or full keyless) batch of rows in `columns` order.
    #[allow(clippy::too_many_arguments)]
    async fn read_table_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        pk_columns: &[String],
        last_pk_values: Option<&[CanonicalValue]>,
        where_clause: Option<&str>,
        batch_size: usize,
    ) -> Result<Vec<Vec<CanonicalValue>>, AppError>;

    /// Reads already-migrated rows (`pk <= max_pk_values` and optional `updated_at >= updated_since`) for transaction_check delta sync.
    #[allow(clippy::too_many_arguments)]
    async fn read_updated_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        pk_columns: &[String],
        last_pk_values: Option<&[CanonicalValue]>,
        max_pk_values: &[CanonicalValue],
        updated_at_column: Option<&str>,
        updated_since: Option<&str>,
        where_clause: Option<&str>,
        batch_size: usize,
    ) -> Result<Vec<Vec<CanonicalValue>>, AppError>;

    /// Opens a pinned-connection `WriteSession` for transactional batch loading.
    async fn begin_write_session(
        &self,
        options: &TransferOptions,
    ) -> Result<Box<dyn WriteSession>, AppError>;

    /// Bulk-inserts a batch of rows into the target table inside a transaction.
    #[allow(dead_code)]
    async fn bulk_insert_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        ignore_conflicts: bool,
    ) -> Result<u64, AppError>;

    /// Synchronizes auto-increment / sequence high-water marks after loading data.
    async fn sync_sequences(
        &self,
        schema: Option<&str>,
        table: &str,
        pk_col: Option<&str>,
    ) -> Result<(), AppError>;

    /// Explicitly sets the next auto-increment / sequence value for a table column.
    async fn set_auto_increment(
        &self,
        schema: Option<&str>,
        table: &str,
        column: Option<&str>,
        next_value: i64,
    ) -> Result<(), AppError>;

    /// Truncates all user tables in the introspected schema while preserving structure.
    async fn truncate_all_tables(&self, schema: &NormalizedSchema) -> Result<usize, AppError>;

    /// Drops all user objects (tables, views, sequences, routines, triggers, events) in the introspected schema.
    async fn empty_database(&self, schema: &NormalizedSchema) -> Result<usize, AppError>;

    /// Collects read-only storage, bloat, index usage, and statistics telemetry for analysis.
    async fn collect_analysis_telemetry(
        &self,
        _schema: &NormalizedSchema,
    ) -> Result<AnalysisTelemetry, AppError> {
        Ok(AnalysisTelemetry::default())
    }

    /// Executes an EXPLAIN / EXPLAIN ANALYZE statement inside a `BEGIN ... ROLLBACK` block
    /// on a single pinned connection so mutating DML queries leave zero side effects.
    async fn execute_explain_rolled_back(
        &self,
        explain_sql: &str,
    ) -> Result<DriverQueryOutput, AppError> {
        self.execute_query(explain_sql, 0).await
    }
}

/// Active driver wrapper keeping any underlying SSH tunnel alive for the lifetime of the handle.
pub struct ConnectedDriver {
    pub driver: Box<dyn DatabaseDriver>,
    _tunnel: Option<SshTunnelHandle>,
}

#[derive(Clone)]
pub struct DriverRegistry {
    tunnel_manager: TunnelManager,
    sqlite_policy: SqlitePathPolicy,
    meta_pool: SqlitePool,
}

impl DriverRegistry {
    pub fn new(
        tunnel_manager: TunnelManager,
        sqlite_policy: SqlitePathPolicy,
        meta_pool: SqlitePool,
    ) -> Self {
        Self {
            tunnel_manager,
            sqlite_policy,
            meta_pool,
        }
    }

    /// Opens an optional SSH tunnel and constructs a live `DatabaseDriver` for the resolved connection.
    pub async fn connect(&self, conn: &ResolvedConnection) -> Result<ConnectedDriver, AppError> {
        let mut effective_host = conn.host.clone().unwrap_or_else(|| "127.0.0.1".into());
        let mut effective_port = conn
            .port
            .or_else(|| conn.engine.default_port())
            .unwrap_or(0);

        let mut tunnel_handle: Option<SshTunnelHandle> = None;

        if conn.ssh_enabled && conn.engine != EngineKind::Sqlite {
            let ssh_host = conn
                .ssh_host
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    AppError::Validation("SSH tunnel enabled without ssh_host".into())
                })?;
            let ssh_port = conn.ssh_port.unwrap_or(22);
            let ssh_username = conn
                .ssh_username
                .clone()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| {
                    AppError::Validation("SSH tunnel enabled without ssh_username".into())
                })?;

            let auth = match conn.ssh_auth_kind.as_deref() {
                Some("private_key") => {
                    let pem = conn.ssh_private_key.clone().ok_or_else(|| {
                        AppError::Validation("SSH private_key auth requires ssh_private_key".into())
                    })?;
                    SshAuth::PrivateKey {
                        pem,
                        passphrase: conn.ssh_passphrase.clone(),
                    }
                }
                _ => {
                    let pw = conn.ssh_password.clone().ok_or_else(|| {
                        AppError::Validation("SSH password auth requires ssh_password".into())
                    })?;
                    SshAuth::Password(pw)
                }
            };

            let handle = self
                .tunnel_manager
                .open_tunnel(SshTunnelConfig {
                    ssh_host,
                    ssh_port,
                    ssh_username,
                    auth,
                    remote_host: effective_host,
                    remote_port: effective_port,
                    expected_host_key_sha256: conn.ssh_host_key_sha256.clone(),
                })
                .await?;

            // Trust-on-first-use: persist the observed host key fingerprint when none is pinned yet.
            if conn.ssh_host_key_sha256.is_none() {
                if let Some(fp) = &handle.host_key_sha256 {
                    let _ = sqlx::query(
                        "UPDATE connections SET ssh_host_key_sha256 = ?1 WHERE id = ?2 AND ssh_host_key_sha256 IS NULL",
                    )
                    .bind(fp)
                    .bind(&conn.id)
                    .execute(&self.meta_pool)
                    .await;
                }
            }

            effective_host = "127.0.0.1".to_string();
            effective_port = handle.local_port;
            tunnel_handle = Some(handle);
        }

        let driver: Box<dyn DatabaseDriver> = match conn.engine {
            EngineKind::Postgres => {
                Box::new(PostgresDriver::connect(conn, &effective_host, effective_port).await?)
            }
            EngineKind::Mysql | EngineKind::Mariadb => {
                Box::new(MySqlMariaDriver::connect(conn, &effective_host, effective_port).await?)
            }
            EngineKind::Sqlite => Box::new(SqliteDriver::connect(conn, &self.sqlite_policy).await?),
        };

        Ok(ConnectedDriver {
            driver,
            _tunnel: tunnel_handle,
        })
    }
}
