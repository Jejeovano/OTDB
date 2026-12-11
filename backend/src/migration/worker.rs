use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio_util::sync::CancellationToken;

use crate::{
    core::{schema::EngineKind, value::CanonicalValue},
    db::repo_jobs::{CheckpointStatus, JobRecord},
    drivers::InsertMode,
    error::AppError,
    jobs::manager::{
        compute_eta_seconds, format_insert_preview, format_select_preview, retry_with_backoff,
        FailedJobItem, JobManager, JobSseEvent, MAX_AUTO_RETRIES,
    },
    migration::{
        ddl_gen::{is_duplicate_ddl_error, DdlGenerator},
        planner::{
            effective_where_clause, MigrationPlanRequest, MigrationPlanner, TableMigrationSpec,
        },
        transforms::{
            ColumnProjectionSpec, CompiledMergeRule, CompiledSplitRule, MergeProjectionSpec,
            RowProjector, ValueTransform,
        },
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PkCheckpointEntry {
    column: String,
    value: CanonicalValue,
}

pub struct MigrationWorker;

impl MigrationWorker {
    pub async fn run(
        mgr: &JobManager,
        job: &JobRecord,
        is_resume: bool,
        cancel: CancellationToken,
        started: Instant,
    ) -> Result<JsonValue, AppError> {
        let req: MigrationPlanRequest = serde_json::from_value(job.config.clone())
            .map_err(|e| AppError::Internal(format!("invalid migration job config: {e}")))?;

        mgr.log_and_emit(
            &job.id,
            "info",
            "init",
            None,
            if is_resume {
                "Resuming migration from last committed checkpoints"
            } else {
                "Starting cross-engine migration job"
            },
            None,
        )
        .await;

        let mut src_conn = mgr
            .connections
            .get_resolved(&req.source_connection_id)
            .await?;
        if let Some(db) = req
            .source_database
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            src_conn.database_name = Some(db.to_string());
        }
        let mut dst_conn = mgr
            .connections
            .get_resolved(&req.target_connection_id)
            .await?;
        if let Some(db) = req
            .target_database
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            dst_conn.database_name = Some(db.to_string());
        }

        let src_connected = mgr.drivers.connect(&src_conn).await?;
        let dst_connected = mgr.drivers.connect(&dst_conn).await?;

        let src_schema = src_connected
            .driver
            .introspect_schema(&req.source_connection_id)
            .await?;
        let preset = match &req.preset_id {
            Some(pid) if !pid.trim().is_empty() => Some(mgr.presets.get(pid).await?),
            _ => None,
        };

        let plan =
            MigrationPlanner::build_plan(&src_schema, dst_conn.engine, preset.as_ref(), &req)?;

        let existing_cps = mgr.jobs.list_checkpoints(&job.id).await?;
        let cp_map: HashMap<String, _> = existing_cps
            .into_iter()
            .map(|c| (c.table_name.clone(), c))
            .collect();

        let mut failed_tables: HashSet<String> = HashSet::new();
        let mut failed_items: Vec<FailedJobItem> = Vec::new();

        if !is_resume {
            for t in &plan.tables {
                let eff_where = req
                    .tables
                    .iter()
                    .find(|s| s.table_name == t.source_table)
                    .and_then(|s| {
                        src_schema
                            .namespaces
                            .iter()
                            .flat_map(|ns| ns.tables.iter())
                            .find(|st| st.name == t.source_table)
                            .and_then(|st| effective_where_clause(src_conn.engine, st, s))
                    });
                let est = src_connected
                    .driver
                    .count_rows(None, &t.source_table, eff_where.as_deref())
                    .await
                    .ok()
                    .or(t.row_count_estimate);
                mgr.jobs
                    .upsert_checkpoint(
                        &job.id,
                        &t.source_table,
                        CheckpointStatus::Pending,
                        None,
                        0,
                        est,
                    )
                    .await?;
            }

            // Phase 1: Pre-Data DDL (Tables + PKs only)
            mgr.log_and_emit(
                &job.id,
                "info",
                "pre_data_ddl",
                None,
                "Executing Pre-Data DDL on target database",
                None,
            )
            .await;
            for t in &plan.tables {
                if cancel.is_cancelled() {
                    return Ok(serde_json::json!({ "cancelled": true }));
                }
                let res = retry_with_backoff(
                    &mgr,
                    &job.id,
                    "pre_data_ddl",
                    &t.target_table,
                    &cancel,
                    MAX_AUTO_RETRIES,
                    || dst_connected.driver.execute_ddl(&t.pre_data_ddl),
                )
                .await;
                if let Err((err, attempts)) = res {
                    let msg = err.to_string();
                    failed_tables.insert(t.source_table.clone());
                    failed_items.push(FailedJobItem {
                        phase: "pre_data_ddl".to_string(),
                        target: t.target_table.clone(),
                        attempts,
                        error: msg.clone(),
                        raw_query: t.pre_data_ddl.clone(),
                    });
                    let _ = mgr
                        .jobs
                        .upsert_checkpoint(
                            &job.id,
                            &t.source_table,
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
                        Some(&t.source_table),
                        &format!(
                            "Pre-Data DDL failed for '{}' after {attempts} attempt(s); skipping table: {msg}",
                            t.target_table
                        ),
                        None,
                    )
                    .await;
                    mgr.emit(
                        &job.id,
                        JobSseEvent::Progress {
                            job_id: job.id.clone(),
                            table_name: t.source_table.clone(),
                            status: CheckpointStatus::Failed,
                            rows_processed: 0,
                            rows_total_estimate: t.row_count_estimate,
                            rows_per_sec: 0.0,
                            eta_seconds: None,
                        },
                    )
                    .await;
                }
            }
        }

        let spec_map: HashMap<&str, &TableMigrationSpec> = req
            .tables
            .iter()
            .map(|s| (s.table_name.as_str(), s))
            .collect();
        let mut src_table_map = HashMap::new();
        for ns in &src_schema.namespaces {
            for t in &ns.tables {
                src_table_map.insert(t.name.as_str(), t);
            }
        }

        let batch_size = req.batch_size.clamp(100, 50_000);
        let commit_limit = req.transfer_options.commit_every_rows.filter(|&n| n > 0);
        let mut write_session = dst_connected
            .driver
            .begin_write_session(&req.transfer_options)
            .await?;

        let mut total_rows_migrated: i64 = 0;

        // Phase 2: Batched Transactional Data Transfer
        for planned in &plan.tables {
            if cancel.is_cancelled() {
                break;
            }
            if failed_tables.contains(&planned.source_table) {
                continue;
            }

            let spec = spec_map[planned.source_table.as_str()];
            let tx_check =
                req.transfer_options.transaction_check || spec.transaction_check.unwrap_or(false);

            let prev_cp = cp_map.get(&planned.source_table);
            if let Some(cp) = prev_cp {
                if cp.status == CheckpointStatus::Completed && !tx_check {
                    total_rows_migrated += cp.rows_processed;
                    continue;
                }
            }

            let src_table = src_table_map[planned.source_table.as_str()];

            let included_set: std::collections::HashSet<&str> =
                spec.included_columns.iter().map(String::as_str).collect();
            let active_src_cols: Vec<String> = src_table
                .columns
                .iter()
                .filter(|c| included_set.is_empty() || included_set.contains(c.name.as_str()))
                .map(|c| c.name.clone())
                .collect();

            let mut read_cols = active_src_cols.clone();
            for mr in &spec.merge_rules {
                for sc in &mr.source_columns {
                    if !read_cols.iter().any(|c| c == sc) {
                        read_cols.push(sc.clone());
                    }
                }
            }
            for pk_col in &planned.pk_columns {
                if !read_cols.iter().any(|c| c == pk_col) {
                    read_cols.push(pk_col.clone());
                }
            }

            let pk_indices: Vec<usize> = planned
                .pk_columns
                .iter()
                .filter_map(|pk| read_cols.iter().position(|c| c == pk))
                .collect();

            let mut split_map: HashMap<&str, CompiledSplitRule> = HashMap::new();
            for sr in &spec.split_rules {
                split_map.insert(
                    sr.source_column.as_str(),
                    CompiledSplitRule::compile(sr.clone())?,
                );
            }

            let mut compiled_merges: Vec<CompiledMergeRule> =
                Vec::with_capacity(spec.merge_rules.len());
            let mut drop_by_merge: std::collections::HashSet<&str> =
                std::collections::HashSet::new();
            for mr in &spec.merge_rules {
                compiled_merges.push(CompiledMergeRule::compile(mr.clone())?);
                if !mr.keep_source_columns {
                    for sc in &mr.source_columns {
                        drop_by_merge.insert(sc.as_str());
                    }
                }
            }

            let build_col_transforms = |col_name: &str| -> Vec<ValueTransform> {
                let mut transforms = spec
                    .column_transforms
                    .get(col_name)
                    .cloned()
                    .unwrap_or_default();
                if dst_conn.engine == EngineKind::Postgres
                    && !transforms.contains(&ValueTransform::StripNulBytes)
                {
                    transforms.push(ValueTransform::StripNulBytes);
                }
                if matches!(src_conn.engine, EngineKind::Mysql | EngineKind::Mariadb)
                    && !transforms.contains(&ValueTransform::ZeroDateToNull)
                {
                    transforms.push(ValueTransform::ZeroDateToNull);
                }
                transforms
            };

            let mut proj_specs = Vec::new();
            let mut target_cols = Vec::new();
            for (idx, col_name) in active_src_cols.iter().enumerate() {
                let transforms = build_col_transforms(col_name);
                let split = split_map.get(col_name.as_str()).cloned();
                let keep_source = split
                    .as_ref()
                    .map(|s| s.rule.keep_source_column)
                    .unwrap_or(true)
                    && !drop_by_merge.contains(col_name.as_str());
                if keep_source {
                    let target_col_name = spec
                        .column_renames
                        .get(col_name)
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(col_name)
                        .to_string();
                    target_cols.push(target_col_name);
                }
                if let Some(sr) = &split {
                    for out_c in &sr.rule.outputs {
                        target_cols.push(out_c.name.clone());
                    }
                }
                proj_specs.push(ColumnProjectionSpec {
                    source_index: idx,
                    transforms,
                    keep_source,
                    split,
                });
            }

            let mut merge_specs = Vec::with_capacity(compiled_merges.len());
            for cm in compiled_merges {
                let mut source_indices = Vec::with_capacity(cm.rule.source_columns.len());
                for sc in &cm.rule.source_columns {
                    let idx = read_cols.iter().position(|c| c == sc).ok_or_else(|| {
                        AppError::Validation(format!(
                            "merge rule for '{}' references unknown column '{}'",
                            cm.rule.target_column, sc
                        ))
                    })?;
                    source_indices.push((idx, build_col_transforms(sc)));
                }
                target_cols.push(cm.rule.target_column.trim().to_string());
                merge_specs.push(MergeProjectionSpec {
                    source_indices,
                    merge: cm,
                });
            }
            let projector = RowProjector::with_merges(proj_specs, merge_specs);
            let effective_where = effective_where_clause(src_conn.engine, src_table, spec);

            let mut rows_done = prev_cp.map(|c| c.rows_processed).unwrap_or(0);
            let est_total = prev_cp
                .and_then(|c| c.rows_total_estimate)
                .or(planned.row_count_estimate);
            let mut last_pk_vals: Option<Vec<CanonicalValue>> = prev_cp
                .and_then(|c| c.last_pk_json.as_ref())
                .and_then(|v| serde_json::from_value::<Vec<PkCheckpointEntry>>(v.clone()).ok())
                .map(|entries| entries.into_iter().map(|e| e.value).collect());

            if prev_cp
                .map(|c| c.status == CheckpointStatus::Completed)
                .unwrap_or(false)
            {
                total_rows_migrated += rows_done;
                continue;
            }

            let mut use_ignore_conflicts = is_resume
                && prev_cp
                    .map(|c| c.status == CheckpointStatus::Copying)
                    .unwrap_or(false);

            mgr.jobs
                .upsert_checkpoint(
                    &job.id,
                    &planned.source_table,
                    CheckpointStatus::Copying,
                    prev_cp.and_then(|c| c.last_pk_json.as_ref()),
                    rows_done,
                    est_total,
                )
                .await?;

            mgr.log_and_emit(
                &job.id,
                "info",
                "copy",
                Some(&planned.source_table),
                &format!(
                    "Transferring table '{}' -> '{}'",
                    planned.source_table, planned.target_table
                ),
                None,
            )
            .await;

            let mut last_raw_query = format_select_preview(
                None,
                &planned.source_table,
                &read_cols,
                effective_where.as_deref(),
                batch_size,
            );
            let mut table_succeeded = false;
            let mut last_table_err: Option<(AppError, u32)> = None;

            for attempt in 1..=(MAX_AUTO_RETRIES + 1) {
                if cancel.is_cancelled() {
                    break;
                }

                let attempt_res: Result<(), AppError> = async {
                    if !planned.has_primary_key && use_ignore_conflicts {
                        let trunc_sql = DdlGenerator::build_truncate_table(
                            dst_conn.engine,
                            req.target_schema.as_deref(),
                            &planned.target_table,
                        );
                        last_raw_query = trunc_sql.clone();
                        dst_connected.driver.execute_ddl(&trunc_sql).await?;
                        rows_done = 0;
                        last_pk_vals = None;
                        use_ignore_conflicts = false;
                    }

                    // Transaction Check Delta Pass: sync already-migrated rows (pk <= last_pk) before continuing
                    if tx_check && is_resume && planned.has_primary_key && prev_cp.is_some() {
                        if let Some(ref max_pk) = last_pk_vals.clone() {
                            let mut delta_cursor: Option<Vec<CanonicalValue>> = None;
                            let mut delta_synced: u64 = 0;
                            let since = prev_cp.map(|c| c.updated_at.as_str());

                            write_session.begin_tx().await?;
                            let mut rows_in_tx: usize = 0;
                            loop {
                                if cancel.is_cancelled() {
                                    break;
                                }
                                last_raw_query = format_select_preview(
                                    None,
                                    &planned.source_table,
                                    &read_cols,
                                    effective_where.as_deref(),
                                    batch_size,
                                );
                                let delta_batch = src_connected
                                    .driver
                                    .read_updated_batch(
                                        None,
                                        &planned.source_table,
                                        &read_cols,
                                        &planned.pk_columns,
                                        delta_cursor.as_deref(),
                                        max_pk,
                                        spec.updated_at_column.as_deref(),
                                        since,
                                        effective_where.as_deref(),
                                        batch_size,
                                    )
                                    .await?;
                                if delta_batch.is_empty() {
                                    break;
                                }
                                delta_cursor = delta_batch
                                    .last()
                                    .map(|r| pk_indices.iter().map(|&i| r[i].clone()).collect());
                                let projected: Vec<Vec<CanonicalValue>> = delta_batch
                                    .iter()
                                    .map(|r| projector.project_row(r))
                                    .collect();

                                let mode = InsertMode::Upsert {
                                    pk_columns: &planned.pk_columns,
                                };
                                last_raw_query = format_insert_preview(
                                    req.target_schema.as_deref(),
                                    &planned.target_table,
                                    &target_cols,
                                    &projected,
                                );
                                write_session
                                    .insert_batch(
                                        req.target_schema.as_deref(),
                                        &planned.target_table,
                                        &target_cols,
                                        &projected,
                                        mode,
                                    )
                                    .await?;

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
                                return Ok(());
                            }
                            write_session.commit().await?;
                            if delta_synced > 0 {
                                mgr.log_and_emit(
                                    &job.id,
                                    "info",
                                    "transaction_check",
                                    Some(&planned.source_table),
                                    &format!(
                                        "Transaction check upserted {delta_synced} updated row(s) in '{}' before resuming",
                                        planned.source_table
                                    ),
                                    None,
                                )
                                .await;
                            }
                        }
                    }

                    write_session.begin_tx().await?;
                    let mut rows_since_commit: usize = 0;

                    loop {
                        if cancel.is_cancelled() {
                            break;
                        }

                        last_raw_query = format_select_preview(
                            None,
                            &planned.source_table,
                            &read_cols,
                            effective_where.as_deref(),
                            batch_size,
                        );
                        let batch = src_connected
                            .driver
                            .read_table_batch(
                                None,
                                &planned.source_table,
                                &read_cols,
                                &planned.pk_columns,
                                last_pk_vals.as_deref(),
                                effective_where.as_deref(),
                                batch_size,
                            )
                            .await?;

                        if batch.is_empty() {
                            break;
                        }

                        let batch_len = batch.len() as i64;
                        let next_pk_vals: Option<Vec<CanonicalValue>> = if planned.has_primary_key {
                            batch
                                .last()
                                .map(|last_row| pk_indices.iter().map(|&i| last_row[i].clone()).collect())
                        } else {
                            None
                        };

                        let projected_rows: Vec<Vec<CanonicalValue>> =
                            batch.iter().map(|r| projector.project_row(r)).collect();

                        let mode = if tx_check && planned.has_primary_key {
                            InsertMode::Upsert {
                                pk_columns: &planned.pk_columns,
                            }
                        } else if use_ignore_conflicts {
                            InsertMode::IgnoreConflicts
                        } else {
                            InsertMode::Insert
                        };

                        last_raw_query = format_insert_preview(
                            req.target_schema.as_deref(),
                            &planned.target_table,
                            &target_cols,
                            &projected_rows,
                        );
                        write_session
                            .insert_batch(
                                req.target_schema.as_deref(),
                                &planned.target_table,
                                &target_cols,
                                &projected_rows,
                                mode,
                            )
                            .await?;

                        use_ignore_conflicts = false;
                        rows_done += batch_len;
                        rows_since_commit += batch.len();
                        last_pk_vals = next_pk_vals.clone();

                        let pk_json = next_pk_vals.as_ref().map(|vals| {
                            let entries: Vec<PkCheckpointEntry> = planned
                                .pk_columns
                                .iter()
                                .zip(vals.iter())
                                .map(|(col, val)| PkCheckpointEntry {
                                    column: col.clone(),
                                    value: val.clone(),
                                })
                                .collect();
                            serde_json::to_value(entries).unwrap_or(JsonValue::Null)
                        });

                        let should_commit = commit_limit
                            .map(|lim| rows_since_commit >= lim)
                            .unwrap_or(false);
                        if should_commit {
                            write_session.commit().await?;
                            mgr.jobs
                                .upsert_checkpoint(
                                    &job.id,
                                    &planned.source_table,
                                    CheckpointStatus::Copying,
                                    pk_json.as_ref(),
                                    rows_done,
                                    est_total,
                                )
                                .await?;
                            rows_since_commit = 0;
                            write_session.begin_tx().await?;
                        }

                        let elapsed = started.elapsed().as_secs_f64().max(0.001);
                        let rps = (total_rows_migrated + rows_done) as f64 / elapsed;
                        let eta = compute_eta_seconds(rows_done, est_total, rps);

                        mgr.emit(
                            &job.id,
                            JobSseEvent::Progress {
                                job_id: job.id.clone(),
                                table_name: planned.source_table.clone(),
                                status: CheckpointStatus::Copying,
                                rows_processed: rows_done,
                                rows_total_estimate: est_total,
                                rows_per_sec: rps,
                                eta_seconds: eta,
                            },
                        )
                        .await;

                        if !planned.has_primary_key || (batch_len as usize) < batch_size {
                            break;
                        }
                    }

                    if cancel.is_cancelled() {
                        let _ = write_session.rollback().await;
                        return Ok(());
                    }

                    write_session.commit().await?;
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
                            &job.id,
                            "warn",
                            "copy",
                            Some(&planned.source_table),
                            &format!(
                                "Retry {attempt}/{MAX_AUTO_RETRIES} for table '{}' in {backoff_ms}ms after error: {err}",
                                planned.source_table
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
                break;
            }

            if !table_succeeded {
                if let Some((err, attempts)) = last_table_err {
                    let msg = err.to_string();
                    failed_tables.insert(planned.source_table.clone());
                    failed_items.push(FailedJobItem {
                        phase: "data_copy".to_string(),
                        target: planned.target_table.clone(),
                        attempts,
                        error: msg.clone(),
                        raw_query: last_raw_query,
                    });
                    let _ = mgr
                        .jobs
                        .upsert_checkpoint(
                            &job.id,
                            &planned.source_table,
                            CheckpointStatus::Failed,
                            None,
                            rows_done,
                            est_total,
                        )
                        .await;
                    mgr.log_and_emit(
                        &job.id,
                        "error",
                        "copy",
                        Some(&planned.source_table),
                        &format!(
                            "Table '{}' failed after {attempts} attempt(s); skipping: {msg}",
                            planned.source_table
                        ),
                        None,
                    )
                    .await;
                    mgr.emit(
                        &job.id,
                        JobSseEvent::Progress {
                            job_id: job.id.clone(),
                            table_name: planned.source_table.clone(),
                            status: CheckpointStatus::Failed,
                            rows_processed: rows_done,
                            rows_total_estimate: est_total,
                            rows_per_sec: 0.0,
                            eta_seconds: None,
                        },
                    )
                    .await;
                }
                continue;
            }

            total_rows_migrated += rows_done;
            mgr.jobs
                .upsert_checkpoint(
                    &job.id,
                    &planned.source_table,
                    CheckpointStatus::Completed,
                    None,
                    rows_done,
                    est_total,
                )
                .await?;

            mgr.emit(
                &job.id,
                JobSseEvent::Progress {
                    job_id: job.id.clone(),
                    table_name: planned.source_table.clone(),
                    status: CheckpointStatus::Completed,
                    rows_processed: rows_done,
                    rows_total_estimate: est_total,
                    rows_per_sec: total_rows_migrated as f64
                        / started.elapsed().as_secs_f64().max(0.001),
                    eta_seconds: Some(0),
                },
            )
            .await;
        }

        write_session.finish().await?;

        if cancel.is_cancelled() {
            return Ok(
                serde_json::json!({ "cancelled": true, "rows_migrated": total_rows_migrated }),
            );
        }

        // Phase 3: Post-Data DDL (Indexes, FKs, Sequence Sync)
        mgr.log_and_emit(
            &job.id,
            "info",
            "post_data_ddl",
            None,
            "Applying Post-Data DDL (indexes, foreign keys, and sequence high-water marks)",
            None,
        )
        .await;

        for t in &plan.tables {
            if cancel.is_cancelled() {
                break;
            }
            if failed_tables.contains(&t.source_table) {
                continue;
            }
            for stmt in &t.post_data_ddl {
                let res = retry_with_backoff(
                    &mgr,
                    &job.id,
                    "post_data_ddl",
                    &t.target_table,
                    &cancel,
                    MAX_AUTO_RETRIES,
                    || async {
                        match dst_connected.driver.execute_ddl(stmt).await {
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
                        target: t.target_table.clone(),
                        attempts,
                        error: msg.clone(),
                        raw_query: stmt.clone(),
                    });
                    mgr.log_and_emit(
                        &job.id,
                        "error",
                        "post_data_ddl",
                        Some(&t.source_table),
                        &format!(
                            "Post-Data DDL failed for '{}' after {attempts} attempt(s); skipping: {msg}",
                            t.target_table
                        ),
                        None,
                    )
                    .await;
                }
            }
            if t.pk_columns.len() == 1 {
                let seq_res = retry_with_backoff(
                    &mgr,
                    &job.id,
                    "post_data_ddl",
                    &t.target_table,
                    &cancel,
                    MAX_AUTO_RETRIES,
                    || {
                        dst_connected.driver.sync_sequences(
                            req.target_schema.as_deref(),
                            &t.target_table,
                            Some(&t.pk_columns[0]),
                        )
                    },
                )
                .await;
                if let Err((err, attempts)) = seq_res {
                    let msg = err.to_string();
                    failed_items.push(FailedJobItem {
                        phase: "sequence_sync".to_string(),
                        target: t.target_table.clone(),
                        attempts,
                        error: msg.clone(),
                        raw_query: format!(
                            "-- sequence sync for {}.{} ({})",
                            req.target_schema.as_deref().unwrap_or("default"),
                            t.target_table,
                            t.pk_columns[0]
                        ),
                    });
                    mgr.log_and_emit(
                        &job.id,
                        "error",
                        "post_data_ddl",
                        Some(&t.source_table),
                        &format!(
                            "Sequence sync failed for '{}' after {attempts} attempt(s); skipping: {msg}",
                            t.target_table
                        ),
                        None,
                    )
                    .await;
                }
            }
        }

        Ok(serde_json::json!({
            "tables_migrated": plan.tables.len().saturating_sub(failed_tables.len()),
            "failed_count": failed_items.len(),
            "failed_items": failed_items,
            "rows_migrated": total_rows_migrated,
            "duration_ms": started.elapsed().as_millis() as u64,
        }))
    }
}
