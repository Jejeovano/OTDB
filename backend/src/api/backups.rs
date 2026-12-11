use std::{fs, io::Write, path::Path};

use axum::{
    body::Body,
    extract::{Multipart, Path as AxumPath, State},
    http::{header, StatusCode},
    response::Response,
    Extension, Json,
};
use serde_json::Value as JsonValue;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::{
    backup::{
        archive::{
            compute_file_digest, ensure_path_inside_backups, sanitize_filename, BackupManifest,
        },
        restore::SafeRestoreWorker,
        scheduler::CronBackupService,
    },
    db::repo_backups::{
        BackupArchiveRecord, BackupScheduleRecord, CreateArchiveInput, CreateScheduleInput,
        UpdateScheduleInput,
    },
    error::AppError,
    security::lock_manager::UnlockedSession,
    state::AppState,
};

pub async fn list_schedules(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<Json<Vec<BackupScheduleRecord>>, AppError> {
    let items = state
        .backups
        .list_schedules_for_profile(&session.profile_id)
        .await?;
    Ok(Json(items))
}

pub async fn create_schedule(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(input): Json<CreateScheduleInput>,
) -> Result<(StatusCode, Json<BackupScheduleRecord>), AppError> {
    CronBackupService::validate_cron_expr(&input.cron_expr)?;
    state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &input.connection_id)
        .await?;

    let created = state.backups.create_schedule(input).await?;
    state.cron_backups.upsert_schedule(&created).await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_schedule(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<UpdateScheduleInput>,
) -> Result<Json<BackupScheduleRecord>, AppError> {
    CronBackupService::validate_cron_expr(&input.cron_expr)?;
    let existing = state.backups.get_schedule(&id).await?;
    state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &existing.connection_id)
        .await?;
    state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &input.connection_id)
        .await?;

    let updated = state.backups.update_schedule(&id, input).await?;
    state.cron_backups.upsert_schedule(&updated).await?;
    Ok(Json(updated))
}

