use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, Read},
    path::{Component, Path},
    time::Instant,
};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::{
    backup::archive::{
        compute_file_digest, ensure_path_inside_backups, BackupManifest, BackupMode,
    },
    core::{identifiers::quote_ident, schema::EngineKind, value::CanonicalValue},
    db::repo_jobs::{CheckpointStatus, JobRecord},
    drivers::{InsertMode, TransferOptions},
    error::AppError,
    jobs::manager::{JobManager, JobSseEvent},
    security::readonly::enforce_writable_connection,
};

const MAX_ENTRY_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB per tar entry
const MAX_TOTAL_DECOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB total

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreJobConfig {
    pub archive_id: String,
    pub target_connection_id: String,
    pub target_database: Option<String>,
    #[serde(default)]
    pub create_database: bool,
    pub mode: Option<BackupMode>,
    #[serde(default)]
    pub tables: Vec<String>,
}

pub struct SafeRestoreWorker;

impl SafeRestoreWorker {
    pub fn inspect_tar_manifest(path: &Path) -> Result<BackupManifest, AppError> {
        let entries = read_validated_tar_entries(path)?;
        let manifest_bytes = entries
            .get("manifest.json")
            .ok_or_else(|| AppError::Validation("Archive is missing manifest.json".into()))?;
        let manifest: BackupManifest = serde_json::from_slice(manifest_bytes)
            .map_err(|e| AppError::Validation(format!("Invalid manifest.json: {e}")))?;
        Ok(manifest)
    }

    pub async fn run(
        mgr: &JobManager,
        job: &JobRecord,
        cancel: CancellationToken,
        started: Instant,
    ) -> Result<JsonValue, AppError> {
        let cfg: RestoreJobConfig = serde_json::from_value(job.config.clone())
            .map_err(|e| AppError::Validation(format!("invalid restore config: {e}")))?;

        let archive = mgr.backups.get_archive(&cfg.archive_id).await?;
        let canon_path =
            ensure_path_inside_backups(&mgr.backups_dir(), Path::new(&archive.file_path))?;

        let (_, actual_sha) = compute_file_digest(&canon_path)?;
        if actual_sha != archive.sha256_hex {
            return Err(AppError::Validation(format!(
                "Archive SHA-256 mismatch (expected {}, got {actual_sha})",
                archive.sha256_hex
            )));
        }

        let mut dst_conn = mgr
            .connections
            .get_resolved(&cfg.target_connection_id)
            .await?;
        enforce_writable_connection(&dst_conn.name, dst_conn.is_read_only, "restore target")?;

        if let Some(db) = cfg
            .target_database
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            if cfg.create_database {
                Self::ensure_target_database(mgr, &dst_conn, db).await?;
            }
            dst_conn.database_name = Some(db.to_string());
        }

        let dst_connected = mgr.drivers.connect(&dst_conn).await?;

        mgr.log_and_emit(
            &job.id,
            "info",
            "restore_init",
            None,
            &format!(
                "Restoring archive '{}' ({}) into connection '{}'",
                archive.file_name, archive.format, dst_conn.name
            ),
            None,
        )
        .await;

        let mode = cfg.mode.unwrap_or(match archive.mode.as_str() {
            "schema_only" => BackupMode::SchemaOnly,
            "data_only" => BackupMode::DataOnly,
            _ => BackupMode::Full,
        });
        let table_filter: HashSet<&str> = cfg.tables.iter().map(String::as_str).collect();

        let mut rows_restored = 0i64;
        let mut tables_restored = 0usize;

