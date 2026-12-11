use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;

use crate::{
    backup::{
        archive::{ArchiveWriter, BackupJobConfig},
        restore::{RestoreJobConfig, SafeRestoreWorker},
    },
    copy::cloner::{CopyJobConfig, SameEngineCloner},
    core::value::CanonicalValue,
    db::{
        repo_backups::BackupRepo,
        repo_connections::ConnectionRepo,
        repo_jobs::{CheckpointStatus, JobLogRecord, JobRecord, JobRepo, JobStatus, JobType},
        repo_presets::PresetRepo,
    },
    drivers::DriverRegistry,
    error::AppError,
    extensions::ExtensionRegistry,
    migration::{
        planner::MigrationPlanRequest,
        recheck::{RecheckJobRequest, RecheckVerifier},
        worker::MigrationWorker,
    },
    security::{crypto::CredentialVault, readonly::enforce_writable_connection},
};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum JobSseEvent {
    Status {
        job_id: String,
        status: JobStatus,
        error_message: Option<String>,
    },
    Progress {
        job_id: String,
        table_name: String,
        status: CheckpointStatus,
        rows_processed: i64,
        rows_total_estimate: Option<i64>,
        rows_per_sec: f64,
        eta_seconds: Option<u64>,
    },
    Log(JobLogRecord),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Pause,
    Cancel,
}

struct JobControlEntry {
    token: CancellationToken,
    stop_reason: Arc<RwLock<Option<StopReason>>>,
    abort_handle: Option<tokio::task::AbortHandle>,
}

#[derive(Clone)]
pub struct JobManager {
    pub jobs: JobRepo,
    pub connections: ConnectionRepo,
    pub presets: PresetRepo,
    pub drivers: DriverRegistry,
    pub backups: BackupRepo,
    pub extensions: ExtensionRegistry,
    pub data_dir: PathBuf,
    pub system_vault: CredentialVault,
    channels: Arc<RwLock<HashMap<String, broadcast::Sender<JobSseEvent>>>>,
    tokens: Arc<RwLock<HashMap<String, JobControlEntry>>>,
}

