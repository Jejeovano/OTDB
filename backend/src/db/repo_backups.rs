use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{error::AppError, security::crypto::CredentialVault};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupScheduleRecord {
    pub id: String,
    pub name: String,
    pub connection_id: String,
    pub database_name: String,
    pub cron_expr: String,
    pub retention_count: i64,
    pub config_json: JsonValue,
    pub webhook_url: Option<String>,
    pub has_webhook_secret: bool,
    pub enabled: bool,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateScheduleInput {
    pub name: String,
    pub connection_id: String,
    pub database_name: String,
    pub cron_expr: String,
    #[serde(default = "default_retention")]
    pub retention_count: i64,
    #[serde(default = "default_config_json")]
    pub config_json: JsonValue,
    pub webhook_url: Option<String>,
    pub webhook_secret: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateScheduleInput {
    pub name: String,
    pub connection_id: String,
    pub database_name: String,
    pub cron_expr: String,
    #[serde(default = "default_retention")]
    pub retention_count: i64,
    #[serde(default = "default_config_json")]
    pub config_json: JsonValue,
    pub webhook_url: Option<String>,
    pub webhook_secret: Option<String>,
    #[serde(default)]
    pub clear_webhook_secret: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_retention() -> i64 {
    7
}

fn default_true() -> bool {
    true
}

fn default_config_json() -> JsonValue {
    serde_json::json!({ "format": "otdb_tar_gz", "mode": "full" })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupArchiveRecord {
    pub id: String,
    pub schedule_id: Option<String>,
    pub job_id: Option<String>,
    pub connection_id: Option<String>,
    pub engine: String,
    pub database_name: String,
    pub format: String,
    pub mode: String,
    pub file_name: String,
    pub file_path: String,
    pub size_bytes: i64,
    pub sha256_hex: String,
    pub manifest: JsonValue,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct CreateArchiveInput {
    pub id: String,
    pub schedule_id: Option<String>,
    pub job_id: Option<String>,
    pub connection_id: Option<String>,
    pub engine: String,
    pub database_name: String,
    pub format: String,
    pub mode: String,
    pub file_name: String,
    pub file_path: String,
    pub size_bytes: i64,
    pub sha256_hex: String,
    pub manifest: JsonValue,
}

#[derive(Debug, FromRow)]
struct ScheduleRow {
    id: String,
    name: String,
    connection_id: String,
    database_name: String,
    cron_expr: String,
    retention_count: i64,
    config_json: String,
    webhook_url: Option<String>,
    encrypted_webhook_secret: Option<Vec<u8>>,
    enabled: bool,
    last_run_at: Option<String>,
    next_run_at: Option<String>,
    created_at: String,
    updated_at: String,
}

impl ScheduleRow {
    fn into_record(self) -> BackupScheduleRecord {
        let config_json =
            serde_json::from_str(&self.config_json).unwrap_or_else(|_| serde_json::json!({}));
        BackupScheduleRecord {
            id: self.id,
            name: self.name,
            connection_id: self.connection_id,
            database_name: self.database_name,
            cron_expr: self.cron_expr,
            retention_count: self.retention_count,
            config_json,
            webhook_url: self.webhook_url,
            has_webhook_secret: self
                .encrypted_webhook_secret
                .as_ref()
                .is_some_and(|b| !b.is_empty()),
            enabled: self.enabled,
            last_run_at: self.last_run_at,
            next_run_at: self.next_run_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct ArchiveRow {
    id: String,
    schedule_id: Option<String>,
    job_id: Option<String>,
    connection_id: Option<String>,
    engine: String,
    database_name: String,
    format: String,
    mode: String,
    file_name: String,
    file_path: String,
    size_bytes: i64,
    sha256_hex: String,
    manifest_json: String,
    created_at: String,
}

impl ArchiveRow {
    fn into_record(self) -> BackupArchiveRecord {
        let manifest =
            serde_json::from_str(&self.manifest_json).unwrap_or_else(|_| serde_json::json!({}));
        BackupArchiveRecord {
            id: self.id,
            schedule_id: self.schedule_id,
            job_id: self.job_id,
            connection_id: self.connection_id,
            engine: self.engine,
            database_name: self.database_name,
            format: self.format,
            mode: self.mode,
            file_name: self.file_name,
            file_path: self.file_path,
            size_bytes: self.size_bytes,
            sha256_hex: self.sha256_hex,
            manifest,
            created_at: self.created_at,
        }
    }
}

#[derive(Clone)]
pub struct BackupRepo {
    pool: SqlitePool,
    vault: CredentialVault,
}

impl BackupRepo {
    pub fn new(pool: SqlitePool, vault: CredentialVault) -> Self {
        Self { pool, vault }
    }

    pub async fn list_schedules_for_profile(
        &self,
        profile_id: &str,
    ) -> Result<Vec<BackupScheduleRecord>, AppError> {
        let rows: Vec<ScheduleRow> = sqlx::query_as(
            r#"
            SELECT s.id, s.name, s.connection_id, s.database_name, s.cron_expr, s.retention_count,
                   s.config_json, s.webhook_url, s.encrypted_webhook_secret, s.enabled,
                   s.last_run_at, s.next_run_at, s.created_at, s.updated_at
            FROM backup_schedules s
            JOIN connections c ON c.id = s.connection_id
            WHERE c.profile_id = ?1 OR c.profile_id IS NULL
            ORDER BY s.created_at DESC
            "#,
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ScheduleRow::into_record).collect())
    }

    pub async fn list_all_enabled_schedules(&self) -> Result<Vec<BackupScheduleRecord>, AppError> {
        let rows: Vec<ScheduleRow> = sqlx::query_as(
            r#"
            SELECT id, name, connection_id, database_name, cron_expr, retention_count,
                   config_json, webhook_url, encrypted_webhook_secret, enabled,
                   last_run_at, next_run_at, created_at, updated_at
            FROM backup_schedules
            WHERE enabled = 1
            ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ScheduleRow::into_record).collect())
    }

    pub async fn get_schedule(&self, id: &str) -> Result<BackupScheduleRecord, AppError> {
        let row: ScheduleRow = sqlx::query_as(
            r#"
            SELECT id, name, connection_id, database_name, cron_expr, retention_count,
                   config_json, webhook_url, encrypted_webhook_secret, enabled,
                   last_run_at, next_run_at, created_at, updated_at
            FROM backup_schedules
            WHERE id = ?1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Backup schedule '{id}' not found")))?;
        Ok(row.into_record())
    }

    pub async fn get_webhook_secret(&self, schedule_id: &str) -> Result<Option<String>, AppError> {
        let row: Option<(Option<Vec<u8>>,)> =
            sqlx::query_as("SELECT encrypted_webhook_secret FROM backup_schedules WHERE id = ?1")
                .bind(schedule_id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((Some(blob),)) = row else {
            return Ok(None);
        };
        if blob.is_empty() {
            return Ok(None);
        }
        let plain = self.vault.decrypt(&blob)?;
        Ok(Some(String::from_utf8_lossy(&plain).to_string()))
    }

    pub async fn create_schedule(
        &self,
        input: CreateScheduleInput,
    ) -> Result<BackupScheduleRecord, AppError> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let config_str = serde_json::to_string(&input.config_json)
            .map_err(|e| AppError::Validation(format!("Invalid schedule config_json: {e}")))?;
        let encrypted_secret = match input.webhook_secret.as_deref().filter(|s| !s.is_empty()) {
            Some(sec) => Some(self.vault.encrypt(sec.as_bytes())?),
            None => None,
        };

        sqlx::query(
            r#"
            INSERT INTO backup_schedules (
                id, name, connection_id, database_name, cron_expr, retention_count,
                config_json, webhook_url, encrypted_webhook_secret, enabled,
                created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            "#,
        )
        .bind(&id)
        .bind(input.name.trim())
        .bind(&input.connection_id)
        .bind(input.database_name.trim())
        .bind(input.cron_expr.trim())
        .bind(input.retention_count.max(1))
        .bind(&config_str)
        .bind(
            input
                .webhook_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        )
        .bind(encrypted_secret)
        .bind(input.enabled)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_schedule(&id).await
    }

    pub async fn update_schedule(
        &self,
        id: &str,
        input: UpdateScheduleInput,
    ) -> Result<BackupScheduleRecord, AppError> {
        let existing: Option<(Option<Vec<u8>>,)> =
            sqlx::query_as("SELECT encrypted_webhook_secret FROM backup_schedules WHERE id = ?1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((existing_secret,)) = existing else {
            return Err(AppError::NotFound(format!(
                "Backup schedule '{id}' not found"
            )));
        };

        let next_secret = if input.clear_webhook_secret {
            None
        } else if let Some(sec) = input.webhook_secret.as_deref().filter(|s| !s.is_empty()) {
            Some(self.vault.encrypt(sec.as_bytes())?)
        } else {
            existing_secret
        };

        let now = Utc::now().to_rfc3339();
        let config_str = serde_json::to_string(&input.config_json)
            .map_err(|e| AppError::Validation(format!("Invalid schedule config_json: {e}")))?;

        sqlx::query(
            r#"
            UPDATE backup_schedules
            SET name = ?1, connection_id = ?2, database_name = ?3, cron_expr = ?4,
                retention_count = ?5, config_json = ?6, webhook_url = ?7,
                encrypted_webhook_secret = ?8, enabled = ?9, updated_at = ?10
            WHERE id = ?11
            "#,
        )
        .bind(input.name.trim())
        .bind(&input.connection_id)
        .bind(input.database_name.trim())
        .bind(input.cron_expr.trim())
        .bind(input.retention_count.max(1))
        .bind(&config_str)
        .bind(
            input
                .webhook_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        )
        .bind(next_secret)
        .bind(input.enabled)
        .bind(&now)
        .bind(id)
        .execute(&self.pool)
        .await?;

        self.get_schedule(id).await
    }

    pub async fn touch_schedule_run(
        &self,
        id: &str,
        last_run_at: &str,
        next_run_at: Option<&str>,
    ) -> Result<(), AppError> {
        sqlx::query(
            "UPDATE backup_schedules SET last_run_at = ?1, next_run_at = ?2, updated_at = ?1 WHERE id = ?3",
        )
        .bind(last_run_at)
        .bind(next_run_at)
        .bind(id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn delete_schedule(&self, id: &str) -> Result<(), AppError> {
        let res = sqlx::query("DELETE FROM backup_schedules WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "Backup schedule '{id}' not found"
            )));
        }
        Ok(())
    }

    pub async fn insert_archive(
        &self,
        input: CreateArchiveInput,
    ) -> Result<BackupArchiveRecord, AppError> {
        let now = Utc::now().to_rfc3339();
        let manifest_json =
            serde_json::to_string(&input.manifest).unwrap_or_else(|_| "{}".to_string());
        sqlx::query(
            r#"
            INSERT INTO backup_archives (
                id, schedule_id, job_id, connection_id, engine, database_name,
                format, mode, file_name, file_path, size_bytes, sha256_hex, manifest_json, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            "#,
        )
        .bind(&input.id)
        .bind(&input.schedule_id)
        .bind(&input.job_id)
        .bind(&input.connection_id)
        .bind(&input.engine)
        .bind(&input.database_name)
        .bind(&input.format)
        .bind(&input.mode)
        .bind(&input.file_name)
        .bind(&input.file_path)
        .bind(input.size_bytes)
        .bind(&input.sha256_hex)
        .bind(&manifest_json)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_archive(&input.id).await
    }

    pub async fn list_archives_for_profile(
        &self,
        profile_id: &str,
    ) -> Result<Vec<BackupArchiveRecord>, AppError> {
        let rows: Vec<ArchiveRow> = sqlx::query_as(
            r#"
            SELECT a.id, a.schedule_id, a.job_id, a.connection_id, a.engine, a.database_name,
                   a.format, a.mode, a.file_name, a.file_path, a.size_bytes, a.sha256_hex,
                   a.manifest_json, a.created_at
            FROM backup_archives a
            LEFT JOIN connections c ON c.id = a.connection_id
            WHERE a.connection_id IS NULL OR c.profile_id = ?1 OR c.profile_id IS NULL
            ORDER BY a.created_at DESC
            "#,
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ArchiveRow::into_record).collect())
    }

    pub async fn get_archive(&self, id: &str) -> Result<BackupArchiveRecord, AppError> {
        let row: ArchiveRow = sqlx::query_as(
            r#"
            SELECT id, schedule_id, job_id, connection_id, engine, database_name,
                   format, mode, file_name, file_path, size_bytes, sha256_hex,
                   manifest_json, created_at
            FROM backup_archives
            WHERE id = ?1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Backup archive '{id}' not found")))?;
        Ok(row.into_record())
    }

    pub async fn list_archives_for_schedule(
        &self,
        schedule_id: &str,
    ) -> Result<Vec<BackupArchiveRecord>, AppError> {
        let rows: Vec<ArchiveRow> = sqlx::query_as(
            r#"
            SELECT id, schedule_id, job_id, connection_id, engine, database_name,
                   format, mode, file_name, file_path, size_bytes, sha256_hex,
                   manifest_json, created_at
            FROM backup_archives
            WHERE schedule_id = ?1
            ORDER BY created_at DESC
            "#,
        )
        .bind(schedule_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(ArchiveRow::into_record).collect())
    }

    pub async fn delete_archive(&self, id: &str) -> Result<(), AppError> {
        let res = sqlx::query("DELETE FROM backup_archives WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "Backup archive '{id}' not found"
            )));
        }
        Ok(())
    }
}