        if archive.format == "otdb_tar_gz" {
            let entries = read_validated_tar_entries(&canon_path)?;
            let manifest_bytes = entries
                .get("manifest.json")
                .ok_or_else(|| AppError::Validation("Archive missing manifest.json".into()))?;
            let manifest: BackupManifest = serde_json::from_slice(manifest_bytes)
                .map_err(|e| AppError::Validation(format!("Invalid manifest.json: {e}")))?;

            // Verify per-file SHA-256 digests recorded in manifest.json
            for f in &manifest.files {
                let data = entries.get(&f.path).ok_or_else(|| {
                    AppError::Validation(format!("Archive missing manifest file '{}'", f.path))
                })?;
                let sha = hex::encode(Sha256::digest(data));
                if sha != f.sha256_hex {
                    return Err(AppError::Validation(format!(
                        "Checksum mismatch for '{}' inside archive",
                        f.path
                    )));
                }
            }

            if mode != BackupMode::DataOnly {
                if let Some(schema_bytes) = entries.get("schema.sql") {
                    let schema_sql = String::from_utf8_lossy(schema_bytes);
                    if !schema_sql.trim().is_empty() {
                        dst_connected.driver.execute_ddl(&schema_sql).await?;
                    }
                }
            }

            if mode != BackupMode::SchemaOnly {
                let mut write_session = dst_connected
                    .driver
                    .begin_write_session(&TransferOptions::default())
                    .await?;
                write_session.begin_tx().await?;

                for t in &manifest.tables {
                    if !table_filter.is_empty() && !table_filter.contains(t.name.as_str()) {
                        continue;
                    }
                    if cancel.is_cancelled() {
                        let _ = write_session.rollback().await;
                        return Err(AppError::Validation("Restore job cancelled".into()));
                    }
                    let Some(ref data_path) = t.data_file else {
                        continue;
                    };
                    let Some(raw_bytes) = entries.get(data_path) else {
                        continue;
                    };

                    let reader = BufReader::new(raw_bytes.as_slice());
                    let mut batch: Vec<Vec<CanonicalValue>> = Vec::with_capacity(1_000);
                    let mut table_rows = 0i64;

                    let target_schema = match dst_conn.engine {
                        EngineKind::Postgres => t.schema.as_deref(),
                        EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => None,
                    };

                    for line in reader.lines() {
                        let line = line.map_err(|e| {
                            AppError::Internal(format!("Failed reading restore data line: {e}"))
                        })?;
                        if line.trim().is_empty() {
                            continue;
                        }
                        let row: Vec<CanonicalValue> =
                            serde_json::from_str(&line).map_err(|e| {
                                AppError::Validation(format!(
                                    "Invalid row JSON in '{data_path}': {e}"
                                ))
                            })?;
                        batch.push(row);
                        if batch.len() >= 1_000 {
                            write_session
                                .insert_batch(
                                    target_schema,
                                    &t.name,
                                    &t.columns,
                                    &batch,
                                    InsertMode::Insert,
                                )
                                .await?;
                            table_rows += batch.len() as i64;
                            rows_restored += batch.len() as i64;
                            batch.clear();
                        }
                    }

                    if !batch.is_empty() {
                        write_session
                            .insert_batch(
                                target_schema,
                                &t.name,
                                &t.columns,
                                &batch,
                                InsertMode::Insert,
                            )
                            .await?;
                        table_rows += batch.len() as i64;
                        rows_restored += batch.len() as i64;
                    }

                    let pk_col = t.pk_columns.first().map(String::as_str);
                    let _ = dst_connected
                        .driver
                        .sync_sequences(target_schema, &t.name, pk_col)
                        .await;

                    tables_restored += 1;
                    mgr.emit(
                        &job.id,
                        JobSseEvent::Progress {
                            job_id: job.id.clone(),
                            table_name: t.name.clone(),
                            status: CheckpointStatus::Completed,
                            rows_processed: table_rows,
                            rows_total_estimate: Some(t.row_count),
                            rows_per_sec: 0.0,
                            eta_seconds: None,
                        },
                    )
                    .await;
                }

                write_session.commit().await?;
                write_session.finish().await?;
            }

            if mode != BackupMode::DataOnly {
                if let Some(post_bytes) = entries.get("post_data.sql") {
                    let post_sql = String::from_utf8_lossy(post_bytes);
                    if !post_sql.trim().is_empty() {
                        dst_connected.driver.execute_ddl(&post_sql).await?;
                    }
                }
            }
        } else {
            // sql_gz logical restore
            let file = File::open(&canon_path)
                .map_err(|e| AppError::Internal(format!("Failed to open sql.gz archive: {e}")))?;
            let gz = GzDecoder::new(file);
            let mut bounded = gz.take(MAX_TOTAL_DECOMPRESSED_BYTES + 1);
            let mut sql_buf = String::new();
            bounded
                .read_to_string(&mut sql_buf)
                .map_err(|e| AppError::Validation(format!("Failed to decompress sql.gz: {e}")))?;
            if sql_buf.len() as u64 > MAX_TOTAL_DECOMPRESSED_BYTES {
                return Err(AppError::Validation(
                    "Decompressed sql.gz exceeds maximum permitted size".into(),
                ));
            }
            let sanitized_sql = sanitize_sql_gz_database_statements(&sql_buf);
            if !sanitized_sql.trim().is_empty() {
                dst_connected.driver.execute_ddl(&sanitized_sql).await?;
            }
        }

