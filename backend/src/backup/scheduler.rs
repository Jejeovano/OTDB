use std::{collections::HashMap, fs, path::Path, sync::Arc};

use chrono::Utc;
use hmac::{Hmac, Mac};
use serde_json::Value as JsonValue;
use sha2::Sha256;
use tokio::sync::RwLock;
use tokio_cron_scheduler::{Job, JobScheduler};
use uuid::Uuid;

use crate::{
    backup::archive::{ensure_path_inside_backups, BackupFormat, BackupJobConfig, BackupMode},
    db::{
        repo_backups::{BackupRepo, BackupScheduleRecord},
        repo_jobs::JobType,
    },
    error::AppError,
    jobs::manager::JobManager,
};

type HmacSha256 = Hmac<Sha256>;

#[derive(Clone)]
pub struct CronBackupService {
    scheduler: Arc<RwLock<Option<JobScheduler>>>,
    registered_ids: Arc<RwLock<HashMap<String, Uuid>>>,
    backups: BackupRepo,
    job_manager: JobManager,
    http: reqwest::Client,
}

impl CronBackupService {
    pub fn new(backups: BackupRepo, job_manager: JobManager) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            scheduler: Arc::new(RwLock::new(None)),
            registered_ids: Arc::new(RwLock::new(HashMap::new())),
            backups,
            job_manager,
            http,
        }
    }

    pub async fn start(&self) -> Result<(), AppError> {
        let sched = JobScheduler::new()
            .await
            .map_err(|e| AppError::Internal(format!("Failed to create cron scheduler: {e}")))?;
        sched
            .start()
            .await
            .map_err(|e| AppError::Internal(format!("Failed to start cron scheduler: {e}")))?;

        {
            let mut guard = self.scheduler.write().await;
            *guard = Some(sched);
        }

        let enabled = self.backups.list_all_enabled_schedules().await?;
        for s in enabled {
            if let Err(err) = self.upsert_schedule(&s).await {
                tracing::warn!(schedule_id = %s.id, error = %err, "Failed to register cron schedule on boot");
            }
        }
        Ok(())
    }

    pub fn validate_cron_expr(expr: &str) -> Result<(), AppError> {
        // tokio-cron-scheduler uses 6-field cron (sec min hour dom month dow);
        // accept 5-field standard cron by prepending "0 " if 5 whitespace-separated fields are given.
        let normalized = normalize_cron_expr(expr);
        Job::new_async(normalized.as_str(), |_uuid, _l| Box::pin(async {}))
            .map_err(|e| AppError::Validation(format!("Invalid cron expression '{expr}': {e}")))?;
        Ok(())
    }

    pub async fn upsert_schedule(&self, schedule: &BackupScheduleRecord) -> Result<(), AppError> {
        self.remove_schedule(&schedule.id).await;
        if !schedule.enabled {
            return Ok(());
        }

        let guard = self.scheduler.read().await;
        let Some(sched) = guard.as_ref() else {
            return Ok(());
        };

        let normalized_cron = normalize_cron_expr(&schedule.cron_expr);
        let sched_record = schedule.clone();
        let svc = self.clone();

        let job = Job::new_async(normalized_cron.as_str(), move |_uuid, _lock| {
            let s = sched_record.clone();
            let svc_inner = svc.clone();
            Box::pin(async move {
                svc_inner.execute_scheduled_backup(&s).await;
            })
        })
        .map_err(|e| AppError::Validation(format!("Invalid cron expression: {e}")))?;

        let job_uuid = sched
            .add(job)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to add cron job: {e}")))?;

        self.registered_ids
            .write()
            .await
            .insert(schedule.id.clone(), job_uuid);
        Ok(())
    }

    pub async fn remove_schedule(&self, schedule_id: &str) {
        let existing_uuid = self.registered_ids.write().await.remove(schedule_id);
        if let Some(uuid) = existing_uuid {
            let guard = self.scheduler.read().await;
            if let Some(sched) = guard.as_ref() {
                let _ = sched.remove(&uuid).await;
            }
        }
    }

    async fn execute_scheduled_backup(&self, schedule: &BackupScheduleRecord) {
        let now = Utc::now().to_rfc3339();
        let _ = self
            .backups
            .touch_schedule_run(&schedule.id, &now, None)
            .await;

        let format = match schedule.config_json.get("format").and_then(|v| v.as_str()) {
            Some("sql_gz") => BackupFormat::SqlGz,
            _ => BackupFormat::OtdbTarGz,
        };
        let mode = match schedule.config_json.get("mode").and_then(|v| v.as_str()) {
            Some("schema_only") => BackupMode::SchemaOnly,
            Some("data_only") => BackupMode::DataOnly,
            _ => BackupMode::Full,
        };
        let tables: Vec<String> = schedule
            .config_json
            .get("tables")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();

        let cfg = BackupJobConfig {
            connection_id: schedule.connection_id.clone(),
            database_name: Some(schedule.database_name.clone()),
            format,
            mode,
            tables,
            schedule_id: Some(schedule.id.clone()),
        };

        let cfg_val = serde_json::to_value(&cfg).unwrap_or(JsonValue::Null);
        match self
            .job_manager
            .start_job_internal(
                JobType::Backup,
                Some(schedule.connection_id.clone()),
                None,
                cfg_val,
            )
            .await
        {
            Ok(job_rec) => {
                // Poll briefly until terminal so retention & webhook run post-completion.
                let backups_repo = self.backups.clone();
                let job_repo = self.job_manager.jobs.clone();
                let backups_dir = self.job_manager.backups_dir();
                let sched_clone = schedule.clone();
                let http = self.http.clone();
                tokio::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        let Ok(curr) = job_repo.get_job(&job_rec.id).await else {
                            break;
                        };
                        if curr.status.is_terminal() {
                            if curr.status == crate::db::repo_jobs::JobStatus::Completed {
                                let _ = prune_retention(
                                    &backups_repo,
                                    &backups_dir,
                                    &sched_clone.id,
                                    sched_clone.retention_count,
                                )
                                .await;
                            }
                            if let Some(ref url) = sched_clone.webhook_url {
                                let secret = backups_repo
                                    .get_webhook_secret(&sched_clone.id)
                                    .await
                                    .ok()
                                    .flatten();
                                let payload = serde_json::json!({
                                    "event": "backup.completed",
                                    "schedule_id": sched_clone.id,
                                    "schedule_name": sched_clone.name,
                                    "job_id": curr.id,
                                    "status": curr.status.as_str(),
                                    "error_message": curr.error_message,
                                    "timestamp": Utc::now().to_rfc3339(),
                                });
                                dispatch_webhook(&http, url, secret.as_deref(), &payload).await;
                            }
                            break;
                        }
                    }
                });
            }
            Err(err) => {
                tracing::error!(schedule_id = %schedule.id, error = %err, "Failed to start scheduled backup job");
            }
        }
    }
}