impl JobManager {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        jobs: JobRepo,
        connections: ConnectionRepo,
        presets: PresetRepo,
        drivers: DriverRegistry,
        backups: BackupRepo,
        extensions: ExtensionRegistry,
        data_dir: PathBuf,
        system_vault: CredentialVault,
    ) -> Self {
        Self {
            jobs,
            connections,
            presets,
            drivers,
            backups,
            extensions,
            data_dir,
            system_vault,
            channels: Arc::new(RwLock::new(HashMap::new())),
            tokens: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    pub async fn subscribe(&self, job_id: &str) -> broadcast::Receiver<JobSseEvent> {
        let mut map = self.channels.write().await;
        let tx = map
            .entry(job_id.to_string())
            .or_insert_with(|| broadcast::channel(256).0);
        tx.subscribe()
    }

    pub async fn emit(&self, job_id: &str, event: JobSseEvent) {
        let map = self.channels.read().await;
        if let Some(tx) = map.get(job_id) {
            let _ = tx.send(event);
        }
    }

    pub async fn log_and_emit(
        &self,
        job_id: &str,
        level: &str,
        phase: &str,
        table_name: Option<&str>,
        message: &str,
        meta: Option<&JsonValue>,
    ) {
        if let Ok(rec) = self
            .jobs
            .append_log(job_id, level, phase, table_name, message, meta)
            .await
        {
            self.emit(job_id, JobSseEvent::Log(rec)).await;
        }
    }

    pub fn with_vault(&self, vault: CredentialVault) -> Self {
        Self {
            jobs: self.jobs.clone(),
            connections: self.connections.with_vault(vault),
            presets: self.presets.clone(),
            drivers: self.drivers.clone(),
            backups: self.backups.clone(),
            extensions: self.extensions.clone(),
            data_dir: self.data_dir.clone(),
            system_vault: self.system_vault.clone(),
            channels: self.channels.clone(),
            tokens: self.tokens.clone(),
        }
    }

    pub async fn cancel_jobs_for_profile(&self, profile_id: &str) {
        if let Ok(ids) = self.jobs.list_active_job_ids_for_profile(profile_id).await {
            let tokens = self.tokens.read().await;
            for id in ids {
                if let Some(entry) = tokens.get(&id) {
                    *entry.stop_reason.write().await = Some(StopReason::Cancel);
                    entry.token.cancel();
                    if let Some(abort_handle) = &entry.abort_handle {
                        abort_handle.abort();
                    }
                }
            }
        }
    }

    pub async fn start_migration_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        req: MigrationPlanRequest,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let _source = scoped
            .connections
            .get_resolved_for_profile(profile_id, &req.source_connection_id)
            .await?;
        let target = scoped
            .connections
            .get_resolved_for_profile(profile_id, &req.target_connection_id)
            .await?;
        enforce_writable_connection(&target.name, target.is_read_only, "migration target")?;
        if let Some(pid) = req.preset_id.as_deref().filter(|s| !s.trim().is_empty()) {
            scoped.presets.get_for_profile(profile_id, pid).await?;
        }

        let config = serde_json::to_value(&req).map_err(|e| {
            AppError::Internal(format!("failed to serialize migration config: {e}"))
        })?;

        let job = scoped
            .jobs
            .create_job_for_profile(
                profile_id,
                vault,
                JobType::Migration,
                Some(&req.source_connection_id),
                Some(&req.target_connection_id),
                &config,
            )
            .await?;

        scoped.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn start_copy_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        cfg: CopyJobConfig,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let _source = scoped
            .connections
            .get_resolved_for_profile(profile_id, &cfg.source_connection_id)
            .await?;
        let target = scoped
            .connections
            .get_resolved_for_profile(profile_id, &cfg.target_connection_id)
            .await?;
        enforce_writable_connection(&target.name, target.is_read_only, "copy target")?;

        let config = serde_json::to_value(&cfg)
            .map_err(|e| AppError::Internal(format!("failed to serialize copy config: {e}")))?;

        let job = scoped
            .jobs
            .create_job_for_profile(
                profile_id,
                vault,
                JobType::Copy,
                Some(&cfg.source_connection_id),
                Some(&cfg.target_connection_id),
                &config,
            )
            .await?;

        scoped.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn start_recheck_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        req: RecheckJobRequest,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let (src_id, dst_id) = if let Some(ref mig_id) = req.migration_job_id {
            let mig = scoped
                .jobs
                .get_job_for_profile(profile_id, vault, mig_id)
                .await?;
            (mig.source_connection_id, mig.target_connection_id)
        } else {
            if let Some(ref sid) = req.source_connection_id {
                scoped
                    .connections
                    .get_resolved_for_profile(profile_id, sid)
                    .await?;
            }
            if let Some(ref tid) = req.target_connection_id {
                scoped
                    .connections
                    .get_resolved_for_profile(profile_id, tid)
                    .await?;
            }
            (
                req.source_connection_id.clone(),
                req.target_connection_id.clone(),
            )
        };

        let config = serde_json::to_value(&req)
            .map_err(|e| AppError::Internal(format!("failed to serialize recheck config: {e}")))?;
        let job = scoped
            .jobs
            .create_job_for_profile(
                profile_id,
                vault,
                JobType::Recheck,
                src_id.as_deref(),
                dst_id.as_deref(),
                &config,
            )
            .await?;

        scoped.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn start_backup_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        cfg: BackupJobConfig,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let _conn = scoped
            .connections
            .get_resolved_for_profile(profile_id, &cfg.connection_id)
            .await?;

        let config = serde_json::to_value(&cfg)
            .map_err(|e| AppError::Internal(format!("failed to serialize backup config: {e}")))?;
        let job = scoped
            .jobs
            .create_job_for_profile(
                profile_id,
                vault,
                JobType::Backup,
                Some(&cfg.connection_id),
                None,
                &config,
            )
            .await?;

        scoped.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn start_restore_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        cfg: RestoreJobConfig,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let target = scoped
            .connections
            .get_resolved_for_profile(profile_id, &cfg.target_connection_id)
            .await?;
        enforce_writable_connection(&target.name, target.is_read_only, "restore target")?;

        let config = serde_json::to_value(&cfg)
            .map_err(|e| AppError::Internal(format!("failed to serialize restore config: {e}")))?;
        let job = scoped
            .jobs
            .create_job_for_profile(
                profile_id,
                vault,
                JobType::Restore,
                None,
                Some(&cfg.target_connection_id),
                &config,
            )
            .await?;

        scoped.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn start_job_internal(
        &self,
        job_type: JobType,
        source_connection_id: Option<String>,
        target_connection_id: Option<String>,
        config: JsonValue,
    ) -> Result<JobRecord, AppError> {
        let job = self
            .jobs
            .create_job_for_profile(
                "__default__",
                &self.system_vault,
                job_type,
                source_connection_id.as_deref(),
                target_connection_id.as_deref(),
                &config,
            )
            .await?;
        self.spawn_worker(job.clone(), false).await;
        Ok(job)
    }

    pub async fn resume_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        job_id: &str,
    ) -> Result<JobRecord, AppError> {
        let scoped = self.with_vault(vault.clone());
        let job = scoped
            .jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await?;
        if job.status == JobStatus::Running {
            return Err(AppError::Validation("job is already running".into()));
        }
        if job.status == JobStatus::Completed {
            return Err(AppError::Validation("job is already completed".into()));
        }
        if let Some(source_id) = &job.source_connection_id {
            scoped
                .connections
                .get_resolved_for_profile(profile_id, source_id)
                .await?;
        }
        if let Some(target_id) = &job.target_connection_id {
            let target = scoped
                .connections
                .get_resolved_for_profile(profile_id, target_id)
                .await?;
            enforce_writable_connection(&target.name, target.is_read_only, "resume job target")?;
        }

        scoped.spawn_worker(job.clone(), true).await;
        scoped
            .jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await
    }

    pub async fn retry_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        job_id: &str,
    ) -> Result<JobRecord, AppError> {
        self.resume_job_for_profile(profile_id, vault, job_id).await
    }

    pub async fn pause_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        job_id: &str,
    ) -> Result<JobRecord, AppError> {
        let job = self
            .jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await?;
        self.pause_job_record(&job).await?;
        self.jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await
    }

    pub async fn cancel_job_for_profile(
        &self,
        profile_id: &str,
        vault: &CredentialVault,
        job_id: &str,
    ) -> Result<JobRecord, AppError> {
        let job = self
            .jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await?;
        self.cancel_job_record(&job).await?;
        self.jobs
            .get_job_for_profile(profile_id, vault, job_id)
            .await
    }

    async fn pause_job_record(&self, job: &JobRecord) -> Result<(), AppError> {
        let job_id = &job.id;
        if let Some(entry) = self.tokens.read().await.get(job_id) {
            *entry.stop_reason.write().await = Some(StopReason::Pause);
            entry.token.cancel();
        }
        if !job.status.is_terminal() {
            self.jobs
                .update_status(job_id, JobStatus::PausedError, None, None)
                .await?;
            self.emit(
                job_id,
                JobSseEvent::Status {
                    job_id: job_id.to_string(),
                    status: JobStatus::PausedError,
                    error_message: None,
                },
            )
            .await;
            self.log_and_emit(
                job_id,
                "info",
                "control",
                None,
                "Job paused by operator",
                None,
            )
            .await;
        }
        Ok(())
    }

    async fn cancel_job_record(&self, job: &JobRecord) -> Result<(), AppError> {
        let job_id = &job.id;
        if let Some(entry) = self.tokens.write().await.remove(job_id) {
            *entry.stop_reason.write().await = Some(StopReason::Cancel);
            entry.token.cancel();
            if let Some(abort_handle) = entry.abort_handle {
                abort_handle.abort();
            }
        }
        if !job.status.is_terminal() || job.status == JobStatus::Failed {
            self.jobs
                .update_status(
                    job_id,
                    JobStatus::Cancelled,
                    None,
                    Some("Cancelled by operator"),
                )
                .await?;
            self.emit(
                job_id,
                JobSseEvent::Status {
                    job_id: job_id.to_string(),
                    status: JobStatus::Cancelled,
                    error_message: Some("Cancelled by operator".into()),
                },
            )
            .await;
            self.log_and_emit(
                job_id,
                "warn",
                "control",
                None,
                "Job force-cancelled by operator",
                None,
            )
            .await;
        }
        Ok(())
    }

    async fn spawn_worker(&self, job: JobRecord, is_resume: bool) {
        let cancel = CancellationToken::new();
        let stop_reason = Arc::new(RwLock::new(None));
        {
            let mut tokens = self.tokens.write().await;
            tokens.insert(
                job.id.clone(),
                JobControlEntry {
                    token: cancel.clone(),
                    stop_reason: stop_reason.clone(),
                    abort_handle: None,
                },
            );
        }

        let mgr = self.clone();
        let job_id_for_handle = job.id.clone();
        let handle = tokio::spawn(async move {
            let job_id = job.id.clone();
            if let Err(e) = mgr.jobs.mark_running(&job_id).await {
                tracing::error!(job_id = %job_id, error = %e, "failed to mark job running");
                return;
            }
            mgr.emit(
                &job_id,
                JobSseEvent::Status {
                    job_id: job_id.clone(),
                    status: JobStatus::Running,
                    error_message: None,
                },
            )
            .await;

            let started = Instant::now();
            let result = match job.job_type {
                JobType::Migration => {
                    MigrationWorker::run(&mgr, &job, is_resume, cancel.clone(), started).await
                }
                JobType::Copy => {
                    SameEngineCloner::run(&mgr, &job, is_resume, cancel.clone(), started).await
                }
                JobType::Recheck => RecheckVerifier::run(&mgr, &job, cancel.clone(), started).await,
                JobType::Backup => ArchiveWriter::run(&mgr, &job, cancel.clone(), started).await,
                JobType::Restore => {
                    SafeRestoreWorker::run(&mgr, &job, cancel.clone(), started).await
                }
            };

            {
                let mut tokens = mgr.tokens.write().await;
                tokens.remove(&job_id);
            }

            if cancel.is_cancelled() {
                let reason = *stop_reason.read().await;
                match reason {
                    Some(StopReason::Pause) => {
                        let _ = mgr
                            .jobs
                            .update_status(&job_id, JobStatus::PausedError, None, None)
                            .await;
                        mgr.emit(
                            &job_id,
                            JobSseEvent::Status {
                                job_id: job_id.clone(),
                                status: JobStatus::PausedError,
                                error_message: None,
                            },
                        )
                        .await;
                    }
                    _ => {
                        let _ = mgr
                            .jobs
                            .update_status(
                                &job_id,
                                JobStatus::Cancelled,
                                None,
                                Some("Cancelled by operator"),
                            )
                            .await;
                        mgr.emit(
                            &job_id,
                            JobSseEvent::Status {
                                job_id: job_id.clone(),
                                status: JobStatus::Cancelled,
                                error_message: Some("Cancelled by operator".into()),
                            },
                        )
                        .await;
                    }
                }
                return;
            }

            match result {
                Ok(summary) => {
                    let _ = mgr
                        .jobs
                        .update_status(&job_id, JobStatus::Completed, Some(&summary), None)
                        .await;
                    mgr.log_and_emit(
                        &job_id,
                        "info",
                        "complete",
                        None,
                        "Job completed successfully",
                        Some(&summary),
                    )
                    .await;
                    mgr.emit(
                        &job_id,
                        JobSseEvent::Status {
                            job_id: job_id.clone(),
                            status: JobStatus::Completed,
                            error_message: None,
                        },
                    )
                    .await;
                }
                Err(err) => {
                    let msg = err.to_string();
                    let _ = mgr
                        .jobs
                        .update_status(&job_id, JobStatus::PausedError, None, Some(&msg))
                        .await;
                    mgr.log_and_emit(
                        &job_id,
                        "error",
                        "error",
                        None,
                        &format!("Job paused due to error: {msg}"),
                        None,
                    )
                    .await;
                    mgr.emit(
                        &job_id,
                        JobSseEvent::Status {
                            job_id: job_id.clone(),
                            status: JobStatus::PausedError,
                            error_message: Some(msg),
                        },
                    )
                    .await;
                }
            }
        });
        if let Some(entry) = self.tokens.write().await.get_mut(&job_id_for_handle) {
            entry.abort_handle = Some(handle.abort_handle());
        }
    }
}

