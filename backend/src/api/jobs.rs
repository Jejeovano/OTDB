use std::{convert::Infallible, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    Extension, Json,
};
use futures::stream::{self, Stream, StreamExt};
use serde::{Deserialize, Serialize};

use crate::{
    backup::{archive::BackupJobConfig, restore::RestoreJobConfig},
    copy::cloner::CopyJobConfig,
    db::repo_jobs::{JobCheckpointRecord, JobLogRecord, JobRecord},
    error::AppError,
    jobs::manager::JobSseEvent,
    migration::{planner::MigrationPlanRequest, recheck::RecheckJobRequest},
    security::lock_manager::UnlockedSession,
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct ListJobsQuery {
    pub limit: Option<i64>,
}

pub async fn list_jobs(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Query(q): Query<ListJobsQuery>,
) -> Result<Json<Vec<JobRecord>>, AppError> {
    let jobs = state
        .job_manager
        .jobs
        .list_jobs_for_profile(&session.profile_id, &session.vault, q.limit.unwrap_or(50))
        .await?;
    Ok(Json(jobs))
}

#[derive(Debug, Serialize)]
pub struct ClearJobsResponse {
    pub deleted_count: u64,
}

pub async fn clear_jobs_history(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<Json<ClearJobsResponse>, AppError> {
    let deleted_count = state
        .job_manager
        .jobs
        .clear_terminal_jobs_for_profile(&session.profile_id)
        .await?;
    Ok(Json(ClearJobsResponse { deleted_count }))
}

#[derive(Debug, Deserialize)]
#[serde(tag = "job_type", rename_all = "snake_case")]
pub enum StartJobRequest {
    Migration(MigrationPlanRequest),
    Copy(CopyJobConfig),
    Recheck(RecheckJobRequest),
    Backup(BackupJobConfig),
    Restore(RestoreJobConfig),
}

pub async fn start_job(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<StartJobRequest>,
) -> Result<(StatusCode, Json<JobRecord>), AppError> {
    let job = match req {
        StartJobRequest::Migration(m) => {
            state
                .job_manager
                .start_migration_for_profile(&session.profile_id, &session.vault, m)
                .await?
        }
        StartJobRequest::Copy(c) => {
            state
                .job_manager
                .start_copy_for_profile(&session.profile_id, &session.vault, c)
                .await?
        }
        StartJobRequest::Recheck(r) => {
            state
                .job_manager
                .start_recheck_for_profile(&session.profile_id, &session.vault, r)
                .await?
        }
        StartJobRequest::Backup(b) => {
            state
                .job_manager
                .start_backup_for_profile(&session.profile_id, &session.vault, b)
                .await?
        }
        StartJobRequest::Restore(r) => {
            state
                .job_manager
                .start_restore_for_profile(&session.profile_id, &session.vault, r)
                .await?
        }
    };
    Ok((StatusCode::ACCEPTED, Json(job)))
}

#[derive(Debug, Serialize)]
pub struct JobDetailResponse {
    pub job: JobRecord,
    pub checkpoints: Vec<JobCheckpointRecord>,
    pub logs: Vec<JobLogRecord>,
}

pub async fn get_job_detail(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<JobDetailResponse>, AppError> {
    let job = state
        .job_manager
        .jobs
        .get_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    let checkpoints = state.job_manager.jobs.list_checkpoints(&id).await?;
    let logs = state.job_manager.jobs.list_logs_since(&id, 0).await?;
    Ok(Json(JobDetailResponse {
        job,
        checkpoints,
        logs,
    }))
}

pub async fn resume_job(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<JobRecord>, AppError> {
    let job = state
        .job_manager
        .resume_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    Ok(Json(job))
}

pub async fn retry_job(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<JobRecord>, AppError> {
    let job = state
        .job_manager
        .retry_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    Ok(Json(job))
}

pub async fn pause_job(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<JobRecord>, AppError> {
    let job = state
        .job_manager
        .pause_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    Ok(Json(job))
}

pub async fn cancel_job(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<JobRecord>, AppError> {
    let job = state
        .job_manager
        .cancel_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    Ok(Json(job))
}

pub async fn stream_job_events(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, AppError> {
    let job = state
        .job_manager
        .jobs
        .get_job_for_profile(&session.profile_id, &session.vault, &id)
        .await?;
    let replay_logs = state.job_manager.jobs.list_logs_since(&id, 0).await?;
    let rx = state.job_manager.subscribe(&id).await;

    let mut initial_events: Vec<Result<Event, Infallible>> = Vec::new();
    let status_ev = JobSseEvent::Status {
        job_id: job.id.clone(),
        status: job.status,
        error_message: job.error_message.clone(),
    };
    if let Ok(json) = serde_json::to_string(&status_ev) {
        initial_events.push(Ok(Event::default().data(json)));
    }
    for log in replay_logs {
        let ev = JobSseEvent::Log(log);
        if let Ok(json) = serde_json::to_string(&ev) {
            initial_events.push(Ok(Event::default().data(json)));
        }
    }

    let live_stream = stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(json) = serde_json::to_string(&ev) {
                        return Some((Ok(Event::default().data(json)), rx));
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });

    let stream = stream::iter(initial_events).chain(live_stream);

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_backup_restore_and_recheck_requests() {
        let backup_json = r#"{"job_type":"backup","connection_id":"c1","database_name":null,"format":"otdb_tar_gz","mode":"full","tables":[]}"#;
        assert!(matches!(
            serde_json::from_str::<StartJobRequest>(backup_json).unwrap(),
            StartJobRequest::Backup(_)
        ));

        let restore_json = r#"{"job_type":"restore","archive_id":"a1","target_connection_id":"c2","target_database":null,"create_database":false,"mode":null,"tables":[]}"#;
        assert!(matches!(
            serde_json::from_str::<StartJobRequest>(restore_json).unwrap(),
            StartJobRequest::Restore(_)
        ));

        let recheck_json = r#"{"job_type":"recheck","migration_job_id":"j1","level":"checksum"}"#;
        assert!(matches!(
            serde_json::from_str::<StartJobRequest>(recheck_json).unwrap(),
            StartJobRequest::Recheck(_)
        ));
    }
}
