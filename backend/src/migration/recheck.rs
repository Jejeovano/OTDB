use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio_util::sync::CancellationToken;

use crate::{
    core::{schema::EngineKind, value::CanonicalValue},
    db::repo_jobs::{CheckpointStatus, JobRecord, JobType},
    error::AppError,
    jobs::manager::{JobManager, JobSseEvent},
    migration::{
        planner::{effective_where_clause, MigrationPlanRequest, MigrationPlanner},
        transforms::{
            ColumnProjectionSpec, CompiledMergeRule, CompiledSplitRule, MergeProjectionSpec,
            RowProjector, ValueTransform,
        },
    },
};

const MAX_DETAILED_DIFFS_PER_TABLE: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecheckLevel {
    Count,
    Checksum,
}

impl Default for RecheckLevel {
    fn default() -> Self {
        Self::Checksum
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecheckJobRequest {
    pub migration_job_id: Option<String>,
    pub source_connection_id: Option<String>,
    pub target_connection_id: Option<String>,
    pub source_database: Option<String>,
    pub target_database: Option<String>,
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default)]
    pub level: RecheckLevel,
    #[serde(default = "default_chunk_size")]
    pub chunk_size: usize,
}

fn default_chunk_size() -> usize {
    10_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnValueDiff {
    pub column: String,
    pub source_value: JsonValue,
    pub target_value: JsonValue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MismatchedRowDiff {
    pub pk: JsonValue,
    pub reason: String,
    #[serde(default)]
    pub column_diffs: Vec<ColumnValueDiff>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableRecheckResult {
    pub source_table: String,
    pub target_table: String,
    pub level: RecheckLevel,
    pub source_count: i64,
    pub target_count: i64,
    pub count_match: bool,
    pub checksum_match: Option<bool>,
    pub chunks_checked: usize,
    pub mismatched_chunks: usize,
    pub mismatched_rows_total: usize,
    pub sample_diffs: Vec<MismatchedRowDiff>,
    pub passed: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecheckReport {
    pub migration_job_id: Option<String>,
    pub level: RecheckLevel,
    pub all_passed: bool,
    pub tables_checked: usize,
    pub tables_passed: usize,
    pub tables_failed: usize,
    pub duration_ms: u128,
    pub tables: Vec<TableRecheckResult>,
}

struct RecheckTablePlan {
    source_schema: Option<String>,
    source_table: String,
    target_schema: Option<String>,
    target_table: String,
    effective_where: Option<String>,
    read_cols: Vec<String>,
    target_cols: Vec<String>,
    pk_columns: Vec<String>,
    read_pk_indices: Vec<usize>,
    target_pk_indices: Vec<usize>,
    projector: Option<RowProjector>,
}

pub struct RecheckVerifier;

impl RecheckVerifier {
    pub async fn run(
        mgr: &JobManager,
        job: &JobRecord,
        cancel: CancellationToken,
        started: Instant,
    ) -> Result<JsonValue, AppError> {
        let req: RecheckJobRequest = serde_json::from_value(job.config.clone())
            .map_err(|e| AppError::Validation(format!("invalid recheck config: {e}")))?;

        let chunk_size = req.chunk_size.clamp(100, 50_000);

        mgr.log_and_emit(
            &job.id,
            "info",
            "recheck_init",
            None,
            &format!(
                "Starting {:?} data recheck (chunk_size={chunk_size})",
                req.level
            ),
            None,
        )
        .await;

        let (plan_req, src_conn_id, dst_conn_id, src_db, dst_db) =
            if let Some(ref mig_id) = req.migration_job_id {
                let mig_job = mgr.jobs.get_job(mig_id).await?;
                if mig_job.job_type == JobType::Migration {
                    let m_req: MigrationPlanRequest =
                        serde_json::from_value(mig_job.config.clone()).map_err(|e| {
                            AppError::Internal(format!("invalid source migration config: {e}"))
                        })?;
                    (
                        Some(m_req.clone()),
                        m_req.source_connection_id,
                        m_req.target_connection_id,
                        m_req.source_database,
                        m_req.target_database,
                    )
                } else {
                    (
                        None,
                        mig_job.source_connection_id.ok_or_else(|| {
                            AppError::Validation("Referenced job has no source connection".into())
                        })?,
                        mig_job.target_connection_id.ok_or_else(|| {
                            AppError::Validation("Referenced job has no target connection".into())
                        })?,
                        req.source_database.clone(),
                        req.target_database.clone(),
                    )
                }
            } else {
                (
                    None,
                    req.source_connection_id.clone().ok_or_else(|| {
                        AppError::Validation("source_connection_id is required".into())
                    })?,
                    req.target_connection_id.clone().ok_or_else(|| {
                        AppError::Validation("target_connection_id is required".into())
                    })?,
                    req.source_database.clone(),
                    req.target_database.clone(),
                )
            };

        let mut src_conn = mgr.connections.get_resolved(&src_conn_id).await?;
        if let Some(db) = src_db.as_deref().filter(|s| !s.trim().is_empty()) {
            src_conn.database_name = Some(db.to_string());
        }
        let mut dst_conn = mgr.connections.get_resolved(&dst_conn_id).await?;
        if let Some(db) = dst_db.as_deref().filter(|s| !s.trim().is_empty()) {
            dst_conn.database_name = Some(db.to_string());
        }

        let src_connected = mgr.drivers.connect(&src_conn).await?;
        let dst_connected = mgr.drivers.connect(&dst_conn).await?;

        let src_schema = src_connected.driver.introspect_schema(&src_conn_id).await?;
        let dst_schema = dst_connected.driver.introspect_schema(&dst_conn_id).await?;

        let table_plans = build_table_plans(
            mgr,
            plan_req.as_ref(),
            &req.tables,
            &src_schema,
            &dst_schema,
            src_conn.engine,
            dst_conn.engine,
        )
        .await?;

        let mut results = Vec::with_capacity(table_plans.len());

        for tp in &table_plans {
            if cancel.is_cancelled() {
                break;
            }

            let _ = mgr
                .jobs
                .upsert_checkpoint(
                    &job.id,
                    &tp.source_table,
                    CheckpointStatus::Verifying,
                    None,
                    0,
                    None,
                )
                .await;

            let src_count = src_connected
                .driver
                .count_rows(
                    tp.source_schema.as_deref(),
                    &tp.source_table,
                    tp.effective_where.as_deref(),
                )
                .await?;
            let dst_count = dst_connected
                .driver
                .count_rows(tp.target_schema.as_deref(), &tp.target_table, None)
                .await?;
            let count_match = src_count == dst_count;

            let mut checksum_match = None;
            let mut chunks_checked = 0usize;
            let mut mismatched_chunks = 0usize;
            let mut mismatched_rows_total = 0usize;
            let mut sample_diffs = Vec::new();
            let mut note = None;

            if req.level == RecheckLevel::Checksum {
                if tp.pk_columns.is_empty() {
                    note = Some("Keyless table: Level-2 chunked bisection skipped (Level-1 COUNT(*) verified)".to_string());
                    checksum_match = Some(count_match);
                } else {
                    let mut last_pk: Option<Vec<CanonicalValue>> = None;
                    let mut rows_checked: i64 = 0;

                    loop {
                        if cancel.is_cancelled() {
                            break;
                        }

                        let raw_src_rows = src_connected
                            .driver
                            .read_table_batch(
                                tp.source_schema.as_deref(),
                                &tp.source_table,
                                &tp.read_cols,
                                &tp.pk_columns,
                                last_pk.as_deref(),
                                tp.effective_where.as_deref(),
                                chunk_size,
                            )
                            .await?;

                        let mut projected_src_rows = Vec::with_capacity(raw_src_rows.len());
                        let mut next_pk: Option<Vec<CanonicalValue>> = None;
                        for row in &raw_src_rows {
                            let pk_vals: Vec<CanonicalValue> =
                                tp.read_pk_indices.iter().map(|&i| row[i].clone()).collect();
                            next_pk = Some(pk_vals);

                            let projected = if let Some(proj) = &tp.projector {
                                proj.project_row(row)
                            } else {
                                row.clone()
                            };
                            projected_src_rows.push(projected);
                        }

                        let dst_rows = dst_connected
                            .driver
                            .read_table_batch(
                                tp.target_schema.as_deref(),
                                &tp.target_table,
                                &tp.target_cols,
                                &tp.pk_columns,
                                last_pk.as_deref(),
                                None,
                                chunk_size,
                            )
                            .await?;

                        if projected_src_rows.is_empty() && dst_rows.is_empty() {
                            break;
                        }

                        chunks_checked += 1;
                        let src_hash = hash_row_slice(&projected_src_rows);
                        let dst_hash = hash_row_slice(&dst_rows);

                        if src_hash != dst_hash || projected_src_rows.len() != dst_rows.len() {
                            mismatched_chunks += 1;
                            let diffs = bisect_and_diff_chunk(
                                &projected_src_rows,
                                &dst_rows,
                                &tp.target_cols,
                                &tp.pk_columns,
                                &tp.target_pk_indices,
                            );
                            mismatched_rows_total += diffs.len();
                            for d in diffs {
                                if sample_diffs.len() < MAX_DETAILED_DIFFS_PER_TABLE {
                                    sample_diffs.push(d);
                                }
                            }
                        }

                        rows_checked += raw_src_rows.len().max(dst_rows.len()) as i64;
                        mgr.emit(
                            &job.id,
                            JobSseEvent::Progress {
                                job_id: job.id.clone(),
                                table_name: tp.source_table.clone(),
                                status: CheckpointStatus::Verifying,
                                rows_processed: rows_checked,
                                rows_total_estimate: Some(src_count.max(dst_count)),
                                rows_per_sec: 0.0,
                                eta_seconds: None,
                            },
                        )
                        .await;

                        if raw_src_rows.len() < chunk_size && dst_rows.len() < chunk_size {
                            break;
                        }
                        if next_pk.is_none() {
                            break;
                        }
                        last_pk = next_pk;
                    }

                    checksum_match = Some(mismatched_chunks == 0 && count_match);
                }
            }

            let passed = count_match && checksum_match.unwrap_or(true);
            let table_res = TableRecheckResult {
                source_table: tp.source_table.clone(),
                target_table: tp.target_table.clone(),
                level: req.level,
                source_count: src_count,
                target_count: dst_count,
                count_match,
                checksum_match,
                chunks_checked,
                mismatched_chunks,
                mismatched_rows_total,
                sample_diffs,
                passed,
                note,
            };

            let verif_json = serde_json::to_value(&table_res).unwrap_or(JsonValue::Null);
            let _ = mgr
                .jobs
                .update_checkpoint_verification(&job.id, &tp.source_table, &verif_json)
                .await;
            if let Some(ref mig_id) = req.migration_job_id {
                let _ = mgr
                    .jobs
                    .update_checkpoint_verification(mig_id, &tp.source_table, &verif_json)
                    .await;
            }

            let _ = mgr
                .jobs
                .upsert_checkpoint(
                    &job.id,
                    &tp.source_table,
                    if passed {
                        CheckpointStatus::Completed
                    } else {
                        CheckpointStatus::Failed
                    },
                    None,
                    src_count,
                    Some(src_count),
                )
                .await;

            mgr.log_and_emit(
                &job.id,
                if passed { "info" } else { "warn" },
                "recheck_table",
                Some(&tp.source_table),
                &format!(
                    "Recheck '{}': src_count={}, dst_count={}, passed={}",
                    tp.source_table, src_count, dst_count, passed
                ),
                None,
            )
            .await;

            results.push(table_res);
        }

        let tables_passed = results.iter().filter(|r| r.passed).count();
        let tables_failed = results.len().saturating_sub(tables_passed);
        let report = RecheckReport {
            migration_job_id: req.migration_job_id.clone(),
            level: req.level,
            all_passed: tables_failed == 0,
            tables_checked: results.len(),
            tables_passed,
            tables_failed,
            duration_ms: started.elapsed().as_millis(),
            tables: results,
        };

        Ok(serde_json::to_value(&report).unwrap_or(JsonValue::Null))
    }
}

fn hash_row(row: &[CanonicalValue]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    for cell in row {
        cell.write_canonical_hash_bytes(&mut hasher);
    }
    hasher.finalize()
}

fn hash_row_slice(rows: &[Vec<CanonicalValue>]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(rows.len() as u64).to_le_bytes());
    for row in rows {
        for cell in row {
            cell.write_canonical_hash_bytes(&mut hasher);
        }
    }
    hasher.finalize()
}

fn bisect_and_diff_chunk(
    src_rows: &[Vec<CanonicalValue>],
    dst_rows: &[Vec<CanonicalValue>],
    columns: &[String],
    pk_columns: &[String],
    pk_indices: &[usize],
) -> Vec<MismatchedRowDiff> {
    let mut diffs = Vec::new();
    bisect_range(
        src_rows, dst_rows, columns, pk_columns, pk_indices, &mut diffs,
    );
    diffs
}

fn bisect_range(
    src_rows: &[Vec<CanonicalValue>],
    dst_rows: &[Vec<CanonicalValue>],
    columns: &[String],
    pk_columns: &[String],
    pk_indices: &[usize],
    out: &mut Vec<MismatchedRowDiff>,
) {
    if out.len() >= MAX_DETAILED_DIFFS_PER_TABLE {
        return;
    }
    if src_rows.is_empty() && dst_rows.is_empty() {
        return;
    }
    if src_rows.len() == dst_rows.len() && hash_row_slice(src_rows) == hash_row_slice(dst_rows) {
        return;
    }

    if src_rows.len() == dst_rows.len() && src_rows.len() > 1 {
        let mid = src_rows.len() / 2;
        bisect_range(
            &src_rows[..mid],
            &dst_rows[..mid],
            columns,
            pk_columns,
            pk_indices,
            out,
        );
        bisect_range(
            &src_rows[mid..],
            &dst_rows[mid..],
            columns,
            pk_columns,
            pk_indices,
            out,
        );
        return;
    }

    // Keyed row-by-row alignment for small ranges or mismatched lengths
    let mut dst_by_pk: HashMap<String, &Vec<CanonicalValue>> =
        HashMap::with_capacity(dst_rows.len());
    for r in dst_rows {
        let key = pk_key_string(r, pk_indices);
        dst_by_pk.insert(key, r);
    }

    let mut seen_pks = HashSet::new();
    for sr in src_rows {
        let key = pk_key_string(sr, pk_indices);
        seen_pks.insert(key.clone());
        match dst_by_pk.get(&key) {
            None => out.push(MismatchedRowDiff {
                pk: pk_json(sr, pk_columns, pk_indices),
                reason: "missing_in_target".to_string(),
                column_diffs: Vec::new(),
            }),
            Some(dr) => {
                if hash_row(sr) != hash_row(dr) {
                    let mut col_diffs = Vec::new();
                    for (idx, col) in columns.iter().enumerate() {
                        let sv = sr.get(idx).cloned().unwrap_or(CanonicalValue::Null);
                        let dv = dr.get(idx).cloned().unwrap_or(CanonicalValue::Null);
                        let mut sh = blake3::Hasher::new();
                        sv.write_canonical_hash_bytes(&mut sh);
                        let mut dh = blake3::Hasher::new();
                        dv.write_canonical_hash_bytes(&mut dh);
                        if sh.finalize() != dh.finalize() {
                            col_diffs.push(ColumnValueDiff {
                                column: col.clone(),
                                source_value: sv.to_json_value(),
                                target_value: dv.to_json_value(),
                            });
                        }
                    }
                    out.push(MismatchedRowDiff {
                        pk: pk_json(sr, pk_columns, pk_indices),
                        reason: "value_mismatch".to_string(),
                        column_diffs: col_diffs,
                    });
                }
            }
        }
        if out.len() >= MAX_DETAILED_DIFFS_PER_TABLE {
            return;
        }
    }

    for dr in dst_rows {
        let key = pk_key_string(dr, pk_indices);
        if !seen_pks.contains(&key) {
            out.push(MismatchedRowDiff {
                pk: pk_json(dr, pk_columns, pk_indices),
                reason: "extra_in_target".to_string(),
                column_diffs: Vec::new(),
            });
            if out.len() >= MAX_DETAILED_DIFFS_PER_TABLE {
                return;
            }
        }
    }
}

fn pk_key_string(row: &[CanonicalValue], pk_indices: &[usize]) -> String {
    let mut parts = Vec::with_capacity(pk_indices.len());
    for &i in pk_indices {
        parts.push(
            row.get(i)
                .map(CanonicalValue::to_display_string)
                .unwrap_or_default(),
        );
    }
    parts.join("\u{001f}")
}

fn pk_json(row: &[CanonicalValue], pk_columns: &[String], pk_indices: &[usize]) -> JsonValue {
    let mut map = serde_json::Map::new();
    for (col, &idx) in pk_columns.iter().zip(pk_indices.iter()) {
        let val = row
            .get(idx)
            .map(CanonicalValue::to_json_value)
            .unwrap_or(JsonValue::Null);
        map.insert(col.clone(), val);
    }
    JsonValue::Object(map)
}

async fn build_table_plans(
    mgr: &JobManager,
    mig_req: Option<&MigrationPlanRequest>,
    filter_tables: &[String],
    src_schema: &crate::core::schema::NormalizedSchema,
    dst_schema: &crate::core::schema::NormalizedSchema,
    src_engine: EngineKind,
    dst_engine: EngineKind,
) -> Result<Vec<RecheckTablePlan>, AppError> {
    let filter_set: HashSet<&str> = filter_tables.iter().map(String::as_str).collect();
    let mut plans = Vec::new();

    if let Some(req) = mig_req {
        let preset = match &req.preset_id {
            Some(pid) if !pid.trim().is_empty() => Some(mgr.presets.get(pid).await?),
            _ => None,
        };
        let plan = MigrationPlanner::build_plan(src_schema, dst_engine, preset.as_ref(), req)?;

        let mut src_table_map = HashMap::new();
        for ns in &src_schema.namespaces {
            for t in &ns.tables {
                src_table_map.insert(t.name.as_str(), (ns.name.as_str(), t));
            }
        }
        let mut dst_table_map = HashMap::new();
        for ns in &dst_schema.namespaces {
            for t in &ns.tables {
                dst_table_map.insert(t.name.as_str(), (ns.name.as_str(), t));
            }
        }

        for planned in &plan.tables {
            if !filter_set.is_empty() && !filter_set.contains(planned.source_table.as_str()) {
                continue;
            }
            let Some(&(src_ns, src_table)) = src_table_map.get(planned.source_table.as_str())
            else {
                continue;
            };
            let dst_ns = dst_table_map
                .get(planned.target_table.as_str())
                .map(|(ns, _)| (*ns).to_string());
            let spec = req
                .tables
                .iter()
                .find(|s| s.table_name == planned.source_table);
            let eff_where = spec.and_then(|s| effective_where_clause(src_engine, src_table, s));

            let included_set: HashSet<&str> = spec
                .map(|s| s.included_columns.iter().map(String::as_str).collect())
                .unwrap_or_default();
            let active_src_cols: Vec<String> = src_table
                .columns
                .iter()
                .filter(|c| included_set.is_empty() || included_set.contains(c.name.as_str()))
                .map(|c| c.name.clone())
                .collect();

            let mut read_cols = active_src_cols.clone();
            if let Some(s) = spec {
                for mr in &s.merge_rules {
                    for sc in &mr.source_columns {
                        if !read_cols.iter().any(|c| c == sc) {
                            read_cols.push(sc.clone());
                        }
                    }
                }
            }
            for pk_col in &planned.pk_columns {
                if !read_cols.iter().any(|c| c == pk_col) {
                    read_cols.push(pk_col.clone());
                }
            }

            let read_pk_indices: Vec<usize> = planned
                .pk_columns
                .iter()
                .filter_map(|pk| read_cols.iter().position(|c| c == pk))
                .collect();

            let mut split_map: HashMap<&str, CompiledSplitRule> = HashMap::new();
            let mut compiled_merges: Vec<CompiledMergeRule> = Vec::new();
            let mut drop_by_merge: HashSet<&str> = HashSet::new();
            if let Some(s) = spec {
                for sr in &s.split_rules {
                    split_map.insert(
                        sr.source_column.as_str(),
                        CompiledSplitRule::compile(sr.clone())?,
                    );
                }
                for mr in &s.merge_rules {
                    compiled_merges.push(CompiledMergeRule::compile(mr.clone())?);
                    if !mr.keep_source_columns {
                        for sc in &mr.source_columns {
                            drop_by_merge.insert(sc.as_str());
                        }
                    }
                }
            }

            let mut proj_specs = Vec::new();
            let mut target_cols = Vec::new();
            for col_name in &active_src_cols {
                let mut transforms = spec
                    .and_then(|s| s.column_transforms.get(col_name))
                    .cloned()
                    .unwrap_or_default();
                if dst_engine == EngineKind::Postgres
                    && !transforms.contains(&ValueTransform::StripNulBytes)
                {
                    transforms.push(ValueTransform::StripNulBytes);
                }
                if matches!(src_engine, EngineKind::Mysql | EngineKind::Mariadb)
                    && !transforms.contains(&ValueTransform::ZeroDateToNull)
                {
                    transforms.push(ValueTransform::ZeroDateToNull);
                }

                let split = split_map.get(col_name.as_str()).cloned();
                let keep_source = split
                    .as_ref()
                    .map(|s| s.rule.keep_source_column)
                    .unwrap_or(true)
                    && !drop_by_merge.contains(col_name.as_str());
                if keep_source {
                    let renamed = spec
                        .and_then(|s| s.column_renames.get(col_name))
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(col_name)
                        .to_string();
                    target_cols.push(renamed);
                }
                if let Some(sr) = &split {
                    for out_c in &sr.rule.outputs {
                        target_cols.push(out_c.name.clone());
                    }
                }
                if let Some(src_idx) = read_cols.iter().position(|c| c == col_name) {
                    proj_specs.push(ColumnProjectionSpec {
                        source_index: src_idx,
                        keep_source,
                        transforms,
                        split,
                    });
                }
            }

            let mut merge_specs = Vec::new();
            for cm in compiled_merges {
                let mut src_indices = Vec::with_capacity(cm.rule.source_columns.len());
                for sc in &cm.rule.source_columns {
                    if let Some(idx) = read_cols.iter().position(|c| c == sc) {
                        src_indices.push((idx, Vec::new()));
                    }
                }
                target_cols.push(cm.rule.target_column.clone());
                merge_specs.push(MergeProjectionSpec {
                    source_indices: src_indices,
                    merge: cm,
                });
            }

            let target_pk_indices: Vec<usize> = planned
                .pk_columns
                .iter()
                .filter_map(|pk| {
                    let renamed = spec
                        .and_then(|s| s.column_renames.get(pk))
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(pk);
                    target_cols.iter().position(|c| c == renamed)
                })
                .collect();

            plans.push(RecheckTablePlan {
                source_schema: Some(src_ns.to_string()),
                source_table: planned.source_table.clone(),
                target_schema: dst_ns,
                target_table: planned.target_table.clone(),
                effective_where: eff_where,
                read_cols,
                target_cols,
                pk_columns: planned.pk_columns.clone(),
                read_pk_indices,
                target_pk_indices,
                projector: Some(RowProjector::with_merges(proj_specs, merge_specs)),
            });
        }
    } else {
        let mut dst_table_map = HashMap::new();
        for ns in &dst_schema.namespaces {
            for t in &ns.tables {
                dst_table_map.insert(t.name.as_str(), (ns.name.as_str(), t));
            }
        }
        for ns in &src_schema.namespaces {
            for t in &ns.tables {
                if !filter_set.is_empty() && !filter_set.contains(t.name.as_str()) {
                    continue;
                }
                let Some(&(dst_ns, _)) = dst_table_map.get(t.name.as_str()) else {
                    continue;
                };
                let cols: Vec<String> = t.columns.iter().map(|c| c.name.clone()).collect();
                let pk_columns = t
                    .primary_key
                    .as_ref()
                    .map(|pk| pk.columns.clone())
                    .unwrap_or_default();
                let pk_indices: Vec<usize> = pk_columns
                    .iter()
                    .filter_map(|pk| cols.iter().position(|c| c == pk))
                    .collect();
                plans.push(RecheckTablePlan {
                    source_schema: Some(ns.name.clone()),
                    source_table: t.name.clone(),
                    target_schema: Some(dst_ns.to_string()),
                    target_table: t.name.clone(),
                    effective_where: None,
                    read_cols: cols.clone(),
                    target_cols: cols,
                    pk_columns,
                    read_pk_indices: pk_indices.clone(),
                    target_pk_indices: pk_indices,
                    projector: None,
                });
            }
        }
    }

    Ok(plans)
}
