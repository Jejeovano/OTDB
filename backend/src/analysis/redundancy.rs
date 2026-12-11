use std::collections::{HashMap, HashSet};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::{EngineKind, IndexDef, NormalizedSchema, NormalizedTable},
        value::CanonicalValue,
    },
    drivers::{AnalysisTelemetry, DatabaseDriver},
};

use super::AnalysisFinding;

#[derive(Debug, Clone)]
pub struct FkValueCandidate {
    pub child_schema: String,
    pub child_table: String,
    pub child_column: String,
    pub parent_schema: String,
    pub parent_table: String,
    pub parent_column: String,
    pub fk_columns: Vec<String>,
    pub referenced_columns: Vec<String>,
}

type IndexStatsMap = HashMap<(String, String, String), (Option<i64>, Option<i64>)>;

pub struct RedundancyAnalyzer;

impl RedundancyAnalyzer {
    pub fn analyze(
        engine: EngineKind,
        schema: &NormalizedSchema,
        telemetry: &AnalysisTelemetry,
    ) -> Vec<AnalysisFinding> {
        let mut findings = Vec::new();
        let mut seq_id = 0usize;
        let mut next_id = |prefix: &str| {
            seq_id += 1;
            format!("{prefix}-{seq_id}")
        };

        let index_stats: IndexStatsMap = telemetry
            .indexes
            .iter()
            .map(|idx| {
                (
                    (
                        idx.schema.to_ascii_lowercase(),
                        idx.table.to_ascii_lowercase(),
                        idx.index_name.to_ascii_lowercase(),
                    ),
                    (idx.scans, idx.size_bytes),
                )
            })
            .collect();

        // Track column-signature hashes to spot identical-structure tables
        let mut structure_map: HashMap<String, Vec<String>> = HashMap::new();

        for ns in &schema.namespaces {
            for table in &ns.tables {
                let qualified_table = quote_qualified(engine, Some(&ns.name), &table.name);

                // 1. Keyless tables
                if table.primary_key.is_none() {
                    findings.push(AnalysisFinding {
                        id: next_id("keyless"),
                        category: "keyless_table".into(),
                        severity: "warning".into(),
                        schema: ns.name.clone(),
                        table: table.name.clone(),
                        object_name: None,
                        title: format!("Table '{}' has no PRIMARY KEY", table.name),
                        description: "Tables without a primary key cannot use keyset pagination, cause replication/CDC issues, and risk duplicate rows.".into(),
                        recommendation: "Add a surrogate or natural PRIMARY KEY to uniquely identify rows.".into(),
                        suggested_sql: None,
                        lock_risk: "low".into(),
                        estimated_savings_bytes: None,
                    });
                }

                // 2. Wide table / identical structure check
                if table.columns.len() > 50 {
                    findings.push(AnalysisFinding {
                        id: next_id("wide"),
                        category: "schema_redundancy".into(),
                        severity: "info".into(),
                        schema: ns.name.clone(),
                        table: table.name.clone(),
                        object_name: None,
                        title: format!(
                            "Wide table '{}' ({} columns)",
                            table.name,
                            table.columns.len()
                        ),
                        description: "Tables with more than 50 columns often indicate denormalized EAV/repeating-group designs that increase row width and I/O.".into(),
                        recommendation: "Consider normalizing repeating column groups into child tables.".into(),
                        suggested_sql: None,
                        lock_risk: "none".into(),
                        estimated_savings_bytes: None,
                    });
                }

                if table.columns.len() >= 3 {
                    let sig = table
                        .columns
                        .iter()
                        .map(|c| format!("{}:{}", c.name.to_ascii_lowercase(), c.data_type_family))
                        .collect::<Vec<_>>()
                        .join("|");
                    structure_map
                        .entry(sig)
                        .or_default()
                        .push(format!("{}.{}", ns.name, table.name));
                }

                // 3. Duplicate & prefix-covered indexes
                let mut reported_duplicates: HashSet<String> = HashSet::new();
                for (i, idx_a) in table.indexes.iter().enumerate() {
                    if idx_a.is_primary {
                        continue;
                    }
                    let cols_a: Vec<String> = idx_a
                        .columns
                        .iter()
                        .map(|c| c.to_ascii_lowercase())
                        .collect();
                    if cols_a.is_empty() {
                        continue;
                    }

                    for (j, idx_b) in table.indexes.iter().enumerate() {
                        if i == j {
                            continue;
                        }
                        let cols_b: Vec<String> = idx_b
                            .columns
                            .iter()
                            .map(|c| c.to_ascii_lowercase())
                            .collect();
                        if cols_b.is_empty() {
                            continue;
                        }

                        // Exact duplicate (only report the later one if both are non-primary)
                        if cols_a == cols_b
                            && idx_a.is_unique == idx_b.is_unique
                            && idx_a.index_type == idx_b.index_type
                            && (idx_b.is_primary || i > j)
                            && reported_duplicates.insert(idx_a.name.clone())
                        {
                            let stats_key = (
                                ns.name.to_ascii_lowercase(),
                                table.name.to_ascii_lowercase(),
                                idx_a.name.to_ascii_lowercase(),
                            );
                            let size_bytes = index_stats.get(&stats_key).and_then(|s| s.1);
                            findings.push(AnalysisFinding {
                                id: next_id("dup-idx"),
                                category: "duplicate_index".into(),
                                severity: "critical".into(),
                                schema: ns.name.clone(),
                                table: table.name.clone(),
                                object_name: Some(idx_a.name.clone()),
                                title: format!(
                                    "Duplicate index '{}' on '{}'",
                                    idx_a.name, table.name
                                ),
                                description: format!(
                                    "Index '{}' ({}) duplicates '{}' ({}) and adds unnecessary write & storage overhead.",
                                    idx_a.name,
                                    idx_a.columns.join(", "),
                                    idx_b.name,
                                    idx_b.columns.join(", "),
                                ),
                                recommendation: format!("Drop redundant index '{}'.", idx_a.name),
                                suggested_sql: Some(drop_index_sql(
                                    engine,
                                    &ns.name,
                                    &table.name,
                                    &idx_a.name,
                                )),
                                lock_risk: if engine == EngineKind::Postgres {
                                    "low".into()
                                } else {
                                    "high".into()
                                },
                                estimated_savings_bytes: size_bytes,
                            });
                            break;
                        }

                        // Redundant prefix index: non-unique idx_a is a strict prefix of idx_b
                        if !idx_a.is_unique
                            && idx_a.index_type == idx_b.index_type
                            && cols_a.len() < cols_b.len()
                            && cols_b.starts_with(&cols_a)
                            && reported_duplicates.insert(idx_a.name.clone())
                        {
                            let stats_key = (
                                ns.name.to_ascii_lowercase(),
                                table.name.to_ascii_lowercase(),
                                idx_a.name.to_ascii_lowercase(),
                            );
                            let size_bytes = index_stats.get(&stats_key).and_then(|s| s.1);
                            findings.push(AnalysisFinding {
                                id: next_id("prefix-idx"),
                                category: "prefix_index".into(),
                                severity: "warning".into(),
                                schema: ns.name.clone(),
                                table: table.name.clone(),
                                object_name: Some(idx_a.name.clone()),
                                title: format!(
                                    "Prefix-covered index '{}' on '{}'",
                                    idx_a.name, table.name
                                ),
                                description: format!(
                                    "Non-unique index '{}' ({}) is a left-prefix of '{}' ({}).",
                                    idx_a.name,
                                    idx_a.columns.join(", "),
                                    idx_b.name,
                                    idx_b.columns.join(", "),
                                ),
                                recommendation: format!(
                                    "Consider dropping '{}' unless specifically needed for narrow index-only scans.",
                                    idx_a.name
                                ),
                                suggested_sql: Some(drop_index_sql(
                                    engine,
                                    &ns.name,
                                    &table.name,
                                    &idx_a.name,
                                )),
                                lock_risk: if engine == EngineKind::Postgres {
                                    "low".into()
                                } else {
                                    "high".into()
                                },
                                estimated_savings_bytes: size_bytes,
                            });
                            break;
                        }
                    }

                    // 4. Unused index check (only when telemetry provides scan count)
                    if !idx_a.is_unique && !reported_duplicates.contains(&idx_a.name) {
                        let stats_key = (
                            ns.name.to_ascii_lowercase(),
                            table.name.to_ascii_lowercase(),
                            idx_a.name.to_ascii_lowercase(),
                        );
                        if let Some((Some(0), size_bytes)) = index_stats.get(&stats_key) {
                            findings.push(AnalysisFinding {
                                id: next_id("unused-idx"),
                                category: "unused_index".into(),
                                severity: "warning".into(),
                                schema: ns.name.clone(),
                                table: table.name.clone(),
                                object_name: Some(idx_a.name.clone()),
                                title: format!(
                                    "Unused index '{}' (0 scans) on '{}'",
                                    idx_a.name, table.name
                                ),
                                description: format!(
                                    "Index '{}' ({}) has 0 recorded scans since stats reset.",
                                    idx_a.name,
                                    idx_a.columns.join(", "),
                                ),
                                recommendation:
                                    "Verify workload coverage before dropping unused index.".into(),
                                suggested_sql: Some(drop_index_sql(
                                    engine,
                                    &ns.name,
                                    &table.name,
                                    &idx_a.name,
                                )),
                                lock_risk: if engine == EngineKind::Postgres {
                                    "low".into()
                                } else {
                                    "high".into()
                                },
                                estimated_savings_bytes: *size_bytes,
                            });
                        }
                    }
                }

                // 5. Unindexed foreign keys
                for fk in &table.foreign_keys {
                    let fk_cols: Vec<String> =
                        fk.columns.iter().map(|c| c.to_ascii_lowercase()).collect();
                    if fk_cols.is_empty() {
                        continue;
                    }
                    if !is_covered_by_any_index(table, &fk_cols) {
                        let idx_name = format!("idx_{}_{}", table.name, fk.columns.join("_"));
                        let create_sql =
                            create_index_sql(engine, &qualified_table, &idx_name, &fk.columns);
                        findings.push(AnalysisFinding {
                            id: next_id("fk-idx"),
                            category: "missing_fk_index".into(),
                            severity: "warning".into(),
                            schema: ns.name.clone(),
                            table: table.name.clone(),
                            object_name: Some(fk.name.clone()),
                            title: format!(
                                "Unindexed foreign key '{}' on '{}'",
                                fk.name, table.name
                            ),
                            description: format!(
                                "Foreign key column(s) ({}) lack a supporting leading index, which slows parent DELETE/UPDATE cascades and joins.",
                                fk.columns.join(", "),
                            ),
                            recommendation: format!("Create an index on ({}).", fk.columns.join(", ")),
                            suggested_sql: Some(create_sql),
                            lock_risk: if engine == EngineKind::Postgres {
                                "none".into()
                            } else {
                                "low".into()
                            },
                            estimated_savings_bytes: None,
                        });
                    }
                }
            }
        }

        // 6. Identical-structure tables
        for (_sig, tables) in structure_map {
            if tables.len() > 1 {
                findings.push(AnalysisFinding {
                    id: next_id("dup-struct"),
                    category: "schema_redundancy".into(),
                    severity: "info".into(),
                    schema: String::new(),
                    table: tables.join(", "),
                    object_name: None,
                    title: format!("{} tables share identical column structures", tables.len()),
                    description: format!(
                        "Tables [{}] have identical column names and data type families.",
                        tables.join(", ")
                    ),
                    recommendation:
                        "Review whether these tables can be consolidated or partitioned.".into(),
                    suggested_sql: None,
                    lock_risk: "none".into(),
                    estimated_savings_bytes: None,
                });
            }
        }

        findings
    }