pub async fn delete_schedule(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, AppError> {
    let existing = state.backups.get_schedule(&id).await?;
    state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &existing.connection_id)
        .await?;

    state.cron_backups.remove_schedule(&id).await;
    state.backups.delete_schedule(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_archives(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<Json<Vec<BackupArchiveRecord>>, AppError> {
    let items = state
        .backups
        .list_archives_for_profile(&session.profile_id)
        .await?;
    Ok(Json(items))
}

pub async fn get_archive_manifest(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<JsonValue>, AppError> {
    let archive = verify_archive_access(&state, &session, &id).await?;
    if archive.format == "otdb_tar_gz" {
        let canon = ensure_path_inside_backups(
            &state.job_manager.backups_dir(),
            Path::new(&archive.file_path),
        )?;
        let manifest = SafeRestoreWorker::inspect_tar_manifest(&canon)?;
        Ok(Json(
            serde_json::to_value(&manifest).unwrap_or(archive.manifest),
        ))
    } else {
        Ok(Json(archive.manifest))
    }
}

pub async fn download_archive(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, AppError> {
    let archive = verify_archive_access(&state, &session, &id).await?;
    let canon = ensure_path_inside_backups(
        &state.job_manager.backups_dir(),
        Path::new(&archive.file_path),
    )?;
    let file = tokio::fs::File::open(&canon)
        .await
        .map_err(|_| AppError::NotFound("Archive file missing on disk".into()))?;
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let safe_name = archive.file_name.replace('"', "");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/gzip")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{safe_name}\""),
        )
        .body(body)
        .map_err(|e| AppError::Internal(format!("Failed to build download response: {e}")))
}

pub async fn delete_archive(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, AppError> {
    let archive = verify_archive_access(&state, &session, &id).await?;
    if let Ok(canon) = ensure_path_inside_backups(
        &state.job_manager.backups_dir(),
        Path::new(&archive.file_path),
    ) {
        let _ = fs::remove_file(canon);
    }
    state.backups.delete_archive(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn upload_archive(
    State(state): State<AppState>,
    Extension(_session): Extension<UnlockedSession>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<BackupArchiveRecord>), AppError> {
    let backups_dir = state.job_manager.backups_dir();
    fs::create_dir_all(&backups_dir)
        .map_err(|e| AppError::Internal(format!("Failed to create backups dir: {e}")))?;

    let mut uploaded_name: Option<String> = None;
    let mut tmp_path: Option<std::path::PathBuf> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::Validation(format!("Multipart error: {e}")))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let raw_name = field
            .file_name()
            .map(str::to_string)
            .unwrap_or_else(|| "uploaded.otdb.tar.gz".to_string());
        let is_tar_gz = raw_name.ends_with(".otdb.tar.gz") || raw_name.ends_with(".tar.gz");
        let is_sql_gz = raw_name.ends_with(".sql.gz");
        if !is_tar_gz && !is_sql_gz {
            return Err(AppError::Validation(
                "Only .otdb.tar.gz or .sql.gz archives are supported".into(),
            ));
        }

        let archive_id = Uuid::new_v4().to_string();
        let ext = if is_tar_gz { "otdb.tar.gz" } else { "sql.gz" };
        let base = sanitize_filename(
            raw_name
                .trim_end_matches(".otdb.tar.gz")
                .trim_end_matches(".tar.gz")
                .trim_end_matches(".sql.gz"),
        );
        let stored_name = format!("upload_{base}_{}.{ext}", &archive_id[..8]);
        let dest_path = backups_dir.join(&stored_name);

        let data = field
            .bytes()
            .await
            .map_err(|e| AppError::Validation(format!("Failed reading uploaded bytes: {e}")))?;
        let mut f = fs::File::create(&dest_path)
            .map_err(|e| AppError::Internal(format!("Failed saving uploaded archive: {e}")))?;
        f.write_all(&data)
            .map_err(|e| AppError::Internal(format!("Failed writing uploaded archive: {e}")))?;

        uploaded_name = Some(stored_name);
        tmp_path = Some(dest_path);
        break;
    }

    let (stored_name, dest_path) = match (uploaded_name, tmp_path) {
        (Some(n), Some(p)) => (n, p),
        _ => {
            return Err(AppError::Validation(
                "Missing 'file' field in multipart upload".into(),
            ))
        }
    };

    let format = if stored_name.ends_with(".otdb.tar.gz") {
        "otdb_tar_gz"
    } else {
        "sql_gz"
    };

    let manifest_val = if format == "otdb_tar_gz" {
        match SafeRestoreWorker::inspect_tar_manifest(&dest_path) {
            Ok(m) => serde_json::to_value(&m).unwrap_or(JsonValue::Null),
            Err(err) => {
                let _ = fs::remove_file(&dest_path);
                return Err(err);
            }
        }
    } else {
        let fallback = BackupManifest {
            version: 1,
            engine: "unknown".to_string(),
            database_name: "uploaded".to_string(),
            format: "sql_gz".to_string(),
            mode: "full".to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
            tables: Vec::new(),
            files: Vec::new(),
        };
        serde_json::to_value(&fallback).unwrap_or(JsonValue::Null)
    };

    let engine = manifest_val
        .get("engine")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let database_name = manifest_val
        .get("database_name")
        .and_then(|v| v.as_str())
        .unwrap_or("uploaded")
        .to_string();
    let mode = manifest_val
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("full")
        .to_string();

    let (size_bytes, sha256_hex) = compute_file_digest(&dest_path)?;
    let archive_id = Uuid::new_v4().to_string();

    let record = state
        .backups
        .insert_archive(CreateArchiveInput {
            id: archive_id,
            schedule_id: None,
            job_id: None,
            connection_id: None,
            engine,
            database_name,
            format: format.to_string(),
            mode,
            file_name: stored_name,
            file_path: dest_path.to_string_lossy().to_string(),
            size_bytes: size_bytes as i64,
            sha256_hex,
            manifest: manifest_val,
        })
        .await?;

    Ok((StatusCode::CREATED, Json(record)))
}

async fn verify_archive_access(
    state: &AppState,
    session: &UnlockedSession,
    id: &str,
) -> Result<BackupArchiveRecord, AppError> {
    let archive = state.backups.get_archive(id).await?;
    if let Some(ref conn_id) = archive.connection_id {
        let _ = state
            .connections
            .with_vault(session.vault.clone())
            .get_resolved_for_profile(&session.profile_id, conn_id)
            .await;
    }
    Ok(archive)
}
