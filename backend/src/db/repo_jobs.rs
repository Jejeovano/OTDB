use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{error::AppError, security::crypto::CredentialVault};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobType {
    Migration,
    Copy,
    Backup,
    Restore,
    Recheck,
}

impl JobType {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobType::Migration => "migration",
            JobType::Copy => "copy",
            JobType::Backup => "backup",
            JobType::Restore => "restore",
            JobType::Recheck => "recheck",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "migration" => Ok(JobType::Migration),
            "copy" => Ok(JobType::Copy),
            "backup" => Ok(JobType::Backup),
            "restore" => Ok(JobType::Restore),
            "recheck" => Ok(JobType::Recheck),
            other => Err(AppError::Internal(format!("unknown job_type '{other}'"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    PausedError,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::PausedError => "paused_error",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "queued" => Ok(JobStatus::Queued),
            "running" => Ok(JobStatus::Running),
            "paused_error" => Ok(JobStatus::PausedError),
            "completed" => Ok(JobStatus::Completed),
            "failed" => Ok(JobStatus::Failed),
            "cancelled" => Ok(JobStatus::Cancelled),
            other => Err(AppError::Internal(format!("unknown job status '{other}'"))),
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobStatus::Completed | JobStatus::Failed | JobStatus::Cancelled
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckpointStatus {
    Pending,
    Copying,
    Verifying,
    Completed,
    Failed,
}

impl CheckpointStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CheckpointStatus::Pending => "pending",
            CheckpointStatus::Copying => "copying",
            CheckpointStatus::Verifying => "verifying",
            CheckpointStatus::Completed => "completed",
            CheckpointStatus::Failed => "failed",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "pending" => Ok(CheckpointStatus::Pending),
            "copying" => Ok(CheckpointStatus::Copying),
            "verifying" => Ok(CheckpointStatus::Verifying),
            "completed" => Ok(CheckpointStatus::Completed),
            "failed" => Ok(CheckpointStatus::Failed),
            other => Err(AppError::Internal(format!(
                "unknown checkpoint status '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub id: String,
    pub job_type: JobType,
    pub status: JobStatus,
    pub source_connection_id: Option<String>,
    pub target_connection_id: Option<String>,
    #[serde(default)]
    pub source_connection_name: Option<String>,
    #[serde(default)]
    pub source_database: Option<String>,
    #[serde(default)]
    pub target_connection_name: Option<String>,
    #[serde(default)]
    pub target_database: Option<String>,
    #[serde(default)]
    pub table_count: Option<i64>,
    pub config: JsonValue,
    pub summary: Option<JsonValue>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error_message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobCheckpointRecord {
    pub job_id: String,
    pub table_name: String,
    pub status: CheckpointStatus,
    pub last_pk_json: Option<JsonValue>,
    pub rows_processed: i64,
    pub rows_total_estimate: Option<i64>,
    pub verification_json: Option<JsonValue>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobLogRecord {
    pub id: i64,
    pub job_id: String,
    pub level: String,
    pub phase: String,
    pub table_name: Option<String>,
    pub message: String,
    pub meta_json: Option<JsonValue>,
    pub created_at: String,
}

#[derive(FromRow)]
struct JobRow {
    id: String,
    job_type: String,
    status: String,
    source_connection_id: Option<String>,
    target_connection_id: Option<String>,
    #[sqlx(default)]
    source_connection_name: Option<String>,
    #[sqlx(default)]
    source_connection_db: Option<String>,
    #[sqlx(default)]
    target_connection_name: Option<String>,
    #[sqlx(default)]
    target_connection_db: Option<String>,
    #[sqlx(default)]
    checkpoint_count: Option<i64>,
    config_json: String,
    summary_json: Option<String>,
    started_at: Option<String>,
    finished_at: Option<String>,
    error_message: Option<String>,
    created_at: String,
}

fn non_empty_str(val: Option<&JsonValue>) -> Option<String> {
    val.and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn decrypt_opt(
    val: Option<String>,
    vault: Option<&CredentialVault>,
) -> Result<Option<String>, AppError> {
    match (val, vault) {
        (Some(s), Some(v)) if !s.is_empty() => Ok(Some(v.decrypt_string_b64(&s)?)),
        (Some(s), _) if !s.is_empty() => Ok(Some(s)),
        _ => Ok(None),
    }
}

impl JobRow {
    fn into_record(self, vault: Option<&CredentialVault>) -> Result<JobRecord, AppError> {
        let decrypted_config = match vault {
            Some(v) => v.decrypt_string_b64(&self.config_json)?,
            None => self.config_json,
        };
        let config: JsonValue = serde_json::from_str(&decrypted_config)
            .map_err(|e| AppError::Internal(format!("invalid job config_json: {e}")))?;
        let summary: Option<JsonValue> = self
            .summary_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| AppError::Internal(format!("invalid job summary_json: {e}")))?;
        let error_message = decrypt_opt(self.error_message, vault)?;
        let source_connection_name = decrypt_opt(self.source_connection_name, vault)?;
        let source_connection_db = decrypt_opt(self.source_connection_db, vault)?;
        let target_connection_name = decrypt_opt(self.target_connection_name, vault)?;
        let target_connection_db = decrypt_opt(self.target_connection_db, vault)?;
        let source_database = non_empty_str(config.get("source_database")).or(source_connection_db);
        let target_database = non_empty_str(config.get("target_database"))
            .or(target_connection_db)
            .or_else(|| non_empty_str(config.get("target_schema")));
        let table_count = self
            .checkpoint_count
            .filter(|&c| c > 0)
            .or_else(|| {
                summary.as_ref().and_then(|s| {
                    s.get("tables_migrated")
                        .or_else(|| s.get("tables_copied"))
                        .and_then(|v| v.as_i64())
                })
            })
            .or_else(|| {
                config
                    .get("tables")
                    .and_then(|v| v.as_array())
                    .map(|arr| arr.len() as i64)
            });

        Ok(JobRecord {
            id: self.id,
            job_type: JobType::parse(&self.job_type)?,
            status: JobStatus::parse(&self.status)?,
            source_connection_id: self.source_connection_id,
            target_connection_id: self.target_connection_id,
            source_connection_name,
            source_database,
            target_connection_name,
            target_database,
            table_count,
            config,
            summary,
            started_at: self.started_at,
            finished_at: self.finished_at,
            error_message,
            created_at: self.created_at,
        })
    }
}

impl TryFrom<JobRow> for JobRecord {
    type Error = AppError;

    fn try_from(row: JobRow) -> Result<Self, Self::Error> {
        row.into_record(None)
    }
}

#[derive(FromRow)]
struct CheckpointRow {
    job_id: String,
    table_name: String,
    status: String,
    last_pk_json: Option<String>,
    rows_processed: i64,
    rows_total_estimate: Option<i64>,
    verification_json: Option<String>,
    updated_at: String,
}

impl TryFrom<CheckpointRow> for JobCheckpointRecord {
    type Error = AppError;

    fn try_from(row: CheckpointRow) -> Result<Self, Self::Error> {
        let last_pk_json = row
            .last_pk_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| AppError::Internal(format!("invalid last_pk_json: {e}")))?;
        let verification_json = row
            .verification_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| AppError::Internal(format!("invalid verification_json: {e}")))?;
        Ok(Self {
            job_id: row.job_id,
            table_name: row.table_name,
            status: CheckpointStatus::parse(&row.status)?,
            last_pk_json,
            rows_processed: row.rows_processed,
            rows_total_estimate: row.rows_total_estimate,
            verification_json,
            updated_at: row.updated_at,
        })
    }
}

#[derive(FromRow)]
struct LogRow {
    id: i64,
    job_id: String,
    level: String,
    phase: String,
    table_name: Option<String>,
    message: String,
    meta_json: Option<String>,
    created_at: String,
}

impl TryFrom<LogRow> for JobLogRecord {
    type Error = AppError;

    fn try_from(row: LogRow) -> Result<Self, Self::Error> {
        let meta_json = row
            .meta_json
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|e| AppError::Internal(format!("invalid log meta_json: {e}")))?;
        Ok(Self {
            id: row.id,
            job_id: row.job_id,
            level: row.level,
            phase: row.phase,
            table_name: row.table_name,
            message: row.message,
            meta_json,
            created_at: row.created_at,
        })
    }
}

#[derive(Clone)]
pub struct JobRepo {
    pool: SqlitePool,
}

impl JobRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn create_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        job_type: JobType,
        source_connection_id: Option<&str>,
        target_connection_id: Option<&str>,
        config: &JsonValue,
    ) -> Result<JobRecord, AppError> {
        let id = Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let config_json = serde_json::to_string(config)
            .map_err(|e| AppError::Internal(format!("failed to serialize job config: {e}")))?;
        let enc_config = vault.encrypt_string_b64(&config_json)?;

        sqlx::query(
            "INSERT INTO jobs (id, profile_id, job_type, status, source_connection_id, target_connection_id, config_json, created_at)
             VALUES (?1, ?2, ?3, 'queued', ?4, ?5, ?6, ?7)",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(job_type.as_str())
        .bind(source_connection_id)
        .bind(target_connection_id)
        .bind(&enc_config)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_job_for_profile(profile_id, vault, &id).await
    }

    pub async fn get_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        id: &str,
    ) -> Result<JobRecord, AppError> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT id, job_type, status, source_connection_id, target_connection_id, config_json, summary_json, started_at, finished_at, error_message, created_at
             FROM jobs WHERE id = ?1 AND profile_id = ?2",
        )
        .bind(id)
        .bind(profile_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("job '{id}' not found")))?;

        row.into_record(Some(vault))
    }