    /// Finds child columns that appear to duplicate a non-PK attribute from a referenced parent table.
    pub fn find_fk_denormalized_candidates(schema: &NormalizedSchema) -> Vec<FkValueCandidate> {
        let mut table_map: HashMap<(String, String), &NormalizedTable> = HashMap::new();
        for ns in &schema.namespaces {
            for t in &ns.tables {
                table_map.insert(
                    (ns.name.to_ascii_lowercase(), t.name.to_ascii_lowercase()),
                    t,
                );
            }
        }

        let ignored_audit_cols: HashSet<&'static str> = [
            "created_at",
            "updated_at",
            "deleted_at",
            "created_by",
            "updated_by",
        ]
        .into_iter()
        .collect();

        let mut candidates = Vec::new();
        let mut seen: HashSet<(String, String, String)> = HashSet::new();

        for ns in &schema.namespaces {
            for child in &ns.tables {
                let child_pk_cols: HashSet<String> = child
                    .primary_key
                    .as_ref()
                    .map(|pk| pk.columns.iter().map(|c| c.to_ascii_lowercase()).collect())
                    .unwrap_or_default();

                for fk in &child.foreign_keys {
                    if fk.columns.is_empty() || fk.columns.len() != fk.referenced_columns.len() {
                        continue;
                    }
                    let parent_schema_key = if fk.referenced_schema.is_empty() {
                        ns.name.to_ascii_lowercase()
                    } else {
                        fk.referenced_schema.to_ascii_lowercase()
                    };
                    let Some(parent) = table_map
                        .get(&(parent_schema_key, fk.referenced_table.to_ascii_lowercase()))
                        .copied()
                    else {
                        continue;
                    };
                    if parent.name.eq_ignore_ascii_case(&child.name)
                        && parent.schema.eq_ignore_ascii_case(&child.schema)
                    {
                        continue;
                    }

                    let fk_col_set: HashSet<String> =
                        fk.columns.iter().map(|c| c.to_ascii_lowercase()).collect();
                    let parent_pk_cols: HashSet<String> = parent
                        .primary_key
                        .as_ref()
                        .map(|pk| pk.columns.iter().map(|c| c.to_ascii_lowercase()).collect())
                        .unwrap_or_default();

                    let fk_prefix = fk
                        .columns
                        .first()
                        .map(|c| c.to_ascii_lowercase())
                        .map(|c| c.strip_suffix("_id").unwrap_or(&c).to_string())
                        .unwrap_or_default();
                    let parent_name_lower = parent.name.to_ascii_lowercase();

                    for c_col in &child.columns {
                        let c_lower = c_col.name.to_ascii_lowercase();
                        if child_pk_cols.contains(&c_lower)
                            || fk_col_set.contains(&c_lower)
                            || ignored_audit_cols.contains(c_lower.as_str())
                        {
                            continue;
                        }

                        for p_col in &parent.columns {
                            let p_lower = p_col.name.to_ascii_lowercase();
                            if parent_pk_cols.contains(&p_lower)
                                || ignored_audit_cols.contains(p_lower.as_str())
                                || c_col.data_type_family != p_col.data_type_family
                            {
                                continue;
                            }

                            let matches_name = c_lower == p_lower
                                || (!fk_prefix.is_empty()
                                    && c_lower == format!("{fk_prefix}_{p_lower}"))
                                || c_lower == format!("{parent_name_lower}_{p_lower}");

                            if matches_name
                                && seen.insert((
                                    ns.name.to_ascii_lowercase(),
                                    child.name.to_ascii_lowercase(),
                                    c_lower.clone(),
                                ))
                            {
                                candidates.push(FkValueCandidate {
                                    child_schema: ns.name.clone(),
                                    child_table: child.name.clone(),
                                    child_column: c_col.name.clone(),
                                    parent_schema: parent.schema.clone(),
                                    parent_table: parent.name.clone(),
                                    parent_column: p_col.name.clone(),
                                    fk_columns: fk.columns.clone(),
                                    referenced_columns: fk.referenced_columns.clone(),
                                });
                                break;
                            }
                        }
                    }
                }
            }
        }