        mgr.extensions
            .emit_audit(
                "backup.restored",
                "backup_archive",
                Some(&archive.id),
                serde_json::json!({
                    "target_connection_id": cfg.target_connection_id,
                    "tables_restored": tables_restored,
                    "rows_restored": rows_restored,
                }),
            )
            .await;

        Ok(serde_json::json!({
            "archive_id": archive.id,
            "target_connection_id": cfg.target_connection_id,
            "tables_restored": tables_restored,
            "rows_restored": rows_restored,
            "duration_ms": started.elapsed().as_millis(),
        }))
    }

    async fn ensure_target_database(
        mgr: &JobManager,
        base_conn: &crate::db::repo_connections::ResolvedConnection,
        db_name: &str,
    ) -> Result<(), AppError> {
        if base_conn.engine == EngineKind::Sqlite {
            return Ok(());
        }
        let mut admin_conn = base_conn.clone();
        if base_conn.engine == EngineKind::Postgres {
            admin_conn.database_name = Some("postgres".to_string());
        } else {
            admin_conn.database_name = None;
        }
        let connected = mgr.drivers.connect(&admin_conn).await?;
        let q_db = quote_ident(base_conn.engine, db_name);
        let sql = match base_conn.engine {
            EngineKind::Postgres => format!("CREATE DATABASE {q_db};"),
            EngineKind::Mysql | EngineKind::Mariadb => {
                format!("CREATE DATABASE IF NOT EXISTS {q_db};")
            }
            EngineKind::Sqlite => return Ok(()),
        };
        let res = connected.driver.execute_ddl(&sql).await;
        if let Err(err) = res {
            let msg = err.to_string().to_ascii_lowercase();
            let already_exists = base_conn.engine == EngineKind::Postgres
                && (msg.contains("already exists") || msg.contains("42p04"));
            if !already_exists {
                return Err(err);
            }
        }
        Ok(())
    }
}