    pub async fn get_job(&self, id: &str) -> Result<JobRecord, AppError> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT id, job_type, status, source_connection_id, target_connection_id, config_json, summary_json, started_at, finished_at, error_message, created_at
             FROM jobs WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("job '{id}' not found")))?;

        JobRecord::try_from(row)
    }

    pub async fn list_jobs_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        limit: i64,
    ) -> Result<Vec<JobRecord>, AppError> {
        let rows = sqlx::query_as::<_, JobRow>(
            "SELECT j.id, j.job_type, j.status, j.source_connection_id, j.target_connection_id,
                    sc.name AS source_connection_name, sc.database_name AS source_connection_db,
                    tc.name AS target_connection_name, tc.database_name AS target_connection_db,
                    (SELECT COUNT(*) FROM job_checkpoints jc WHERE jc.job_id = j.id) AS checkpoint_count,
                    j.config_json, j.summary_json, j.started_at, j.finished_at, j.error_message, j.created_at
             FROM jobs j
             LEFT JOIN connections sc ON sc.id = j.source_connection_id
             LEFT JOIN connections tc ON tc.id = j.target_connection_id
             WHERE j.profile_id = ?1
             ORDER BY j.created_at DESC
             LIMIT ?2",
        )
        .bind(profile_id)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|r| r.into_record(Some(vault)))
            .collect()
    }

    pub async fn list_active_job_ids_for_profile(
        &self,
        profile_id: &str,
    ) -> Result<Vec<String>, AppError> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM jobs WHERE profile_id = ?1 AND status IN ('queued', 'running')",
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(ids)
    }

    pub async fn clear_terminal_jobs_for_profile(&self, profile_id: &str) -> Result<u64, AppError> {
        let res = sqlx::query(
            "DELETE FROM jobs WHERE profile_id = ?1 AND status IN ('completed', 'failed', 'cancelled')",
        )
        .bind(profile_id)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    pub async fn mark_running(&self, id: &str) -> Result<(), AppError> {
        let now = chrono::Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE jobs
             SET status = 'running',
                 started_at = COALESCE(started_at, ?1),
                 finished_at = NULL,
                 error_message = NULL
             WHERE id = ?2",
        )
        .bind(&now)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_status(
        &self,
        id: &str,
        status: JobStatus,
        summary: Option<&JsonValue>,
        error_message: Option<&str>,
    ) -> Result<(), AppError> {
        let now = chrono::Utc::now().to_rfc3339();
        let finished_at = if status != JobStatus::Queued && status != JobStatus::Running {
            Some(now.as_str())
        } else {
            None
        };
        let summary_json = summary
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Internal(format!("failed to serialize summary: {e}")))?;

        sqlx::query(
            "UPDATE jobs
             SET status = ?1,
                 summary_json = COALESCE(?2, summary_json),
                 finished_at = ?3,
                 error_message = ?4
             WHERE id = ?5",
        )
        .bind(status.as_str())
        .bind(summary_json)
        .bind(finished_at)
        .bind(error_message)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn upsert_checkpoint(
        &self,
        job_id: &str,
        table_name: &str,
        status: CheckpointStatus,
        last_pk_json: Option<&JsonValue>,
        rows_processed: i64,
        rows_total_estimate: Option<i64>,
    ) -> Result<(), AppError> {
        let now = chrono::Utc::now().to_rfc3339();
        let pk_str = last_pk_json
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Internal(format!("failed to serialize last_pk_json: {e}")))?;

        sqlx::query(
            "INSERT INTO job_checkpoints (job_id, table_name, status, last_pk_json, rows_processed, rows_total_estimate, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(job_id, table_name) DO UPDATE SET
                status = excluded.status,
                last_pk_json = excluded.last_pk_json,
                rows_processed = excluded.rows_processed,
                rows_total_estimate = COALESCE(excluded.rows_total_estimate, job_checkpoints.rows_total_estimate),
                updated_at = excluded.updated_at",
        )
        .bind(job_id)
        .bind(table_name)
        .bind(status.as_str())
        .bind(pk_str)
        .bind(rows_processed)
        .bind(rows_total_estimate)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_checkpoints(
        &self,
        job_id: &str,
    ) -> Result<Vec<JobCheckpointRecord>, AppError> {
        let rows = sqlx::query_as::<_, CheckpointRow>(
            "SELECT job_id, table_name, status, last_pk_json, rows_processed, rows_total_estimate, verification_json, updated_at
             FROM job_checkpoints
             WHERE job_id = ?1
             ORDER BY table_name ASC",
        )
        .bind(job_id)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(JobCheckpointRecord::try_from)
            .collect()
    }

    pub async fn update_checkpoint_verification(
        &self,
        job_id: &str,
        table_name: &str,
        verification: &JsonValue,
    ) -> Result<(), AppError> {
        let now = chrono::Utc::now().to_rfc3339();
        let ver_str = serde_json::to_string(verification)
            .map_err(|e| AppError::Internal(format!("failed to serialize verification: {e}")))?;
        sqlx::query(
            "UPDATE job_checkpoints SET verification_json = ?1, updated_at = ?2 WHERE job_id = ?3 AND table_name = ?4",
        )
        .bind(ver_str)
        .bind(&now)
        .bind(job_id)
        .bind(table_name)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn append_log(
        &self,
        job_id: &str,
        level: &str,
        phase: &str,
        table_name: Option<&str>,
        message: &str,
        meta: Option<&JsonValue>,
    ) -> Result<JobLogRecord, AppError> {
        let now = chrono::Utc::now().to_rfc3339();
        let meta_str = meta
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Internal(format!("failed to serialize log meta: {e}")))?;

        let result = sqlx::query(
            "INSERT INTO job_logs (job_id, level, phase, table_name, message, meta_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(job_id)
        .bind(level)
        .bind(phase)
        .bind(table_name)
        .bind(message)
        .bind(&meta_str)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        let id = result.last_insert_rowid();
        Ok(JobLogRecord {
            id,
            job_id: job_id.to_string(),
            level: level.to_string(),
            phase: phase.to_string(),
            table_name: table_name.map(ToString::to_string),
            message: message.to_string(),
            meta_json: meta.cloned(),
            created_at: now,
        })
    }

    pub async fn list_logs_since(
        &self,
        job_id: &str,
        after_id: i64,
    ) -> Result<Vec<JobLogRecord>, AppError> {
        let rows = sqlx::query_as::<_, LogRow>(
            "SELECT id, job_id, level, phase, table_name, message, meta_json, created_at
             FROM job_logs
             WHERE job_id = ?1 AND id > ?2
             ORDER BY id ASC
             LIMIT 1000",
        )
        .bind(job_id)
        .bind(after_id)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(JobLogRecord::try_from).collect()
    }
}
