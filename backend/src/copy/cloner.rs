use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio_util::sync::CancellationToken;

use crate::{
    core::{
        identifiers::quote_ident,
        schema::{EngineKind, NormalizedTable},
        value::CanonicalValue,
    },
    db::repo_jobs::{CheckpointStatus, JobCheckpointRecord, JobRecord},
    drivers::{ConnectedDriver, DatabaseDriver, InsertMode, TransferOptions, WriteSession},
    error::AppError,
    jobs::manager::{
        compute_eta_seconds, format_insert_preview, format_select_preview, retry_with_backoff,
        FailedJobItem, JobManager, JobSseEvent, MAX_AUTO_RETRIES,
    },
    migration::{
        ddl_gen::{is_duplicate_ddl_error, DdlGenerator, TargetColumnDdl, TargetTableDdlSpec},
        topo::DependencyGraph,
    },
};

const ASYNC_COPY_CONCURRENCY: usize = 4;

async fn exec_ddl(
    driver: &dyn DatabaseDriver,
    sql: &str,
    disable_fk: bool,
) -> Result<(), AppError> {
    if disable_fk {
        driver.execute_ddl_no_fk(sql).await
    } else {
        driver.execute_ddl(sql).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyMode {
    SchemaAndData,
    SchemaOnly,
    DataOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyConflictPolicy {
    FailIfExists,
    DropAndRecreate,
    TruncateAndLoad,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyJobConfig {
    pub source_connection_id: String,
    pub target_connection_id: String,
    #[serde(default)]
    pub source_database: Option<String>,
    #[serde(default)]
    pub target_database: Option<String>,
    #[serde(default)]
    pub target_schema: Option<String>,
    pub mode: CopyMode,
    pub conflict_policy: CopyConflictPolicy,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub transaction_check_tables: Vec<String>,
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    #[serde(default)]
    pub include_views: bool,
    #[serde(default)]
    pub include_procedures: bool,
    #[serde(default)]
    pub include_functions: bool,
    #[serde(default)]
    pub include_triggers: bool,
    #[serde(default)]
    pub include_events: bool,
    #[serde(default)]
    pub transfer_options: TransferOptions,
}

fn default_batch_size() -> usize {
    10_000
}

pub struct SameEngineCloner;

impl SameEngineCloner {
    pub async fn run(
        mgr: &JobManager,
        job: &JobRecord,
        is_resume: bool,
        cancel: CancellationToken,
        started: Instant,
    ) -> Result<JsonValue, AppError> {
        let cfg: CopyJobConfig = serde_json::from_value(job.config.clone())
            .map_err(|e| AppError::Internal(format!("invalid copy job config: {e}")))?;

        let mut src_conn = mgr
            .connections
            .get_resolved(&cfg.source_connection_id)
            .await?;
        if let Some(db) = cfg
            .source_database
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            src_conn.database_name = Some(db.to_string());
        }
        let mut dst_conn = mgr
            .connections
            .get_resolved(&cfg.target_connection_id)
            .await?;
        if let Some(db) = cfg
            .target_database
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            dst_conn.database_name = Some(db.to_string());
        }

        if matches!(dst_conn.engine, EngineKind::Mysql | EngineKind::Mariadb) {
            let db_missing_or_info_schema = dst_conn
                .database_name
                .as_deref()
                .map(|s| s.trim().is_empty() || s.eq_ignore_ascii_case("information_schema"))
                .unwrap_or(true);
            if db_missing_or_info_schema && cfg.target_schema.is_none() {
                return Err(AppError::Validation(
                    "Target database is required for MySQL/MariaDB copy (cannot target information_schema)".into(),
                ));
            }
        }

        if !engines_compatible(src_conn.engine, dst_conn.engine) {
            return Err(AppError::Validation(format!(
                "Same-engine copy requires compatible engines (got {:?} -> {:?}); use Migrate for cross-engine transfers",
                src_conn.engine, dst_conn.engine
            )));
        }

        let src_connected = Arc::new(mgr.drivers.connect(&src_conn).await?);
        let dst_connected = Arc::new(mgr.drivers.connect(&dst_conn).await?);

        let src_schema = src_connected
            .driver
            .introspect_schema(&cfg.source_connection_id)
            .await?;
        let dst_schema = dst_connected
            .driver
            .introspect_schema(&cfg.target_connection_id)
            .await?;

        let mut src_tables = HashMap::new();
        for ns in &src_schema.namespaces {
            for t in &ns.tables {
                src_tables.insert(t.name.clone(), t);
            }
        }
        let mut dst_table_names = std::collections::HashSet::new();
        for ns in &dst_schema.namespaces {
            for t in &ns.tables {
                dst_table_names.insert(t.name.clone());
            }
        }

        let selected_names: Vec<String> = if cfg.tables.is_empty() {
            let mut all: Vec<String> = src_tables.keys().cloned().collect();
            all.sort();
            all
        } else {
            cfg.tables.clone()
        };

        let mut selected_refs = Vec::with_capacity(selected_names.len());
        for name in &selected_names {
            let t = src_tables
                .get(name)
                .copied()
                .ok_or_else(|| AppError::NotFound(format!("table '{name}' not found in source")))?;
            selected_refs.push(t);
        }

        let topo = DependencyGraph::sort_tables(&selected_refs);
        let included_set: std::collections::HashSet<String> =
            topo.ordered_tables.iter().cloned().collect();

        let mut failed_tables: HashSet<String> = HashSet::new();
        let mut failed_items: Vec<FailedJobItem> = Vec::new();

        if !is_resume {
            if cfg.conflict_policy == CopyConflictPolicy::FailIfExists
                && cfg.mode != CopyMode::DataOnly
            {
                for name in &topo.ordered_tables {
                    if dst_table_names.contains(name) {
                        return Err(AppError::Validation(format!(
                            "target table '{name}' already exists (policy: FAIL_IF_EXISTS)"
                        )));
                    }
                }
            }

            for name in &topo.ordered_tables {
                let t = src_tables[name];
                let est = src_connected
                    .driver
                    .count_rows(None, &t.name, None)
                    .await
                    .ok()
                    .or(t.row_count_estimate);
                mgr.jobs
                    .upsert_checkpoint(&job.id, name, CheckpointStatus::Pending, None, 0, est)
                    .await?;
            }

            let disable_fk = cfg.transfer_options.disable_foreign_keys;

            if cfg.mode != CopyMode::DataOnly {
                if cfg.conflict_policy == CopyConflictPolicy::DropAndRecreate {
                    for name in topo.ordered_tables.iter().rev() {
                        if cancel.is_cancelled() {
                            return Ok(serde_json::json!({ "cancelled": true }));
                        }
                        let drop_sql = DdlGenerator::build_drop_table(
                            dst_conn.engine,
                            cfg.target_schema.as_deref(),
                            name,
                        );
                        if let Err((err, attempts)) = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "pre_data_ddl",
                            name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || exec_ddl(&*dst_connected.driver, &drop_sql, disable_fk),
                        )
                        .await
                        {
                            let msg = err.to_string();
                            failed_tables.insert(name.clone());
                            failed_items.push(FailedJobItem {
                                phase: "drop_table".to_string(),
                                target: name.clone(),
                                attempts,
                                error: msg.clone(),
                                raw_query: drop_sql,
                            });
                            let _ = mgr
                                .jobs
                                .upsert_checkpoint(
                                    &job.id,
                                    name,
                                    CheckpointStatus::Failed,
                                    None,
                                    0,
                                    src_tables[name].row_count_estimate,
                                )
                                .await;
                            mgr.log_and_emit(
                                &job.id,
                                "error",
                                "pre_data_ddl",
                                Some(name),
                                &format!("Drop table failed for '{name}' after {attempts} attempt(s); skipping: {msg}"),
                                None,
                            )
                            .await;
                        }
                    }
                }

                for name in &topo.ordered_tables {
                    if cancel.is_cancelled() {
                        return Ok(serde_json::json!({ "cancelled": true }));
                    }
                    if failed_tables.contains(name) {
                        continue;
                    }
                    let t = src_tables[name];
                    let spec = TargetTableDdlSpec {
                        schema: cfg.target_schema.clone(),
                        name: t.name.clone(),
                        columns: t
                            .columns
                            .iter()
                            .map(|c| TargetColumnDdl {
                                name: c.name.clone(),
                                target_type: c.native_type.clone(),
                                is_nullable: c.is_nullable,
                                is_auto_increment: c.is_auto_increment,
                                charset: c.charset.clone(),
                                collation: c.collation.clone(),
                            })
                            .collect(),
                        primary_key: t.primary_key.clone(),
                        indexes: t.indexes.clone(),
                        foreign_keys: t.foreign_keys.clone(),
                        charset: t.charset.clone(),
                        collation: t.collation.clone(),
                    };
                    let create_sql = DdlGenerator::build_create_table(dst_conn.engine, &spec);
                    if let Err((err, attempts)) = retry_with_backoff(
                        &mgr,
                        &job.id,
                        "pre_data_ddl",
                        name,
                        &cancel,
                        MAX_AUTO_RETRIES,
                        || exec_ddl(&*dst_connected.driver, &create_sql, disable_fk),
                    )
                    .await
                    {
                        let msg = err.to_string();
                        failed_tables.insert(name.clone());
                        failed_items.push(FailedJobItem {
                            phase: "create_table".to_string(),
                            target: name.clone(),
                            attempts,
                            error: msg.clone(),
                            raw_query: create_sql,
                        });
                        let _ = mgr
                            .jobs
                            .upsert_checkpoint(
                                &job.id,
                                name,
                                CheckpointStatus::Failed,
                                None,
                                0,
                                t.row_count_estimate,
                            )
                            .await;
                        mgr.log_and_emit(
                            &job.id,
                            "error",
                            "pre_data_ddl",
                            Some(name),
                            &format!("Create table failed for '{name}' after {attempts} attempt(s); skipping: {msg}"),
                            None,
                        )
                        .await;
                    }
                }
            }

            if cfg.conflict_policy == CopyConflictPolicy::TruncateAndLoad
                && cfg.mode != CopyMode::SchemaOnly
            {
                for name in topo.ordered_tables.iter().rev() {
                    if failed_tables.contains(name) {
                        continue;
                    }
                    if dst_table_names.contains(name) {
                        let trunc_sql = DdlGenerator::build_truncate_table(
                            dst_conn.engine,
                            cfg.target_schema.as_deref(),
                            name,
                        );
                        if let Err((err, attempts)) = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "pre_data_ddl",
                            name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || exec_ddl(&*dst_connected.driver, &trunc_sql, disable_fk),
                        )
                        .await
                        {
                            let msg = err.to_string();
                            failed_tables.insert(name.clone());
                            failed_items.push(FailedJobItem {
                                phase: "truncate_table".to_string(),
                                target: name.clone(),
                                attempts,
                                error: msg.clone(),
                                raw_query: trunc_sql,
                            });
                            let _ = mgr
                                .jobs
                                .upsert_checkpoint(
                                    &job.id,
                                    name,
                                    CheckpointStatus::Failed,
                                    None,
                                    0,
                                    src_tables[name].row_count_estimate,
                                )
                                .await;
                            mgr.log_and_emit(
                                &job.id,
                                "error",
                                "pre_data_ddl",
                                Some(name),
                                &format!("Truncate failed for '{name}' after {attempts} attempt(s); skipping: {msg}"),
                                None,
                            )
                            .await;
                        }
                    }
                }
            }
        }

        let total_rows = Arc::new(AtomicI64::new(0));
        let batch_size = cfg.batch_size.clamp(100, 50_000);
        let commit_limit = cfg.transfer_options.commit_every_rows.filter(|&n| n > 0);

        if cfg.mode != CopyMode::SchemaOnly {
            let existing_cps = mgr.jobs.list_checkpoints(&job.id).await?;
            let cp_map: HashMap<String, JobCheckpointRecord> = existing_cps
                .into_iter()
                .map(|c| (c.table_name.clone(), c))
                .collect();

            if cfg.transfer_options.disable_foreign_keys {
                let tables_to_copy: Vec<String> = topo
                    .ordered_tables
                    .iter()
                    .filter(|name| !failed_tables.contains(*name))
                    .cloned()
                    .collect();
                let mut tasks = stream::iter(tables_to_copy)
                    .map(|name| {
                        let mgr = mgr.clone();
                        let job_id = job.id.clone();
                        let cfg = &cfg;
                        let cancel = cancel.clone();
                        let src_connected = Arc::clone(&src_connected);
                        let dst_connected = Arc::clone(&dst_connected);
                        let t = src_tables[&name].clone();
                        let prev_cp = cp_map.get(&name).cloned();
                        let total_rows = Arc::clone(&total_rows);
                        async move {
                            if cancel.is_cancelled() {
                                return Ok(None);
                            }
                            let mut write_session = dst_connected
                                .driver
                                .begin_write_session(&cfg.transfer_options)
                                .await?;
                            let res = copy_single_table(
                                &mgr,
                                &job_id,
                                cfg,
                                is_resume,
                                &cancel,
                                started,
                                &src_connected,
                                &dst_connected,
                                &mut *write_session,
                                &t,
                                prev_cp.as_ref(),
                                batch_size,
                                commit_limit,
                                &total_rows,
                            )
                            .await;
                            let finish_res = write_session.finish().await;
                            let failed_item = res?;
                            finish_res?;
                            Ok::<Option<FailedJobItem>, AppError>(failed_item)
                        }
                    })
                    .buffer_unordered(ASYNC_COPY_CONCURRENCY);

                while let Some(res) = tasks.next().await {
                    if let Some(item) = res? {
                        failed_tables.insert(item.target.clone());
                        failed_items.push(item);
                    }
                }
            } else {
                let mut write_session = dst_connected
                    .driver
                    .begin_write_session(&cfg.transfer_options)
                    .await?;

                for name in &topo.ordered_tables {
                    if cancel.is_cancelled() {
                        break;
                    }
                    if failed_tables.contains(name) {
                        continue;
                    }
                    let t = src_tables[name];
                    let prev_cp = cp_map.get(name);
                    if let Some(item) = copy_single_table(
                        &mgr,
                        &job.id,
                        &cfg,
                        is_resume,
                        &cancel,
                        started,
                        &src_connected,
                        &dst_connected,
                        &mut *write_session,
                        t,
                        prev_cp,
                        batch_size,
                        commit_limit,
                        &total_rows,
                    )
                    .await?
                    {
                        failed_tables.insert(item.target.clone());
                        failed_items.push(item);
                    }
                }

                write_session.finish().await?;
            }
        }

        let total_rows = total_rows.load(Ordering::Relaxed);

        if cancel.is_cancelled() {
            return Ok(serde_json::json!({ "cancelled": true, "rows_copied": total_rows }));
        }

        // Post-Data DDL & sequence sync
        let mut views_copied = 0usize;
        let mut procedures_copied = 0usize;
        let mut functions_copied = 0usize;
        let mut triggers_copied = 0usize;
        let mut events_copied = 0usize;

        if cfg.mode != CopyMode::DataOnly {
            for name in &topo.ordered_tables {
                if cancel.is_cancelled() {
                    break;
                }
                if failed_tables.contains(name) {
                    continue;
                }
                let t = src_tables[name];
                let spec = TargetTableDdlSpec {
                    schema: cfg.target_schema.clone(),
                    name: t.name.clone(),
                    columns: Vec::new(),
                    primary_key: t.primary_key.clone(),
                    indexes: t.indexes.clone(),
                    foreign_keys: t.foreign_keys.clone(),
                    charset: t.charset.clone(),
                    collation: t.collation.clone(),
                };
                for stmt in DdlGenerator::build_post_data_ddl(dst_conn.engine, &spec, &included_set)
                {
                    let res = retry_with_backoff(
                        &mgr,
                        &job.id,
                        "post_data_ddl",
                        name,
                        &cancel,
                        MAX_AUTO_RETRIES,
                        || async {
                            match dst_connected.driver.execute_ddl(&stmt).await {
                                Ok(()) => Ok(()),
                                Err(e) if is_duplicate_ddl_error(&e) => Ok(()),
                                Err(e) => Err(e),
                            }
                        },
                    )
                    .await;
                    if let Err((err, attempts)) = res {
                        let msg = err.to_string();
                        failed_items.push(FailedJobItem {
                            phase: "post_data_ddl".to_string(),
                            target: name.clone(),
                            attempts,
                            error: msg.clone(),
                            raw_query: stmt,
                        });
                        mgr.log_and_emit(
                            &job.id,
                            "error",
                            "post_data_ddl",
                            Some(name),
                            &format!(
                                "Post-Data DDL failed for '{name}' after {attempts} attempt(s); skipping: {msg}"
                            ),
                            None,
                        )
                        .await;
                    }
                }
                if let Some(pk) = &t.primary_key {
                    if pk.columns.len() == 1 {
                        let seq_res = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "post_data_ddl",
                            name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || {
                                dst_connected.driver.sync_sequences(
                                    cfg.target_schema.as_deref(),
                                    &t.name,
                                    Some(&pk.columns[0]),
                                )
                            },
                        )
                        .await;
                        if let Err((err, attempts)) = seq_res {
                            let msg = err.to_string();
                            failed_items.push(FailedJobItem {
                                phase: "sequence_sync".to_string(),
                                target: name.clone(),
                                attempts,
                                error: msg.clone(),
                                raw_query: format!(
                                    "-- sequence sync for {}.{} ({})",
                                    cfg.target_schema.as_deref().unwrap_or("default"),
                                    t.name,
                                    pk.columns[0]
                                ),
                            });
                            mgr.log_and_emit(
                                &job.id,
                                "error",
                                "post_data_ddl",
                                Some(name),
                                &format!(
                                    "Sequence sync failed for '{name}' after {attempts} attempt(s); skipping: {msg}"
                                ),
                                None,
                            )
                            .await;
                        }
                    }
                }
            }

            // Routines (Stored Procs & Functions)
            if cfg.include_procedures || cfg.include_functions {
                for ns in &src_schema.namespaces {
                    for r in &ns.routines {
                        let is_proc = r.routine_type.eq_ignore_ascii_case("procedure");
                        if (is_proc && !cfg.include_procedures)
                            || (!is_proc && !cfg.include_functions)
                        {
                            continue;
                        }
                        if cfg.conflict_policy == CopyConflictPolicy::DropAndRecreate {
                            let kind = if is_proc { "PROCEDURE" } else { "FUNCTION" };
                            let qname = quote_ident(dst_conn.engine, &r.name);
                            let drop_sql = match dst_conn.engine {
                                EngineKind::Postgres => {
                                    format!("DROP {kind} IF EXISTS {qname} CASCADE;")
                                }
                                EngineKind::Mysql | EngineKind::Mariadb => {
                                    format!("DROP {kind} IF EXISTS {qname};")
                                }
                                EngineKind::Sqlite => String::new(),
                            };
                            if !drop_sql.is_empty() {
                                let _ = dst_connected.driver.execute_ddl(&drop_sql).await;
                            }
                        }
                        let phase = if is_proc { "procedure" } else { "function" };
                        let res = retry_with_backoff(
                            &mgr,
                            &job.id,
                            phase,
                            &r.name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || async {
                                match dst_connected.driver.execute_ddl(&r.definition_sql).await {
                                    Ok(()) => Ok(()),
                                    Err(e) if is_duplicate_ddl_error(&e) => Ok(()),
                                    Err(e) => Err(e),
                                }
                            },
                        )
                        .await;
                        match res {
                            Ok(_) => {
                                if is_proc {
                                    procedures_copied += 1;
                                } else {
                                    functions_copied += 1;
                                }
                            }
                            Err((err, attempts)) => {
                                let msg = err.to_string();
                                failed_items.push(FailedJobItem {
                                    phase: phase.to_string(),
                                    target: r.name.clone(),
                                    attempts,
                                    error: msg.clone(),
                                    raw_query: r.definition_sql.clone(),
                                });
                                mgr.log_and_emit(
                                    &job.id,
                                    "error",
                                    phase,
                                    Some(&r.name),
                                    &format!(
                                        "{phase} '{}' failed after {attempts} attempt(s); skipping: {msg}",
                                        r.name
                                    ),
                                    None,
                                )
                                .await;
                            }
                        }
                    }
                }
            }

            // Views
            if cfg.include_views {
                for ns in &src_schema.namespaces {
                    for v in &ns.views {
                        if cfg.conflict_policy == CopyConflictPolicy::DropAndRecreate {
                            let qname = quote_ident(dst_conn.engine, &v.name);
                            let drop_sql = format!("DROP VIEW IF EXISTS {qname};");
                            let _ = dst_connected.driver.execute_ddl(&drop_sql).await;
                        }
                        let res = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "view",
                            &v.name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || async {
                                match dst_connected.driver.execute_ddl(&v.definition_sql).await {
                                    Ok(()) => Ok(()),
                                    Err(e) if is_duplicate_ddl_error(&e) => Ok(()),
                                    Err(e) => Err(e),
                                }
                            },
                        )
                        .await;
                        match res {
                            Ok(_) => views_copied += 1,
                            Err((err, attempts)) => {
                                let msg = err.to_string();
                                failed_items.push(FailedJobItem {
                                    phase: "view".to_string(),
                                    target: v.name.clone(),
                                    attempts,
                                    error: msg.clone(),
                                    raw_query: v.definition_sql.clone(),
                                });
                                mgr.log_and_emit(
                                    &job.id,
                                    "error",
                                    "view",
                                    Some(&v.name),
                                    &format!(
                                        "View '{}' failed after {attempts} attempt(s); skipping: {msg}",
                                        v.name
                                    ),
                                    None,
                                )
                                .await;
                            }
                        }
                    }
                }
            }

            // Triggers (created after data load so they don't fire on bulk inserts)
            if cfg.include_triggers {
                for ns in &src_schema.namespaces {
                    for tr in &ns.triggers {
                        if cfg.conflict_policy == CopyConflictPolicy::DropAndRecreate {
                            let qname = quote_ident(dst_conn.engine, &tr.name);
                            let drop_sql = match dst_conn.engine {
                                EngineKind::Postgres => {
                                    let qt = quote_ident(dst_conn.engine, &tr.table_name);
                                    format!("DROP TRIGGER IF EXISTS {qname} ON {qt};")
                                }
                                EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => {
                                    format!("DROP TRIGGER IF EXISTS {qname};")
                                }
                            };
                            let _ = dst_connected.driver.execute_ddl(&drop_sql).await;
                        }
                        let res = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "trigger",
                            &tr.name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || async {
                                match dst_connected.driver.execute_ddl(&tr.definition_sql).await {
                                    Ok(()) => Ok(()),
                                    Err(e) if is_duplicate_ddl_error(&e) => Ok(()),
                                    Err(e) => Err(e),
                                }
                            },
                        )
                        .await;
                        match res {
                            Ok(_) => triggers_copied += 1,
                            Err((err, attempts)) => {
                                let msg = err.to_string();
                                failed_items.push(FailedJobItem {
                                    phase: "trigger".to_string(),
                                    target: tr.name.clone(),
                                    attempts,
                                    error: msg.clone(),
                                    raw_query: tr.definition_sql.clone(),
                                });
                                mgr.log_and_emit(
                                    &job.id,
                                    "error",
                                    "trigger",
                                    Some(&tr.name),
                                    &format!(
                                        "Trigger '{}' failed after {attempts} attempt(s); skipping: {msg}",
                                        tr.name
                                    ),
                                    None,
                                )
                                .await;
                            }
                        }
                    }
                }
            }

            // Events (MySQL / MariaDB scheduled events)
            if cfg.include_events {
                for ns in &src_schema.namespaces {
                    for ev in &ns.events {
                        if cfg.conflict_policy == CopyConflictPolicy::DropAndRecreate {
                            let qname = quote_ident(dst_conn.engine, &ev.name);
                            let drop_sql = format!("DROP EVENT IF EXISTS {qname};");
                            let _ = dst_connected.driver.execute_ddl(&drop_sql).await;
                        }
                        let res = retry_with_backoff(
                            &mgr,
                            &job.id,
                            "event",
                            &ev.name,
                            &cancel,
                            MAX_AUTO_RETRIES,
                            || async {
                                match dst_connected.driver.execute_ddl(&ev.definition_sql).await {
                                    Ok(()) => Ok(()),
                                    Err(e) if is_duplicate_ddl_error(&e) => Ok(()),
                                    Err(e) => Err(e),
                                }
                            },
                        )
                        .await;
                        match res {
                            Ok(_) => events_copied += 1,
                            Err((err, attempts)) => {
                                let msg = err.to_string();
                                failed_items.push(FailedJobItem {
                                    phase: "event".to_string(),
                                    target: ev.name.clone(),
                                    attempts,
                                    error: msg.clone(),
                                    raw_query: ev.definition_sql.clone(),
                                });
                                mgr.log_and_emit(
                                    &job.id,
                                    "error",
                                    "event",
                                    Some(&ev.name),
                                    &format!(
                                        "Event '{}' failed after {attempts} attempt(s); skipping: {msg}",
                                        ev.name
                                    ),
                                    None,
                                )
                                .await;
                            }
                        }
                    }
                }
            }
        }

        if matches!(dst_conn.engine, EngineKind::Mysql | EngineKind::Mariadb)
            && cfg.mode != CopyMode::SchemaOnly
            && !topo.ordered_tables.is_empty()
        {
            let q_tables = topo
                .ordered_tables
                .iter()
                .map(|name| {
                    crate::core::identifiers::quote_qualified(
                        dst_conn.engine,
                        cfg.target_schema.as_deref(),
                        name,
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let analyze_sql = format!("ANALYZE TABLE {q_tables};");
            let _ = dst_connected.driver.execute_ddl(&analyze_sql).await;
        }

        Ok(serde_json::json!({
            "tables_copied": topo.ordered_tables.len().saturating_sub(failed_tables.len()),
            "failed_count": failed_items.len(),
            "failed_items": failed_items,
            "rows_copied": total_rows,
            "views_copied": views_copied,
            "procedures_copied": procedures_copied,
            "functions_copied": functions_copied,
            "triggers_copied": triggers_copied,
            "events_copied": events_copied,
            "duration_ms": started.elapsed().as_millis() as u64,
        }))
    }
}

fn engines_compatible(a: EngineKind, b: EngineKind) -> bool {
    a == b
        || matches!(
            (a, b),
            (EngineKind::Mysql, EngineKind::Mariadb) | (EngineKind::Mariadb, EngineKind::Mysql)
        )
}

#[allow(clippy::too_many_arguments)]
async fn copy_single_table(
    mgr: &JobManager,
    job_id: &str,
    cfg: &CopyJobConfig,
    is_resume: bool,
    cancel: &CancellationToken,
    started: Instant,
    src_connected: &ConnectedDriver,
    dst_connected: &ConnectedDriver,
    write_session: &mut dyn WriteSession,
    t: &NormalizedTable,
    prev_cp: Option<&JobCheckpointRecord>,
    batch_size: usize,
    commit_limit: Option<usize>,
    total_rows: &AtomicI64,
) -> Result<Option<FailedJobItem>, AppError> {
    let name = &t.name;
    let tx_check = cfg.transfer_options.transaction_check
        || cfg.transaction_check_tables.iter().any(|tbl| tbl == name);

    if let Some(cp) = prev_cp {
        if cp.status == CheckpointStatus::Completed && !tx_check {
            total_rows.fetch_add(cp.rows_processed, Ordering::Relaxed);
            return Ok(None);
        }
    }

    let cols: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
    let pk_cols: Vec<String> = t
        .primary_key
        .as_ref()
        .map(|pk| pk.columns.clone())
        .unwrap_or_default();
    let pk_indices: Vec<usize> = pk_cols
        .iter()
        .filter_map(|pk| cols.iter().position(|c| c == pk))
        .collect();

    let mut rows_done = prev_cp.map(|c| c.rows_processed).unwrap_or(0);
    let est_total = prev_cp
        .and_then(|c| c.rows_total_estimate)
        .or(t.row_count_estimate);
    let mut last_pk_vals: Option<Vec<CanonicalValue>> = prev_cp
        .and_then(|c| c.last_pk_json.as_ref())
        .and_then(|v| serde_json::from_value::<Vec<CanonicalValue>>(v.clone()).ok());
    let mut use_ignore = is_resume
        && prev_cp
            .map(|c| c.status == CheckpointStatus::Copying)
            .unwrap_or(false);

    // Transaction Check Delta Pass on resume
    if tx_check && is_resume && !pk_cols.is_empty() && prev_cp.is_some() {
        if let Some(ref max_pk) = last_pk_vals.clone() {
            let mut delta_cursor: Option<Vec<CanonicalValue>> = None;
            let mut delta_synced: u64 = 0;
            write_session.begin_tx().await?;
            let mut rows_in_tx: usize = 0;

            loop {
                if cancel.is_cancelled() {
                    break;
                }
                let delta_batch = src_connected
                    .driver
                    .read_updated_batch(
                        None,
                        &t.name,
                        &cols,
                        &pk_cols,
                        delta_cursor.as_deref(),
                        max_pk,
                        None,
                        None,
                        None,
                        batch_size,
                    )
                    .await?;
                if delta_batch.is_empty() {
                    break;
                }
                delta_cursor = delta_batch
                    .last()
                    .map(|r| pk_indices.iter().map(|&i| r[i].clone()).collect());
                if let Err(e) = write_session
                    .insert_batch(
                        cfg.target_schema.as_deref(),
                        &t.name,
                        &cols,
                        &delta_batch,
                        InsertMode::Upsert {
                            pk_columns: &pk_cols,
                        },
                    )
                    .await
                {
                    let _ = write_session.rollback().await;
                    return Err(e);
                }
                delta_synced += delta_batch.len() as u64;
                rows_in_tx += delta_batch.len();
                if commit_limit.map(|lim| rows_in_tx >= lim).unwrap_or(false) {
                    write_session.commit().await?;
                    rows_in_tx = 0;
                    write_session.begin_tx().await?;
                }
                if delta_batch.len() < batch_size {
                    break;
                }
            }

            if cancel.is_cancelled() {
                let _ = write_session.rollback().await;
                return Ok(None);
            }
            write_session.commit().await?;
            if delta_synced > 0 {
                mgr.log_and_emit(
                    job_id,
                    "info",
                    "transaction_check",
                    Some(name),
                    &format!("Transaction check upserted {delta_synced} rows in '{name}'"),
                    None,
                )
                .await;
            }
        }
    }

    if prev_cp
        .map(|c| c.status == CheckpointStatus::Completed)
        .unwrap_or(false)
    {
        total_rows.fetch_add(rows_done, Ordering::Relaxed);
        return Ok(None);
    }

    mgr.jobs
        .upsert_checkpoint(
            job_id,
            name,
            CheckpointStatus::Copying,
            prev_cp.and_then(|c| c.last_pk_json.as_ref()),
            rows_done,
            est_total,
        )
        .await?;

    mgr.log_and_emit(
        job_id,
        "info",
        "copy",
        Some(name),
        &format!("Cloning table '{name}'"),
        None,
    )
    .await;

    let mut last_raw_query = format_select_preview(None, &t.name, &cols, None, batch_size);
    let mut table_succeeded = false;
    let mut last_table_err: Option<(AppError, u32)> = None;

    for attempt in 1..=(MAX_AUTO_RETRIES + 1) {
        if cancel.is_cancelled() {
            break;
        }

        let attempt_res: Result<(), AppError> = async {
            write_session.begin_tx().await?;
            let mut rows_since_commit: usize = 0;

            loop {
                if cancel.is_cancelled() {
                    break;
                }
                last_raw_query = format_select_preview(None, &t.name, &cols, None, batch_size);
                let batch = src_connected
                    .driver
                    .read_table_batch(
                        None,
                        &t.name,
                        &cols,
                        &pk_cols,
                        last_pk_vals.as_deref(),
                        None,
                        batch_size,
                    )
                    .await?;
                if batch.is_empty() {
                    break;
                }

                let batch_len = batch.len() as i64;
                let next_pk = if !pk_cols.is_empty() {
                    batch
                        .last()
                        .map(|r| pk_indices.iter().map(|&i| r[i].clone()).collect::<Vec<_>>())
                } else {
                    None
                };

                let mode = if tx_check && !pk_cols.is_empty() {
                    InsertMode::Upsert {
                        pk_columns: &pk_cols,
                    }
                } else if use_ignore {
                    InsertMode::IgnoreConflicts
                } else {
                    InsertMode::Insert
                };

                last_raw_query =
                    format_insert_preview(cfg.target_schema.as_deref(), &t.name, &cols, &batch);
                write_session
                    .insert_batch(cfg.target_schema.as_deref(), &t.name, &cols, &batch, mode)
                    .await?;

                use_ignore = false;
                rows_done += batch_len;
                rows_since_commit += batch.len();
                last_pk_vals = next_pk.clone();
                let pk_json = next_pk.and_then(|v| serde_json::to_value(v).ok());

                if commit_limit
                    .map(|lim| rows_since_commit >= lim)
                    .unwrap_or(false)
                {
                    write_session.commit().await?;
                    mgr.jobs
                        .upsert_checkpoint(
                            job_id,
                            name,
                            CheckpointStatus::Copying,
                            pk_json.as_ref(),
                            rows_done,
                            est_total,
                        )
                        .await?;
                    rows_since_commit = 0;
                    write_session.begin_tx().await?;
                }

                let rps = (total_rows.load(Ordering::Relaxed) + rows_done) as f64
                    / started.elapsed().as_secs_f64().max(0.001);
                mgr.emit(
                    job_id,
                    JobSseEvent::Progress {
                        job_id: job_id.to_string(),
                        table_name: name.clone(),
                        status: CheckpointStatus::Copying,
                        rows_processed: rows_done,
                        rows_total_estimate: est_total,
                        rows_per_sec: rps,
                        eta_seconds: compute_eta_seconds(rows_done, est_total, rps),
                    },
                )
                .await;

                if pk_cols.is_empty() || (batch_len as usize) < batch_size {
                    break;
                }
            }

            if cancel.is_cancelled() {
                let _ = write_session.rollback().await;
                return Ok(());
            }
            write_session.commit().await?;
            if !is_resume && cfg.mode != CopyMode::DataOnly {
                if let Ok(dst_count) = dst_connected
                    .driver
                    .count_rows(cfg.target_schema.as_deref(), name, None)
                    .await
                {
                    if dst_count < rows_done {
                        return Err(AppError::Driver(format!(
                            "Row count mismatch on '{name}': copied {rows_done} rows, but target has {dst_count}"
                        )));
                    }
                }
            }
            Ok(())
        }
        .await;

        match attempt_res {
            Ok(()) => {
                table_succeeded = true;
                break;
            }
            Err(err) => {
                let _ = write_session.rollback().await;
                if attempt > MAX_AUTO_RETRIES || cancel.is_cancelled() {
                    last_table_err = Some((err, attempt));
                    break;
                }
                let backoff_ms = 250u64 * (1u64 << (attempt - 1).min(3));
                mgr.log_and_emit(
                    job_id,
                    "warn",
                    "copy",
                    Some(name),
                    &format!(
                        "Retry {attempt}/{MAX_AUTO_RETRIES} for table '{name}' in {backoff_ms}ms after error: {err}"
                    ),
                    None,
                )
                .await;
                tokio::select! {
                    _ = cancel.cancelled() => {
                        last_table_err = Some((err, attempt));
                        break;
                    }
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
            }
        }
    }

    if cancel.is_cancelled() {
        return Ok(None);
    }

    if !table_succeeded {
        if let Some((err, attempts)) = last_table_err {
            let msg = err.to_string();
            let _ = mgr
                .jobs
                .upsert_checkpoint(
                    job_id,
                    name,
                    CheckpointStatus::Failed,
                    None,
                    rows_done,
                    est_total,
                )
                .await;
            mgr.log_and_emit(
                job_id,
                "error",
                "copy",
                Some(name),
                &format!("Table '{name}' failed after {attempts} attempt(s); skipping: {msg}"),
                None,
            )
            .await;
            mgr.emit(
                job_id,
                JobSseEvent::Progress {
                    job_id: job_id.to_string(),
                    table_name: name.clone(),
                    status: CheckpointStatus::Failed,
                    rows_processed: rows_done,
                    rows_total_estimate: est_total,
                    rows_per_sec: 0.0,
                    eta_seconds: None,
                },
            )
            .await;
            return Ok(Some(FailedJobItem {
                phase: "data_copy".to_string(),
                target: name.clone(),
                attempts,
                error: msg,
                raw_query: last_raw_query,
            }));
        }
        return Ok(None);
    }

    let running_total = total_rows.fetch_add(rows_done, Ordering::Relaxed) + rows_done;
    mgr.jobs
        .upsert_checkpoint(
            job_id,
            name,
            CheckpointStatus::Completed,
            None,
            rows_done,
            est_total,
        )
        .await?;

    mgr.emit(
        job_id,
        JobSseEvent::Progress {
            job_id: job_id.to_string(),
            table_name: name.clone(),
            status: CheckpointStatus::Completed,
            rows_processed: rows_done,
            rows_total_estimate: est_total,
            rows_per_sec: running_total as f64 / started.elapsed().as_secs_f64().max(0.001),
            eta_seconds: Some(0),
        },
    )
    .await;

    Ok(None)
}