/// Comments out top-level database creation/selection directives (`CREATE DATABASE`,
/// `USE`, `\connect`, `\c`) in `.sql.gz` dumps so restoring into a different target
/// database does not execute or switch to the original database name.
fn sanitize_sql_gz_database_statements(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut skipping_stmt = false;

    for line in sql.lines() {
        let trimmed = line.trim_start();
        if skipping_stmt {
            out.push_str("-- [OTDB skipped] ");
            out.push_str(line);
            out.push('\n');
            if trimmed.trim_end().ends_with(';') {
                skipping_stmt = false;
            }
            continue;
        }

        let upper = trimmed.to_ascii_uppercase();
        let is_db_stmt = upper.starts_with("CREATE DATABASE ")
            || upper.starts_with("CREATE DATABASE\t")
            || upper.starts_with("USE ")
            || upper.starts_with("USE\t");
        let is_psql_connect = trimmed.starts_with("\\connect ")
            || trimmed.starts_with("\\connect\t")
            || trimmed.starts_with("\\c ")
            || trimmed.starts_with("\\c\t");

        if is_db_stmt || is_psql_connect {
            out.push_str("-- [OTDB skipped] ");
            out.push_str(line);
            out.push('\n');
            if is_db_stmt && !trimmed.trim_end().ends_with(';') {
                skipping_stmt = true;
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }

    out
}

/// Safely reads all regular files from a `.tar.gz` archive, rejecting path traversal,
/// absolute paths, symlinks/hardlinks, and oversized entries (zip-bomb defense).
pub fn read_validated_tar_entries(path: &Path) -> Result<HashMap<String, Vec<u8>>, AppError> {
    let file = File::open(path)
        .map_err(|e| AppError::Internal(format!("Failed to open tar.gz archive: {e}")))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);

    let mut total_bytes: u64 = 0;
    let mut map = HashMap::new();

    let entries = archive
        .entries()
        .map_err(|e| AppError::Validation(format!("Invalid tar archive: {e}")))?;

    for entry_res in entries {
        let mut entry =
            entry_res.map_err(|e| AppError::Validation(format!("Corrupt tar entry: {e}")))?;
        let header = entry.header();
        let entry_type = header.entry_type();

        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(AppError::Forbidden(
                "Archive contains forbidden symlink or hardlink entry".into(),
            ));
        }
        if entry_type.is_dir() {
            continue;
        }
        if !entry_type.is_file() {
            return Err(AppError::Validation(
                "Archive contains unsupported non-regular entry".into(),
            ));
        }

        let rel_path = entry
            .path()
            .map_err(|e| AppError::Validation(format!("Invalid tar entry path: {e}")))?
            .into_owned();

        if rel_path.is_absolute() {
            return Err(AppError::Forbidden(
                "Archive contains forbidden absolute path".into(),
            ));
        }
        for comp in rel_path.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                return Err(AppError::Forbidden(format!(
                    "Archive contains forbidden path traversal component in '{}'",
                    rel_path.display()
                )));
            }
        }

        let size = header.size().unwrap_or(0);
        if size > MAX_ENTRY_BYTES {
            return Err(AppError::Validation(format!(
                "Archive entry '{}' exceeds maximum allowed size",
                rel_path.display()
            )));
        }

        let mut buf = Vec::with_capacity(size.min(4 * 1024 * 1024) as usize);
        let read_len = entry
            .by_ref()
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| AppError::Validation(format!("Failed reading tar entry: {e}")))?
            as u64;

        if read_len > MAX_ENTRY_BYTES {
            return Err(AppError::Validation(format!(
                "Archive entry '{}' exceeded decompressed size limit",
                rel_path.display()
            )));
        }

        total_bytes = total_bytes.saturating_add(read_len);
        if total_bytes > MAX_TOTAL_DECOMPRESSED_BYTES {
            return Err(AppError::Validation(
                "Archive total decompressed size exceeds 2 GiB limit".into(),
            ));
        }

        let key = rel_path.to_string_lossy().replace('\\', "/");
        map.insert(key, buf);
    }

    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    #[test]
    fn rejects_tar_path_traversal() {
        let tmp = std::env::temp_dir().join(format!("otdb_evil_{}.tar.gz", uuid::Uuid::new_v4()));
        {
            let f = File::create(&tmp).unwrap();
            let gz = GzEncoder::new(f, Compression::default());
            let mut tar = tar::Builder::new(gz);
            let mut header = tar::Header::new_gnu();
            let data = b"evil";
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            // Write raw header bytes with ../evil to bypass tar::Builder path check
            let path_bytes = b"../evil.txt";
            header.as_gnu_mut().unwrap().name[..path_bytes.len()].copy_from_slice(path_bytes);
            header.set_cksum();
            tar.append(&header, &data[..]).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
        let err = read_validated_tar_entries(&tmp).unwrap_err();
        let _ = std::fs::remove_file(&tmp);
        assert!(err.to_string().contains("traversal") || err.to_string().contains("forbidden"));
    }

    #[test]
    fn sanitizes_database_directives_in_sql_gz() {
        let raw = "\
-- Header
CREATE DATABASE IF NOT EXISTS `old_db`;
USE `old_db`;
\\connect old_db
CREATE TABLE `users` (`id` INT PRIMARY KEY);
INSERT INTO `users` VALUES (1);
";
        let sanitized = sanitize_sql_gz_database_statements(raw);
        assert!(sanitized.contains("-- [OTDB skipped] CREATE DATABASE IF NOT EXISTS `old_db`;"));
        assert!(sanitized.contains("-- [OTDB skipped] USE `old_db`;"));
        assert!(sanitized.contains("-- [OTDB skipped] \\connect old_db"));
        assert!(sanitized.contains("CREATE TABLE `users` (`id` INT PRIMARY KEY);"));
        assert!(sanitized.contains("INSERT INTO `users` VALUES (1);"));
    }
}