fn normalize_cron_expr(expr: &str) -> String {
    let parts: Vec<&str> = expr.split_whitespace().collect();
    if parts.len() == 5 {
        format!("0 {}", parts.join(" "))
    } else {
        expr.trim().to_string()
    }
}

pub async fn prune_retention(
    repo: &BackupRepo,
    backups_dir: &Path,
    schedule_id: &str,
    retention_count: i64,
) -> Result<usize, AppError> {
    let keep = retention_count.max(1) as usize;
    let archives = repo.list_archives_for_schedule(schedule_id).await?;
    let mut deleted = 0usize;
    for old in archives.into_iter().skip(keep) {
        if let Ok(canon) = ensure_path_inside_backups(backups_dir, Path::new(&old.file_path)) {
            let _ = fs::remove_file(canon);
        }
        if repo.delete_archive(&old.id).await.is_ok() {
            deleted += 1;
        }
    }
    Ok(deleted)
}

pub async fn dispatch_webhook(
    client: &reqwest::Client,
    url: &str,
    secret: Option<&str>,
    payload: &JsonValue,
) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .body(body.clone());

    if let Some(sec) = secret {
        if let Ok(mut mac) = HmacSha256::new_from_slice(sec.as_bytes()) {
            mac.update(body.as_bytes());
            let sig = hex::encode(mac.finalize().into_bytes());
            req = req.header("X-OTDB-Signature-256", format!("sha256={sig}"));
        }
    }

    if let Err(err) = req.send().await {
        tracing::warn!(url = %url, error = %err, "Webhook notification failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_five_and_six_field_cron_expressions() {
        assert!(CronBackupService::validate_cron_expr("0 2 * * *").is_ok());
        assert!(CronBackupService::validate_cron_expr("0 0 2 * * *").is_ok());
        assert!(CronBackupService::validate_cron_expr("not a cron").is_err());
    }
}