        candidates
    }

    /// Structural-only findings when value sampling is disabled.
    pub fn fk_candidate_findings(
        _engine: EngineKind,
        schema: &NormalizedSchema,
    ) -> Vec<AnalysisFinding> {
        Self::find_fk_denormalized_candidates(schema)
            .into_iter()
            .enumerate()
            .map(|(i, c)| AnalysisFinding {
                id: format!("fk-val-cand-{}", i + 1),
                category: "denormalized_fk_value".into(),
                severity: "info".into(),
                schema: c.child_schema.clone(),
                table: c.child_table.clone(),
                object_name: Some(c.child_column.clone()),
                title: format!(
                    "Potential denormalized column '{}.{}' (mirrors '{}.{}')",
                    c.child_table, c.child_column, c.parent_table, c.parent_column
                ),
                description: format!(
                    "Table '{}' references '{}' via ({}) and also stores '{}', matching '{}.{}'.",
                    c.child_table,
                    c.parent_table,
                    c.fk_columns.join(", "),
                    c.child_column,
                    c.parent_table,
                    c.parent_column
                ),
                recommendation: "Run Redundancy Scan (with value sampling) to verify whether stored values match the parent table.".into(),
                suggested_sql: None,
                lock_risk: "none".into(),
                estimated_savings_bytes: None,
            })
            .collect()
    }

    /// Samples up to 1,000 non-null rows per FK candidate to verify if child values match parent values.
    pub async fn sample_fk_denormalized_values(
        driver: &dyn DatabaseDriver,
        engine: EngineKind,
        schema: &NormalizedSchema,
    ) -> Vec<AnalysisFinding> {
        let candidates = Self::find_fk_denormalized_candidates(schema);
        let mut findings = Vec::new();

        for (idx, cand) in candidates.into_iter().take(20).enumerate() {
            let child_q = quote_qualified(engine, Some(&cand.child_schema), &cand.child_table);
            let parent_q = quote_qualified(engine, Some(&cand.parent_schema), &cand.parent_table);
            let child_col_q = quote_ident(engine, &cand.child_column);
            let parent_col_q = quote_ident(engine, &cand.parent_column);

            let not_null_fk = cand
                .fk_columns
                .iter()
                .map(|c| format!("{} IS NOT NULL", quote_ident(engine, c)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let join_cond = cand
                .fk_columns
                .iter()
                .zip(cand.referenced_columns.iter())
                .map(|(fc, rc)| {
                    format!(
                        "c.{} = p.{}",
                        quote_ident(engine, fc),
                        quote_ident(engine, rc)
                    )
                })
                .collect::<Vec<_>>()
                .join(" AND ");

            let sql = format!(
                "SELECT COUNT(*) AS sampled_rows, SUM(CASE WHEN c.{child_col_q} = p.{parent_col_q} THEN 1 ELSE 0 END) AS matched_rows \
                 FROM (SELECT * FROM {child_q} WHERE {not_null_fk} AND {child_col_q} IS NOT NULL LIMIT 1000) AS c \
                 INNER JOIN {parent_q} AS p ON {join_cond} \
                 WHERE p.{parent_col_q} IS NOT NULL"
            );

            if let Ok(out) = driver.execute_query(&sql, 1).await {
                if let Some(row) = out.rows.first() {
                    let sampled = as_i64(row.values.first()).unwrap_or(0);
                    let matched = as_i64(row.values.get(1)).unwrap_or(0);
                    if sampled > 0 {
                        let match_pct = (matched as f64 / sampled as f64) * 100.0;
                        if match_pct >= 95.0 {
                            findings.push(AnalysisFinding {
                                id: format!("fk-val-dup-{}", idx + 1),
                                category: "denormalized_fk_value".into(),
                                severity: "warning".into(),
                                schema: cand.child_schema.clone(),
                                table: cand.child_table.clone(),
                                object_name: Some(cand.child_column.clone()),
                                title: format!(
                                    "Redundant FK value '{}.{}' matches '{}.{}' ({match_pct:.1}%)",
                                    cand.child_table,
                                    cand.child_column,
                                    cand.parent_table,
                                    cand.parent_column
                                ),
                                description: format!(
                                    "In {sampled} sampled joined rows, {matched} ({match_pct:.1}%) have identical values in '{}.{}' and parent '{}.{}'.",
                                    cand.child_table,
                                    cand.child_column,
                                    cand.parent_table,
                                    cand.parent_column
                                ),
                                recommendation: format!(
                                    "Consider reading '{}' via JOIN on '{}' and dropping the redundant column.",
                                    cand.parent_column,
                                    cand.fk_columns.join(", ")
                                ),
                                suggested_sql: Some(format!(
                                    "ALTER TABLE {child_q} DROP COLUMN {child_col_q};"
                                )),
                                lock_risk: "high".into(),
                                estimated_savings_bytes: None,
                            });
                        } else if match_pct >= 50.0 {
                            findings.push(AnalysisFinding {
                                id: format!("fk-val-snap-{}", idx + 1),
                                category: "denormalized_fk_value".into(),
                                severity: "info".into(),
                                schema: cand.child_schema.clone(),
                                table: cand.child_table.clone(),
                                object_name: Some(cand.child_column.clone()),
                                title: format!(
                                    "Partial FK value overlap '{}.{}' vs '{}.{}' ({match_pct:.1}%)",
                                    cand.child_table,
                                    cand.child_column,
                                    cand.parent_table,
                                    cand.parent_column
                                ),
                                description: format!(
                                    "{matched} of {sampled} sampled rows ({match_pct:.1}%) match parent '{}.{}' — may be an intentional historical snapshot.",
                                    cand.parent_table,
                                    cand.parent_column
                                ),
                                recommendation: "Keep if intentional snapshot (e.g., price at order time); otherwise normalize via FK join.".into(),
                                suggested_sql: None,
                                lock_risk: "none".into(),
                                estimated_savings_bytes: None,
                            });
                        }
                    }
                }
            }
        }

        findings
    }

    /// Optional bounded sample check (up to 1,000 rows per keyless table) for exact duplicate rows.
    pub async fn sample_duplicate_rows(
        driver: &dyn DatabaseDriver,
        engine: EngineKind,
        schema: &NormalizedSchema,
    ) -> Vec<AnalysisFinding> {
        let mut findings = Vec::new();
        let mut checked = 0usize;

        for ns in &schema.namespaces {
            for table in &ns.tables {
                if table.primary_key.is_some() || table.columns.is_empty() || checked >= 10 {
                    continue;
                }
                checked += 1;
                let qualified = quote_qualified(engine, Some(&ns.name), &table.name);
                let sql = format!(
                    "SELECT COUNT(*) AS total_sampled, COUNT(*) - COUNT(DISTINCT *) AS dup_est FROM (SELECT * FROM {qualified} LIMIT 1000) AS otdb_sample"
                );
                // Fallback for engines where COUNT(DISTINCT *) is unsupported (Postgres/SQLite):
                // Compare total_sampled vs COUNT(*) of SELECT DISTINCT *
                let distinct_sql = format!(
                    "SELECT (SELECT COUNT(*) FROM (SELECT * FROM {qualified} LIMIT 1000) AS s1) AS total_sampled, (SELECT COUNT(*) FROM (SELECT DISTINCT * FROM (SELECT * FROM {qualified} LIMIT 1000) AS s2) AS s3) AS distinct_sampled"
                );
                let _ = sql;
                if let Ok(out) = driver.execute_query(&distinct_sql, 1).await {
                    if let Some(row) = out.rows.first() {
                        let total = as_i64(row.values.first());
                        let distinct = as_i64(row.values.get(1));
                        if let (Some(t), Some(d)) = (total, distinct) {
                            if t > d && d > 0 {
                                findings.push(AnalysisFinding {
                                    id: format!("data-dup-{checked}"),
                                    category: "data_redundancy".into(),
                                    severity: "warning".into(),
                                    schema: ns.name.clone(),
                                    table: table.name.clone(),
                                    object_name: None,
                                    title: format!(
                                        "Sampled duplicate rows detected in '{}'",
                                        table.name
                                    ),
                                    description: format!(
                                        "In a 1,000-row sample ({t} rows), only {d} distinct rows were found ({} duplicates).",
                                        t - d
                                    ),
                                    recommendation: "Deduplicate rows and add a UNIQUE constraint or PRIMARY KEY.".into(),
                                    suggested_sql: None,
                                    lock_risk: "none".into(),
                                    estimated_savings_bytes: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        findings
    }
}

fn as_i64(val: Option<&CanonicalValue>) -> Option<i64> {
    match val {
        Some(CanonicalValue::I64(v)) => Some(*v),
        Some(CanonicalValue::U64(v)) => i64::try_from(*v).ok(),
        _ => None,
    }
}

fn is_covered_by_any_index(table: &NormalizedTable, fk_cols: &[String]) -> bool {
    if let Some(pk) = &table.primary_key {
        let pk_cols: Vec<String> = pk.columns.iter().map(|c| c.to_ascii_lowercase()).collect();
        if pk_cols.starts_with(fk_cols) {
            return true;
        }
    }
    table.indexes.iter().any(|idx: &IndexDef| {
        let idx_cols: Vec<String> = idx.columns.iter().map(|c| c.to_ascii_lowercase()).collect();
        idx_cols.starts_with(fk_cols)
    })
}

fn drop_index_sql(engine: EngineKind, schema: &str, table: &str, index_name: &str) -> String {
    match engine {
        EngineKind::Postgres => {
            let idx_q = quote_qualified(engine, Some(schema), index_name);
            format!("DROP INDEX CONCURRENTLY IF EXISTS {idx_q};")
        }
        EngineKind::Mysql | EngineKind::Mariadb => {
            let tbl_q = quote_qualified(engine, Some(schema), table);
            let idx_q = quote_ident(engine, index_name);
            format!("ALTER TABLE {tbl_q} DROP INDEX {idx_q};")
        }
        EngineKind::Sqlite => {
            let idx_q = quote_ident(engine, index_name);
            format!("DROP INDEX IF EXISTS {idx_q};")
        }
    }
}

fn create_index_sql(
    engine: EngineKind,
    qualified_table: &str,
    index_name: &str,
    columns: &[String],
) -> String {
    let idx_q = quote_ident(engine, index_name);
    let cols_q = columns
        .iter()
        .map(|c| quote_ident(engine, c))
        .collect::<Vec<_>>()
        .join(", ");
    match engine {
        EngineKind::Postgres => {
            format!(
                "CREATE INDEX CONCURRENTLY IF NOT EXISTS {idx_q} ON {qualified_table} ({cols_q});"
            )
        }
        EngineKind::Mysql | EngineKind::Mariadb | EngineKind::Sqlite => {
            format!("CREATE INDEX {idx_q} ON {qualified_table} ({cols_q});")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::schema::{ForeignKeyDef, NormalizedColumn, PrimaryKeyDef, SchemaNamespace};

    fn dummy_col(name: &str) -> NormalizedColumn {
        NormalizedColumn {
            name: name.into(),
            ordinal_position: 1,
            native_type: "INTEGER".into(),
            data_type_family: "integer".into(),
            is_nullable: false,
            is_unsigned: false,
            is_auto_increment: false,
            max_length: None,
            numeric_precision: None,
            numeric_scale: None,
            charset: None,
            collation: None,
            default_expr: None,
        }
    }

    #[test]
    fn detects_duplicate_prefix_and_missing_fk_indexes() {
        let schema = NormalizedSchema {
            connection_id: "c1".into(),
            engine: EngineKind::Postgres,
            server_version: "16.0".into(),
            database_name: "app".into(),
            available_databases: vec![],
            default_charset: None,
            default_collation: None,
            namespaces: vec![SchemaNamespace {
                name: "public".into(),
                tables: vec![NormalizedTable {
                    schema: "public".into(),
                    name: "orders".into(),
                    columns: vec![dummy_col("id"), dummy_col("user_id"), dummy_col("org_id")],
                    primary_key: Some(PrimaryKeyDef {
                        name: Some("orders_pkey".into()),
                        columns: vec!["id".into()],
                    }),
                    foreign_keys: vec![ForeignKeyDef {
                        name: "fk_orders_org".into(),
                        columns: vec!["org_id".into()],
                        referenced_schema: "public".into(),
                        referenced_table: "orgs".into(),
                        referenced_columns: vec!["id".into()],
                        on_delete: None,
                        on_update: None,
                    }],
                    indexes: vec![
                        IndexDef {
                            name: "idx_user_1".into(),
                            columns: vec!["user_id".into()],
                            is_unique: false,
                            is_primary: false,
                            index_type: Some("btree".into()),
                        },
                        IndexDef {
                            name: "idx_user_2".into(),
                            columns: vec!["user_id".into()],
                            is_unique: false,
                            is_primary: false,
                            index_type: Some("btree".into()),
                        },
                        IndexDef {
                            name: "idx_user_org".into(),
                            columns: vec!["user_id".into(), "org_id".into()],
                            is_unique: false,
                            is_primary: false,
                            index_type: Some("btree".into()),
                        },
                    ],
                    row_count_estimate: Some(100),
                    size_bytes: Some(8192),
                    auto_increment_value: None,
                    charset: None,
                    collation: None,
                }],
                sequences: vec![],
                views: vec![],
                routines: vec![],
                triggers: vec![],
                events: vec![],
            }],
        };

        let findings = RedundancyAnalyzer::analyze(
            EngineKind::Postgres,
            &schema,
            &AnalysisTelemetry::default(),
        );
        let categories: Vec<&str> = findings.iter().map(|f| f.category.as_str()).collect();
        assert!(categories.contains(&"duplicate_index"));
        assert!(categories.contains(&"prefix_index"));
        assert!(categories.contains(&"missing_fk_index"));
    }

    #[test]
    fn detects_fk_denormalized_value_candidates() {
        let schema = NormalizedSchema {
            connection_id: "c1".into(),
            engine: EngineKind::Postgres,
            server_version: "16.0".into(),
            database_name: "app".into(),
            available_databases: vec![],
            default_charset: None,
            default_collation: None,
            namespaces: vec![SchemaNamespace {
                name: "public".into(),
                tables: vec![
                    NormalizedTable {
                        schema: "public".into(),
                        name: "customers".into(),
                        columns: vec![dummy_col("id"), dummy_col("name")],
                        primary_key: Some(PrimaryKeyDef {
                            name: Some("customers_pkey".into()),
                            columns: vec!["id".into()],
                        }),
                        foreign_keys: vec![],
                        indexes: vec![],
                        row_count_estimate: Some(10),
                        size_bytes: None,
                        auto_increment_value: None,
                        charset: None,
                        collation: None,
                    },
                    NormalizedTable {
                        schema: "public".into(),
                        name: "orders".into(),
                        columns: vec![
                            dummy_col("id"),
                            dummy_col("customer_id"),
                            dummy_col("customer_name"),
                        ],
                        primary_key: Some(PrimaryKeyDef {
                            name: Some("orders_pkey".into()),
                            columns: vec!["id".into()],
                        }),
                        foreign_keys: vec![ForeignKeyDef {
                            name: "fk_orders_customer".into(),
                            columns: vec!["customer_id".into()],
                            referenced_schema: "public".into(),
                            referenced_table: "customers".into(),
                            referenced_columns: vec!["id".into()],
                            on_delete: None,
                            on_update: None,
                        }],
                        indexes: vec![],
                        row_count_estimate: Some(10),
                        size_bytes: None,
                        auto_increment_value: None,
                        charset: None,
                        collation: None,
                    },
                ],
                sequences: vec![],
                views: vec![],
                routines: vec![],
                triggers: vec![],
                events: vec![],
            }],
        };

        let candidates = RedundancyAnalyzer::find_fk_denormalized_candidates(&schema);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].child_table, "orders");
        assert_eq!(candidates[0].child_column, "customer_name");
        assert_eq!(candidates[0].parent_table, "customers");
        assert_eq!(candidates[0].parent_column, "name");
    }
}