pub fn compute_eta_seconds(processed: i64, total: Option<i64>, rows_per_sec: f64) -> Option<u64> {
    let tot = total?;
    if tot <= processed || rows_per_sec <= 0.1 {
        return None;
    }
    let remaining = (tot - processed) as f64;
    Some((remaining / rows_per_sec).ceil() as u64)
}

pub const MAX_AUTO_RETRIES: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FailedJobItem {
    pub phase: String,
    pub target: String,
    pub attempts: u32,
    pub error: String,
    pub raw_query: String,
}

/// Retries an async operation up to `max_retries` times (total attempts = `1 + max_retries`)
/// with short exponential backoff, respecting job cancellation.
pub async fn retry_with_backoff<T, F, Fut>(
    mgr: &JobManager,
    job_id: &str,
    phase: &str,
    target: &str,
    cancel: &CancellationToken,
    max_retries: u32,
    mut op: F,
) -> Result<(T, u32), (AppError, u32)>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, AppError>>,
{
    let mut attempt: u32 = 1;
    loop {
        if cancel.is_cancelled() {
            return Err((AppError::Validation("Cancelled".into()), attempt));
        }
        match op().await {
            Ok(val) => return Ok((val, attempt)),
            Err(err) => {
                if attempt > max_retries || cancel.is_cancelled() {
                    return Err((err, attempt));
                }
                let retry_num = attempt;
                let backoff_ms = 250u64 * (1u64 << (retry_num - 1).min(3));
                mgr.log_and_emit(
                    job_id,
                    "warn",
                    phase,
                    Some(target),
                    &format!(
                        "Retry {retry_num}/{max_retries} for '{target}' in {backoff_ms}ms after error: {err}"
                    ),
                    None,
                )
                .await;
                tokio::select! {
                    _ = cancel.cancelled() => {
                        return Err((AppError::Validation("Cancelled".into()), attempt));
                    }
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
                attempt += 1;
            }
        }
    }
}

pub fn format_sql_literal(val: &CanonicalValue) -> String {
    match val {
        CanonicalValue::Null => "NULL".to_string(),
        CanonicalValue::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        CanonicalValue::I64(n) => n.to_string(),
        CanonicalValue::U64(n) => n.to_string(),
        CanonicalValue::F64(n) => n.to_string(),
        CanonicalValue::Bytes(b) => format!("X'{}' ({} bytes)", hex_prefix(b, 16), b.len()),
        other => {
            let s = match other.to_json_value() {
                JsonValue::String(s) => s,
                v => v.to_string(),
            };
            let truncated = if s.chars().count() > 120 {
                let mut t: String = s.chars().take(120).collect();
                t.push_str("...");
                t
            } else {
                s
            };
            format!("'{}'", truncated.replace('\'', "''"))
        }
    }
}

fn hex_prefix(bytes: &[u8], max_bytes: usize) -> String {
    bytes
        .iter()
        .take(max_bytes)
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn format_insert_preview(
    schema: Option<&str>,
    table: &str,
    columns: &[String],
    batch: &[Vec<CanonicalValue>],
) -> String {
    let qualified = match schema.filter(|s| !s.is_empty()) {
        Some(s) => format!("{s}.{table}"),
        None => table.to_string(),
    };
    let cols_sql = columns.join(", ");
    let preview_rows: Vec<String> = batch
        .iter()
        .take(3)
        .map(|row| {
            let vals: Vec<String> = row.iter().map(format_sql_literal).collect();
            format!("({})", vals.join(", "))
        })
        .collect();
    if batch.len() > 3 {
        format!(
            "INSERT INTO {qualified} ({cols_sql}) VALUES\n  {},\n  ... ({} total rows in batch);",
            preview_rows.join(",\n  "),
            batch.len()
        )
    } else if preview_rows.is_empty() {
        format!("INSERT INTO {qualified} ({cols_sql}) VALUES (...);")
    } else {
        format!(
            "INSERT INTO {qualified} ({cols_sql}) VALUES\n  {};",
            preview_rows.join(",\n  ")
        )
    }
}

pub fn format_select_preview(
    schema: Option<&str>,
    table: &str,
    columns: &[String],
    where_clause: Option<&str>,
    limit: usize,
) -> String {
    let qualified = match schema.filter(|s| !s.is_empty()) {
        Some(s) => format!("{s}.{table}"),
        None => table.to_string(),
    };
    let cols_sql = if columns.is_empty() {
        "*".to_string()
    } else {
        columns.join(", ")
    };
    match where_clause.filter(|w| !w.trim().is_empty()) {
        Some(w) => format!("SELECT {cols_sql} FROM {qualified} WHERE {w} LIMIT {limit};"),
        None => format!("SELECT {cols_sql} FROM {qualified} LIMIT {limit};"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_insert_preview_truncates_batch() {
        let cols = vec!["id".to_string(), "name".to_string()];
        let batch = vec![
            vec![
                CanonicalValue::I64(1),
                CanonicalValue::String("O'Reilly".into()),
            ],
            vec![CanonicalValue::I64(2), CanonicalValue::Null],
            vec![CanonicalValue::I64(3), CanonicalValue::Bool(true)],
            vec![CanonicalValue::I64(4), CanonicalValue::I64(99)],
        ];
        let sql = format_insert_preview(Some("public"), "users", &cols, &batch);
        assert!(sql.contains("INSERT INTO public.users (id, name) VALUES"));
        assert!(sql.contains("(1, 'O''Reilly')"));
        assert!(sql.contains("(2, NULL)"));
        assert!(sql.contains("4 total rows in batch"));
    }
}
