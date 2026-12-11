use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

use chrono::Utc;
use flate2::{write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    core::{
        identifiers::quote_qualified,
        schema::{EngineKind, NormalizedTable},
        value::CanonicalValue,
    },
    db::{
        repo_backups::{BackupArchiveRecord, CreateArchiveInput},
        repo_jobs::{CheckpointStatus, JobRecord},
    },
    error::AppError,
    jobs::manager::{JobManager, JobSseEvent},
    migration::{
        ddl_gen::{DdlGenerator, TargetColumnDdl, TargetTableDdlSpec},
        topo::DependencyGraph,
        type_mapper::TypeMappingEngine,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupFormat {
    SqlGz,
    OtdbTarGz,
}

impl BackupFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackupFormat::SqlGz => "sql_gz",
            BackupFormat::OtdbTarGz => "otdb_tar_gz",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            BackupFormat::SqlGz => "sql.gz",
            BackupFormat::OtdbTarGz => "otdb.tar.gz",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupMode {
    Full,
    SchemaOnly,
    DataOnly,
}

impl BackupMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackupMode::Full => "full",
            BackupMode::SchemaOnly => "schema_only",
            BackupMode::DataOnly => "data_only",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupJobConfig {
    pub connection_id: String,
    pub database_name: Option<String>,
    pub format: BackupFormat,
    pub mode: BackupMode,
    #[serde(default)]
    pub tables: Vec<String>,
    pub schedule_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestTableEntry {
    pub schema: Option<String>,
    pub name: String,
    pub columns: Vec<String>,
    pub pk_columns: Vec<String>,
    pub row_count: i64,
    pub data_file: Option<String>,
    pub data_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFileEntry {
    pub path: String,
    pub size_bytes: u64,
    pub sha256_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub version: u32,
    pub engine: String,
    pub database_name: String,
    pub format: String,
    pub mode: String,
    pub created_at: String,
    pub tables: Vec<ManifestTableEntry>,
    pub files: Vec<ManifestFileEntry>,
}

pub struct ArchiveWriter;

impl ArchiveWriter {
    pub async fn run(
        mgr: &JobManager,
        job: &JobRecord,
        cancel: CancellationToken,
        _started: Instant,
    ) -> Result<JsonValue, AppError> {
        let cfg: BackupJobConfig = serde_json::from_value(job.config.clone())
            .map_err(|e| AppError::Validation(format!("invalid backup config: {e}")))?;

        mgr.log_and_emit(
            &job.id,
            "info",
            "backup_init",
            None,
            &format!(
                "Starting {} backup ({}) for connection {}",
                cfg.format.as_str(),
                cfg.mode.as_str(),
                cfg.connection_id
            ),
            None,
        )
        .await;

        let mut conn = mgr.connections.get_resolved(&cfg.connection_id).await?;
        if let Some(db) = cfg
            .database_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            conn.database_name = Some(db.to_string());
        }

        let db_name = conn
            .database_name
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let connected = mgr.drivers.connect(&conn).await?;
        let schema = connected
            .driver
            .introspect_schema(&cfg.connection_id)
            .await?;

        let filter: HashSet<&str> = cfg.tables.iter().map(String::as_str).collect();
        let mut selected_tables: Vec<(Option<String>, NormalizedTable)> = Vec::new();
        for ns in &schema.namespaces {
            for t in &ns.tables {
                if filter.is_empty() || filter.contains(t.name.as_str()) {
                    let ns_opt = if ns.name.is_empty() {
                        None
                    } else {
                        Some(ns.name.clone())
                    };
                    selected_tables.push((ns_opt, t.clone()));
                }
            }
        }

        // Order tables topologically so schema/data restore cleanly.
        let ordered_names = {
            let table_refs: Vec<&NormalizedTable> =
                selected_tables.iter().map(|(_, t)| t).collect();
            DependencyGraph::sort_tables(&table_refs).ordered_tables
        };
        let included_set: HashSet<String> = selected_tables
            .iter()
            .map(|(_, t)| t.name.clone())
            .collect();
        let mut by_name: HashMap<String, (Option<String>, NormalizedTable)> = selected_tables
            .into_iter()
            .map(|(ns, t)| (t.name.clone(), (ns, t)))
            .collect();
        let mut ordered_tables = Vec::new();
        for name in ordered_names {
            if let Some(pair) = by_name.remove(&name) {
                ordered_tables.push(pair);
            }
        }

        let mut pre_ddl_parts = Vec::new();
        let mut post_ddl_parts = Vec::new();

        for (ns_opt, t) in &ordered_tables {
            // MySQL/MariaDB use `ns.name` for the database name; omit it from DDL so backups
            // restore cleanly into any target database.
            let ddl_schema = match conn.engine {
                EngineKind::Postgres => ns_opt.as_deref(),
                EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => None,
            };
            let spec = build_same_engine_spec(conn.engine, ddl_schema, t);
            pre_ddl_parts.push(DdlGenerator::build_create_table(conn.engine, &spec));
            for post_sql in DdlGenerator::build_post_data_ddl(conn.engine, &spec, &included_set) {
                post_ddl_parts.push(post_sql);
            }
        }

        let schema_sql = pre_ddl_parts.join("\n\n");
        let post_data_sql = post_ddl_parts.join("\n\n");

        let backup_dir = mgr.backups_dir();
        fs::create_dir_all(&backup_dir)
            .map_err(|e| AppError::Internal(format!("Failed to create backups dir: {e}")))?;

        let archive_id = Uuid::new_v4().to_string();
        let ts = Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let file_name = build_backup_filename(
            &conn.name,
            &db_name,
            &cfg.tables,
            &ts,
            &archive_id[..8],
            cfg.format.extension(),
        );
        let file_path = backup_dir.join(&file_name);

        let manifest = match cfg.format {
            BackupFormat::OtdbTarGz => {
                write_otdb_tar_gz(
                    mgr,
                    job,
                    &cancel,
                    connected.driver.as_ref(),
                    conn.engine.as_str(),
                    &db_name,
                    cfg.mode,
                    &ordered_tables,
                    &schema_sql,
                    &post_data_sql,
                    &file_path,
                )
                .await?
            }
            BackupFormat::SqlGz => {
                write_sql_gz(
                    mgr,
                    job,
                    &cancel,
                    connected.driver.as_ref(),
                    conn.engine,
                    &db_name,
                    cfg.mode,
                    &ordered_tables,
                    &schema_sql,
                    &post_data_sql,
                    &file_path,
                )
                .await?
            }
        };

        let (size_bytes, sha256_hex) = compute_file_digest(&file_path)?;
        let manifest_val = serde_json::to_value(&manifest).unwrap_or(JsonValue::Null);

        let record: BackupArchiveRecord = mgr
            .backups
            .insert_archive(CreateArchiveInput {
                id: archive_id,
                schedule_id: cfg.schedule_id.clone(),
                job_id: Some(job.id.clone()),
                connection_id: Some(cfg.connection_id.clone()),
                engine: conn.engine.as_str().to_string(),
                database_name: db_name,
                format: cfg.format.as_str().to_string(),
                mode: cfg.mode.as_str().to_string(),
                file_name,
                file_path: file_path.to_string_lossy().to_string(),
                size_bytes: size_bytes as i64,
                sha256_hex,
                manifest: manifest_val.clone(),
            })
            .await?;

        mgr.extensions
            .emit_audit(
                "backup.created",
                "backup_archive",
                Some(&record.id),
                serde_json::json!({
                    "format": record.format,
                    "mode": record.mode,
                    "size_bytes": record.size_bytes,
                    "tables": manifest.tables.len(),
                }),
            )
            .await;

        Ok(serde_json::to_value(&record).unwrap_or(JsonValue::Null))
    }
}

#[allow(clippy::too_many_arguments)]
async fn write_otdb_tar_gz(
    mgr: &JobManager,
    job: &JobRecord,
    cancel: &CancellationToken,
    driver: &dyn crate::drivers::DatabaseDriver,
    engine_str: &str,
    db_name: &str,
    mode: BackupMode,
    tables: &[(Option<String>, NormalizedTable)],
    schema_sql: &str,
    post_data_sql: &str,
    out_path: &Path,
) -> Result<BackupManifest, AppError> {
    let file = File::create(out_path)
        .map_err(|e| AppError::Internal(format!("Failed to create archive file: {e}")))?;
    let gz = GzEncoder::new(BufWriter::new(file), Compression::default());
    let mut tar = tar::Builder::new(gz);

    let mut manifest_files = Vec::new();
    let mut manifest_tables = Vec::new();

    if mode != BackupMode::DataOnly {
        append_bytes_to_tar(
            &mut tar,
            "schema.sql",
            schema_sql.as_bytes(),
            &mut manifest_files,
        )?;
        append_bytes_to_tar(
            &mut tar,
            "post_data.sql",
            post_data_sql.as_bytes(),
            &mut manifest_files,
        )?;
    }

    for (ns_opt, table) in tables {
        if cancel.is_cancelled() {
            return Err(AppError::Validation("Backup job cancelled".into()));
        }

        let cols: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let pk_cols: Vec<String> = table
            .primary_key
            .as_ref()
            .map(|pk| pk.columns.clone())
            .unwrap_or_default();
        let pk_indices: Vec<usize> = pk_cols
            .iter()
            .filter_map(|pk| cols.iter().position(|c| c == pk))
            .collect();

        let mut row_count = 0i64;
        let mut data_file = None;
        let mut data_sha256 = None;

        if mode != BackupMode::SchemaOnly {
            let total_est = driver
                .count_rows(ns_opt.as_deref(), &table.name, None)
                .await
                .ok();
            let mut last_pk: Option<Vec<CanonicalValue>> = None;
            let mut buf = Vec::new();

            loop {
                if cancel.is_cancelled() {
                    return Err(AppError::Validation("Backup job cancelled".into()));
                }
                let batch = driver
                    .read_table_batch(
                        ns_opt.as_deref(),
                        &table.name,
                        &cols,
                        &pk_cols,
                        last_pk.as_deref(),
                        None,
                        10_000,
                    )
                    .await?;
                if batch.is_empty() {
                    break;
                }
                for row in &batch {
                    let line = serde_json::to_vec(row).map_err(|e| {
                        AppError::Internal(format!("Row JSON serialize error: {e}"))
                    })?;
                    buf.extend_from_slice(&line);
                    buf.push(b'\n');
                    row_count += 1;
                    if !pk_indices.is_empty() {
                        last_pk = Some(pk_indices.iter().map(|&i| row[i].clone()).collect());
                    }
                }

                mgr.emit(
                    &job.id,
                    JobSseEvent::Progress {
                        job_id: job.id.clone(),
                        table_name: table.name.clone(),
                        status: CheckpointStatus::Copying,
                        rows_processed: row_count,
                        rows_total_estimate: total_est,
                        rows_per_sec: 0.0,
                        eta_seconds: None,
                    },
                )
                .await;

                if pk_cols.is_empty() || batch.len() < 10_000 {
                    break;
                }
            }

            let entry_path = match (&conn_engine_for_path(engine_str), ns_opt) {
                (Some(EngineKind::Postgres), Some(ns)) if !ns.is_empty() => format!(
                    "data/{}__{}.jsonl",
                    sanitize_filename(ns),
                    sanitize_filename(&table.name)
                ),
                _ => format!("data/{}.jsonl", sanitize_filename(&table.name)),
            };
            let sha = append_bytes_to_tar(&mut tar, &entry_path, &buf, &mut manifest_files)?;
            data_file = Some(entry_path);
            data_sha256 = Some(sha);
        }

        let manifest_schema = match conn_engine_for_path(engine_str) {
            Some(EngineKind::Postgres) => ns_opt.clone(),
            _ => None,
        };
        manifest_tables.push(ManifestTableEntry {
            schema: manifest_schema,
            name: table.name.clone(),
            columns: cols,
            pk_columns: pk_cols,
            row_count,
            data_file,
            data_sha256,
        });
    }

    let manifest = BackupManifest {
        version: 1,
        engine: engine_str.to_string(),
        database_name: db_name.to_string(),
        format: BackupFormat::OtdbTarGz.as_str().to_string(),
        mode: mode.as_str().to_string(),
        created_at: Utc::now().to_rfc3339(),
        tables: manifest_tables,
        files: manifest_files,
    };

    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| AppError::Internal(format!("Manifest serialize error: {e}")))?;
    let mut header = tar::Header::new_gnu();
    header.set_size(manifest_bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "manifest.json", manifest_bytes.as_slice())
        .map_err(|e| AppError::Internal(format!("Tar append manifest error: {e}")))?;

    let gz = tar
        .into_inner()
        .map_err(|e| AppError::Internal(format!("Tar finish error: {e}")))?;
    gz.finish()
        .map_err(|e| AppError::Internal(format!("Gzip finish error: {e}")))?;

    Ok(manifest)
}

#[allow(clippy::too_many_arguments)]
async fn write_sql_gz(
    mgr: &JobManager,
    job: &JobRecord,
    cancel: &CancellationToken,
    driver: &dyn crate::drivers::DatabaseDriver,
    engine: EngineKind,
    db_name: &str,
    mode: BackupMode,
    tables: &[(Option<String>, NormalizedTable)],
    schema_sql: &str,
    post_data_sql: &str,
    out_path: &Path,
) -> Result<BackupManifest, AppError> {
    let file = File::create(out_path)
        .map_err(|e| AppError::Internal(format!("Failed to create sql.gz file: {e}")))?;
    let mut gz = GzEncoder::new(BufWriter::new(file), Compression::default());

    writeln!(gz, "-- OTDB Logical SQL Backup ({})", engine.as_str())
        .and_then(|_| writeln!(gz, "-- Database: {db_name}"))
        .and_then(|_| writeln!(gz, "-- Generated: {}\n", Utc::now().to_rfc3339()))
        .map_err(|e| AppError::Internal(format!("Gzip write error: {e}")))?;

    if mode != BackupMode::DataOnly && !schema_sql.trim().is_empty() {
        writeln!(gz, "{schema_sql}\n")
            .map_err(|e| AppError::Internal(format!("Gzip write schema error: {e}")))?;
    }

    let mut manifest_tables = Vec::new();

    for (ns_opt, table) in tables {
        if cancel.is_cancelled() {
            return Err(AppError::Validation("Backup job cancelled".into()));
        }
        let cols: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let pk_cols: Vec<String> = table
            .primary_key
            .as_ref()
            .map(|pk| pk.columns.clone())
            .unwrap_or_default();
        let pk_indices: Vec<usize> = pk_cols
            .iter()
            .filter_map(|pk| cols.iter().position(|c| c == pk))
            .collect();

        let mut row_count = 0i64;
        if mode != BackupMode::SchemaOnly {
            let ddl_schema = match engine {
                EngineKind::Postgres => ns_opt.as_deref(),
                EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => None,
            };
            let q_table = quote_qualified(engine, ddl_schema, &table.name);
            let q_cols: Vec<String> = cols
                .iter()
                .map(|c| crate::core::identifiers::quote_ident(engine, c))
                .collect();
            let col_list = q_cols.join(", ");
            let mut last_pk: Option<Vec<CanonicalValue>> = None;

            loop {
                if cancel.is_cancelled() {
                    return Err(AppError::Validation("Backup job cancelled".into()));
                }
                let batch = driver
                    .read_table_batch(
                        ns_opt.as_deref(),
                        &table.name,
                        &cols,
                        &pk_cols,
                        last_pk.as_deref(),
                        None,
                        5_000,
                    )
                    .await?;
                if batch.is_empty() {
                    break;
                }

                for chunk in batch.chunks(250) {
                    let mut values_sql = Vec::with_capacity(chunk.len());
                    for row in chunk {
                        let lits: Vec<String> = row
                            .iter()
                            .map(|v| format_sql_literal_for_engine(engine, v))
                            .collect();
                        values_sql.push(format!("({})", lits.join(", ")));
                    }
                    writeln!(
                        gz,
                        "INSERT INTO {q_table} ({col_list}) VALUES\n  {};",
                        values_sql.join(",\n  ")
                    )
                    .map_err(|e| AppError::Internal(format!("Gzip write insert error: {e}")))?;
                }

                for row in &batch {
                    row_count += 1;
                    if !pk_indices.is_empty() {
                        last_pk = Some(pk_indices.iter().map(|&i| row[i].clone()).collect());
                    }
                }

                mgr.emit(
                    &job.id,
                    JobSseEvent::Progress {
                        job_id: job.id.clone(),
                        table_name: table.name.clone(),
                        status: CheckpointStatus::Copying,
                        rows_processed: row_count,
                        rows_total_estimate: None,
                        rows_per_sec: 0.0,
                        eta_seconds: None,
                    },
                )
                .await;

                if pk_cols.is_empty() || batch.len() < 5_000 {
                    break;
                }
            }
        }

        let manifest_schema = match engine {
            EngineKind::Postgres => ns_opt.clone(),
            EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => None,
        };
        manifest_tables.push(ManifestTableEntry {
            schema: manifest_schema,
            name: table.name.clone(),
            columns: cols,
            pk_columns: pk_cols,
            row_count,
            data_file: None,
            data_sha256: None,
        });
    }

    if mode != BackupMode::DataOnly && !post_data_sql.trim().is_empty() {
        writeln!(gz, "\n{post_data_sql}")
            .map_err(|e| AppError::Internal(format!("Gzip write post_data error: {e}")))?;
    }

    gz.finish()
        .map_err(|e| AppError::Internal(format!("Gzip finish error: {e}")))?;

    Ok(BackupManifest {
        version: 1,
        engine: engine.as_str().to_string(),
        database_name: db_name.to_string(),
        format: BackupFormat::SqlGz.as_str().to_string(),
        mode: mode.as_str().to_string(),
        created_at: Utc::now().to_rfc3339(),
        tables: manifest_tables,
        files: Vec::new(),
    })
}

fn conn_engine_for_path(engine_str: &str) -> Option<EngineKind> {
    match engine_str {
        "postgres" => Some(EngineKind::Postgres),
        "mysql" => Some(EngineKind::Mysql),
        "mariadb" => Some(EngineKind::Mariadb),
        "sqlite" => Some(EngineKind::Sqlite),
        _ => None,
    }
}

fn format_sql_literal_for_engine(engine: EngineKind, val: &CanonicalValue) -> String {
    match (engine, val) {
        (EngineKind::Postgres, CanonicalValue::Bytes(b)) => {
            format!("E'\\\\x{}'", hex::encode(b))
        }
        (EngineKind::Mysql | EngineKind::Mariadb, CanonicalValue::DateTimeUtc(dt)) => {
            format!("'{}'", dt.naive_utc().format("%Y-%m-%d %H:%M:%S%.6f"))
        }
        _ => val.to_sql_literal(),
    }
}

fn append_bytes_to_tar<W: Write>(
    tar: &mut tar::Builder<W>,
    path: &str,
    data: &[u8],
    manifest_files: &mut Vec<ManifestFileEntry>,
) -> Result<String, AppError> {
    let sha = hex::encode(Sha256::digest(data));
    let mut header = tar::Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, path, data)
        .map_err(|e| AppError::Internal(format!("Tar append '{path}' error: {e}")))?;
    manifest_files.push(ManifestFileEntry {
        path: path.to_string(),
        size_bytes: data.len() as u64,
        sha256_hex: sha.clone(),
    });
    Ok(sha)
}

pub fn compute_file_digest(path: &Path) -> Result<(u64, String), AppError> {
    let mut file = File::open(path)
        .map_err(|e| AppError::Internal(format!("Failed to open file for digest: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| AppError::Internal(format!("Failed to read file for digest: {e}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex::encode(hasher.finalize())))
}

pub fn sanitize_filename(raw: &str) -> String {
    let out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() {
        "backup".to_string()
    } else {
        out
    }
}

fn truncate_segment(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        s
    } else {
        &s[..max_len]
    }
}

pub fn build_backup_filename(
    conn_name: &str,
    db_name: &str,
    selected_tables: &[String],
    ts: &str,
    short_id: &str,
    ext: &str,
) -> String {
    let safe_conn = sanitize_filename(conn_name);
    let safe_db = sanitize_filename(db_name);
    let conn_part = truncate_segment(&safe_conn, 32);
    let db_part = truncate_segment(&safe_db, 32);

    let table_part = match selected_tables.len() {
        0 => None,
        1 => {
            let safe_t = sanitize_filename(&selected_tables[0]);
            Some(truncate_segment(&safe_t, 32).to_string())
        }
        n => {
            let safe_t = sanitize_filename(&selected_tables[0]);
            Some(format!("{}_plus{}", truncate_segment(&safe_t, 24), n - 1))
        }
    };

    match table_part {
        Some(tp) => format!("otdb_{conn_part}_{db_part}_{tp}_{ts}_{short_id}.{ext}"),
        None => format!("otdb_{conn_part}_{db_part}_{ts}_{short_id}.{ext}"),
    }
}

pub fn build_same_engine_spec(
    engine: EngineKind,
    schema: Option<&str>,
    table: &NormalizedTable,
) -> TargetTableDdlSpec {
    let columns = table
        .columns
        .iter()
        .map(|col| {
            let mapped = TypeMappingEngine::resolve(engine, engine, col, None, None);
            TargetColumnDdl {
                name: col.name.clone(),
                target_type: mapped.target_type,
                is_nullable: col.is_nullable,
                is_auto_increment: col.is_auto_increment,
                charset: col.charset.clone(),
                collation: col.collation.clone(),
            }
        })
        .collect();

    TargetTableDdlSpec {
        schema: schema.map(str::to_string),
        name: table.name.clone(),
        columns,
        primary_key: table.primary_key.clone(),
        indexes: table.indexes.clone(),
        foreign_keys: table.foreign_keys.clone(),
        charset: None,
        collation: table.collation.clone(),
    }
}

pub fn ensure_path_inside_backups(
    backups_dir: &Path,
    candidate: &Path,
) -> Result<PathBuf, AppError> {
    fs::create_dir_all(backups_dir)
        .map_err(|e| AppError::Internal(format!("Failed to ensure backups dir: {e}")))?;
    let canon_dir = fs::canonicalize(backups_dir)
        .map_err(|e| AppError::Internal(format!("Failed to canonicalize backups dir: {e}")))?;
    let canon_file = fs::canonicalize(candidate)
        .map_err(|_| AppError::NotFound("Backup archive file not found on disk".into()))?;
    if !canon_file.starts_with(&canon_dir) {
        return Err(AppError::Forbidden(
            "Archive path is outside the permitted backups directory".into(),
        ));
    }
    Ok(canon_file)
}
