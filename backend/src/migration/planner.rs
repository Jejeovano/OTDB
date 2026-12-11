use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sqlparser::{
    dialect::{MySqlDialect, PostgreSqlDialect, SQLiteDialect},
    parser::Parser,
};

use crate::{
    core::{
        identifiers::quote_ident,
        schema::{
            EngineKind, ForeignKeyDef, IndexDef, NormalizedColumn, NormalizedSchema,
            NormalizedTable, PrimaryKeyDef,
        },
    },
    db::repo_presets::MappingPreset,
    drivers::TransferOptions,
    error::AppError,
    migration::{
        charset::CharsetAnalyzer,
        ddl_gen::{DdlGenerator, TargetColumnDdl, TargetTableDdlSpec},
        topo::DependencyGraph,
        transforms::{
            ColumnMergeRule, ColumnSplitRule, CompiledMergeRule, CompiledSplitRule, ValueTransform,
        },
        type_mapper::{MappingTier, TypeMappingEngine},
    },
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableMigrationSpec {
    pub table_name: String,
    #[serde(default)]
    pub target_table_name: Option<String>,
    #[serde(default)]
    pub included_columns: Vec<String>,
    #[serde(default)]
    pub where_clause: Option<String>,
    #[serde(default)]
    pub id_min: Option<i64>,
    #[serde(default)]
    pub id_max: Option<i64>,
    #[serde(default)]
    pub updated_at_column: Option<String>,
    #[serde(default)]
    pub transaction_check: Option<bool>,
    #[serde(default)]
    pub column_renames: HashMap<String, String>,
    #[serde(default)]
    pub column_type_overrides: HashMap<String, String>,
    #[serde(default)]
    pub column_transforms: HashMap<String, Vec<ValueTransform>>,
    #[serde(default)]
    pub split_rules: Vec<ColumnSplitRule>,
    #[serde(default)]
    pub merge_rules: Vec<ColumnMergeRule>,
    #[serde(default)]
    pub target_charset: Option<String>,
    #[serde(default)]
    pub target_collation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationPlanRequest {
    pub source_connection_id: String,
    pub target_connection_id: String,
    #[serde(default)]
    pub source_database: Option<String>,
    #[serde(default)]
    pub target_database: Option<String>,
    #[serde(default)]
    pub preset_id: Option<String>,
    #[serde(default)]
    pub target_schema: Option<String>,
    #[serde(default)]
    pub target_charset: Option<String>,
    #[serde(default)]
    pub target_collation: Option<String>,
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    #[serde(default)]
    pub drop_existing: bool,
    #[serde(default)]
    pub transfer_options: TransferOptions,
    pub tables: Vec<TableMigrationSpec>,
}

fn default_batch_size() -> usize {
    10_000
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedColumnInfo {
    pub source_column: String,
    pub target_column: String,
    pub source_type: String,
    pub target_type: String,
    pub tier: MappingTier,
    pub is_split_output: bool,
    pub is_merge_output: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedTableInfo {
    pub source_table: String,
    pub target_table: String,
    pub has_primary_key: bool,
    pub pk_columns: Vec<String>,
    pub row_count_estimate: Option<i64>,
    pub pre_data_ddl: String,
    pub post_data_ddl: Vec<String>,
    pub columns: Vec<PlannedColumnInfo>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationPlanResponse {
    pub source_engine: EngineKind,
    pub target_engine: EngineKind,
    pub ordered_tables: Vec<String>,
    pub cyclic_groups: Vec<Vec<String>>,
    pub pre_data_script: String,
    pub post_data_script: String,
    pub warnings: Vec<String>,
    pub tables: Vec<PlannedTableInfo>,
}

pub struct MigrationPlanner;

impl MigrationPlanner {
    pub fn build_plan(
        source_schema: &NormalizedSchema,
        target_engine: EngineKind,
        preset: Option<&MappingPreset>,
        req: &MigrationPlanRequest,
    ) -> Result<MigrationPlanResponse, AppError> {
        if req.tables.is_empty() {
            return Err(AppError::Validation(
                "at least one table must be selected for migration".into(),
            ));
        }

        let mut table_lookup: HashMap<&str, &NormalizedTable> = HashMap::new();
        for ns in &source_schema.namespaces {
            for t in &ns.tables {
                table_lookup.insert(t.name.as_str(), t);
            }
        }

        let mut selected_tables: Vec<&NormalizedTable> = Vec::with_capacity(req.tables.len());
        let mut spec_by_table: HashMap<&str, &TableMigrationSpec> = HashMap::new();
        for spec in &req.tables {
            let t = table_lookup
                .get(spec.table_name.as_str())
                .copied()
                .ok_or_else(|| {
                    AppError::NotFound(format!(
                        "table '{}' not found in source schema",
                        spec.table_name
                    ))
                })?;
            if let Some(where_sql) = spec
                .where_clause
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                validate_where_clause(source_schema.engine, where_sql)?;
            }
            selected_tables.push(t);
            spec_by_table.insert(t.name.as_str(), spec);
        }

        let topo = DependencyGraph::sort_tables(&selected_tables);
        let mut target_table_map: HashMap<&str, String> = HashMap::new();
        for s in &req.tables {
            let tgt = s
                .target_table_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(&s.table_name)
                .to_string();
            target_table_map.insert(s.table_name.as_str(), tgt);
        }
        let included_target_tables: HashSet<String> = target_table_map.values().cloned().collect();

        let mut global_warnings = Vec::new();
        if !topo.cyclic_groups.is_empty() {
            global_warnings.push(format!(
                "Detected cyclic foreign-key dependencies ({:?}); Pre-Data DDL creates tables without FKs and Post-Data DDL applies FKs after data load.",
                topo.cyclic_groups
            ));
        }

        if let Some(w) = CharsetAnalyzer::check_narrowing(
            "Database",
            source_schema.default_charset.as_deref(),
            target_engine,
            req.target_charset.as_deref(),
        ) {
            global_warnings.push(w.message);
        }

        let mut planned_tables = Vec::new();
        let mut pre_data_stmts = Vec::new();
        let mut post_data_stmts = Vec::new();

        for table_name in &topo.ordered_tables {
            let src_table = table_lookup[table_name.as_str()];
            let spec = spec_by_table[table_name.as_str()];
            let target_table_name = spec
                .target_table_name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(&src_table.name)
                .to_string();

            let mut table_warnings = Vec::new();
            let pk_columns = src_table
                .primary_key
                .as_ref()
                .map(|pk| pk.columns.clone())
                .unwrap_or_default();
            let has_primary_key = !pk_columns.is_empty();
            if !has_primary_key {
                let msg = format!(
                    "Table '{}' has no primary key; worker will stream in an atomic single-table transaction and truncate+reload if interrupted.",
                    src_table.name
                );
                table_warnings.push(msg.clone());
                global_warnings.push(msg);
            }

            let effective_table_cs = spec
                .target_charset
                .as_deref()
                .or(req.target_charset.as_deref());
            let effective_table_coll = spec
                .target_collation
                .as_deref()
                .or(req.target_collation.as_deref());

            if let Some(w) = CharsetAnalyzer::check_narrowing(
                &format!("Table '{}'", src_table.name),
                src_table.charset.as_deref(),
                target_engine,
                effective_table_cs,
            ) {
                table_warnings.push(w.message.clone());
                global_warnings.push(w.message);
            }

            // Validate & index split rules
            let mut split_map: HashMap<&str, CompiledSplitRule> = HashMap::new();
            for sr in &spec.split_rules {
                let compiled = CompiledSplitRule::compile(sr.clone())?;
                split_map.insert(sr.source_column.as_str(), compiled);
            }

            // Validate & index merge rules
            let mut compiled_merges: Vec<CompiledMergeRule> =
                Vec::with_capacity(spec.merge_rules.len());
            let mut drop_by_merge: HashSet<&str> = HashSet::new();
            for mr in &spec.merge_rules {
                let compiled = CompiledMergeRule::compile(mr.clone())?;
                if !mr.keep_source_columns {
                    for sc in &mr.source_columns {
                        drop_by_merge.insert(sc.as_str());
                    }
                }
                compiled_merges.push(compiled);
            }

            if (spec.id_min.is_some() || spec.id_max.is_some())
                && !src_table.columns.iter().any(|c| c.is_auto_increment)
            {
                table_warnings.push(format!(
                    "Table '{}' has an ID range filter configured, but no auto-increment column was detected; ID filter will be ignored.",
                    src_table.name
                ));
            }

            let included_set: HashSet<&str> =
                spec.included_columns.iter().map(String::as_str).collect();

            let active_cols: Vec<&NormalizedColumn> = if included_set.is_empty() {
                src_table.columns.iter().collect()
            } else {
                src_table
                    .columns
                    .iter()
                    .filter(|c| included_set.contains(c.name.as_str()))
                    .collect()
            };

            let mut ddl_cols = Vec::new();
            let mut planned_cols = Vec::new();
            let mut col_rename_map: HashMap<String, String> = HashMap::new();

            for col in &active_cols {
                let ov = spec
                    .column_type_overrides
                    .get(&col.name)
                    .map(String::as_str);
                let resolved = TypeMappingEngine::resolve(
                    source_schema.engine,
                    target_engine,
                    col,
                    preset,
                    ov,
                );
                if let Some(w) = &resolved.warning {
                    table_warnings.push(w.clone());
                }

                if let Some(w) = CharsetAnalyzer::check_narrowing(
                    &format!("Column '{}.{}'", src_table.name, col.name),
                    col.charset.as_deref(),
                    target_engine,
                    effective_table_cs,
                ) {
                    table_warnings.push(w.message);
                }

                let split = split_map.get(col.name.as_str());
                let keep_source = split.map(|s| s.rule.keep_source_column).unwrap_or(true)
                    && !drop_by_merge.contains(col.name.as_str());

                if keep_source {
                    let target_col_name = spec
                        .column_renames
                        .get(&col.name)
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&col.name)
                        .to_string();
                    col_rename_map.insert(col.name.clone(), target_col_name.clone());

                    ddl_cols.push(TargetColumnDdl {
                        name: target_col_name.clone(),
                        target_type: resolved.target_type.clone(),
                        is_nullable: col.is_nullable,
                        is_auto_increment: col.is_auto_increment,
                        charset: effective_table_cs.map(ToString::to_string),
                        collation: effective_table_coll.map(ToString::to_string),
                    });
                    planned_cols.push(PlannedColumnInfo {
                        source_column: col.name.clone(),
                        target_column: target_col_name,
                        source_type: col.native_type.clone(),
                        target_type: resolved.target_type.clone(),
                        tier: resolved.tier,
                        is_split_output: false,
                        is_merge_output: false,
                        warning: resolved.warning.clone(),
                    });
                }

                if let Some(sr) = split {
                    for out_col in &sr.rule.outputs {
                        ddl_cols.push(TargetColumnDdl {
                            name: out_col.name.clone(),
                            target_type: out_col.target_type.clone(),
                            is_nullable: out_col.is_nullable,
                            is_auto_increment: false,
                            charset: effective_table_cs.map(ToString::to_string),
                            collation: effective_table_coll.map(ToString::to_string),
                        });
                        planned_cols.push(PlannedColumnInfo {
                            source_column: col.name.clone(),
                            target_column: out_col.name.clone(),
                            source_type: col.native_type.clone(),
                            target_type: out_col.target_type.clone(),
                            tier: MappingTier::ColumnOverride,
                            is_split_output: true,
                            is_merge_output: false,
                            warning: None,
                        });
                    }
                }
            }

            let src_col_map: HashMap<&str, &NormalizedColumn> = src_table
                .columns
                .iter()
                .map(|c| (c.name.as_str(), c))
                .collect();

            for mr in &compiled_merges {
                let mut src_types = Vec::new();
                for sc in &mr.rule.source_columns {
                    let col = src_col_map.get(sc.as_str()).ok_or_else(|| {
                        AppError::Validation(format!(
                            "merge rule for '{}' references unknown column '{}' in table '{}'",
                            mr.rule.target_column, sc, src_table.name
                        ))
                    })?;
                    src_types.push(col.native_type.as_str());
                }

                let target_col_name = mr.rule.target_column.trim().to_string();
                ddl_cols.push(TargetColumnDdl {
                    name: target_col_name.clone(),
                    target_type: mr.rule.target_type.clone(),
                    is_nullable: mr.rule.is_nullable,
                    is_auto_increment: false,
                    charset: effective_table_cs.map(ToString::to_string),
                    collation: effective_table_coll.map(ToString::to_string),
                });
                planned_cols.push(PlannedColumnInfo {
                    source_column: mr.rule.source_columns.join(" + "),
                    target_column: target_col_name,
                    source_type: src_types.join(" + "),
                    target_type: mr.rule.target_type.clone(),
                    tier: MappingTier::ColumnOverride,
                    is_split_output: false,
                    is_merge_output: true,
                    warning: None,
                });
            }

            let mut seen_target_cols: HashSet<String> = HashSet::new();
            for c in &ddl_cols {
                if !seen_target_cols.insert(c.name.to_ascii_lowercase()) {
                    return Err(AppError::Validation(format!(
                        "duplicate target column '{}' in table '{}'",
                        c.name, target_table_name
                    )));
                }
            }

            let target_schema = req
                .target_schema
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string);

            let remapped_pk = src_table.primary_key.as_ref().and_then(|pk| {
                let cols: Option<Vec<String>> = pk
                    .columns
                    .iter()
                    .map(|c| col_rename_map.get(c).cloned())
                    .collect();
                match cols {
                    Some(mapped) => Some(PrimaryKeyDef {
                        name: pk.name.clone(),
                        columns: mapped,
                    }),
                    None => {
                        table_warnings.push(format!(
                            "Primary key on '{}' references a dropped source column and was omitted from target DDL.",
                            src_table.name
                        ));
                        None
                    }
                }
            });

            let remapped_indexes: Vec<IndexDef> = src_table
                .indexes
                .iter()
                .filter_map(|idx| {
                    let cols: Option<Vec<String>> = idx
                        .columns
                        .iter()
                        .map(|c| col_rename_map.get(c).cloned())
                        .collect();
                    cols.map(|mapped| IndexDef {
                        name: idx.name.clone(),
                        columns: mapped,
                        is_unique: idx.is_unique,
                        is_primary: idx.is_primary,
                        index_type: idx.index_type.clone(),
                    })
                })
                .collect();

            let remapped_fks: Vec<ForeignKeyDef> = src_table
                .foreign_keys
                .iter()
                .filter_map(|fk| {
                    let cols: Option<Vec<String>> = fk
                        .columns
                        .iter()
                        .map(|c| col_rename_map.get(c).cloned())
                        .collect();
                    let mapped_cols = cols?;
                    let ref_table = target_table_map
                        .get(fk.referenced_table.as_str())
                        .cloned()
                        .unwrap_or_else(|| fk.referenced_table.clone());
                    let ref_spec = spec_by_table.get(fk.referenced_table.as_str());
                    let ref_cols: Vec<String> = fk
                        .referenced_columns
                        .iter()
                        .map(|rc| {
                            ref_spec
                                .and_then(|s| s.column_renames.get(rc))
                                .map(|s| s.trim())
                                .filter(|s| !s.is_empty())
                                .map(ToString::to_string)
                                .unwrap_or_else(|| rc.clone())
                        })
                        .collect();
                    Some(ForeignKeyDef {
                        name: fk.name.clone(),
                        columns: mapped_cols,
                        referenced_schema: fk.referenced_schema.clone(),
                        referenced_table: ref_table,
                        referenced_columns: ref_cols,
                        on_delete: fk.on_delete.clone(),
                        on_update: fk.on_update.clone(),
                    })
                })
                .collect();

            let ddl_spec = TargetTableDdlSpec {
                schema: target_schema.clone(),
                name: target_table_name.clone(),
                columns: ddl_cols,
                primary_key: remapped_pk,
                indexes: remapped_indexes,
                foreign_keys: remapped_fks,
                charset: effective_table_cs.map(ToString::to_string),
                collation: effective_table_coll.map(ToString::to_string),
            };

            let mut pre_ddl = String::new();
            if req.drop_existing {
                pre_ddl.push_str(&DdlGenerator::build_drop_table(
                    target_engine,
                    target_schema.as_deref(),
                    &target_table_name,
                ));
                pre_ddl.push('\n');
            }
            pre_ddl.push_str(&DdlGenerator::build_create_table(target_engine, &ddl_spec));
            let post_ddl = DdlGenerator::build_post_data_ddl(
                target_engine,
                &ddl_spec,
                &included_target_tables,
            );

            pre_data_stmts.push(pre_ddl.clone());
            post_data_stmts.extend(post_ddl.clone());

            planned_tables.push(PlannedTableInfo {
                source_table: src_table.name.clone(),
                target_table: target_table_name,
                has_primary_key,
                pk_columns,
                row_count_estimate: src_table.row_count_estimate,
                pre_data_ddl: pre_ddl,
                post_data_ddl: post_ddl,
                columns: planned_cols,
                warnings: table_warnings,
            });
        }

        Ok(MigrationPlanResponse {
            source_engine: source_schema.engine,
            target_engine,
            ordered_tables: topo.ordered_tables,
            cyclic_groups: topo.cyclic_groups,
            pre_data_script: pre_data_stmts.join("\n\n"),
            post_data_script: post_data_stmts.join("\n"),
            warnings: global_warnings,
            tables: planned_tables,
        })
    }
}

/// Combines an optional auto-increment ID range (`id_min`/`id_max`) with any user-supplied `WHERE` predicate.
pub fn effective_where_clause(
    engine: EngineKind,
    src_table: &NormalizedTable,
    spec: &TableMigrationSpec,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(auto_col) = src_table.columns.iter().find(|c| c.is_auto_increment) {
        let qcol = quote_ident(engine, &auto_col.name);
        if let Some(min_id) = spec.id_min {
            parts.push(format!("{qcol} >= {min_id}"));
        }
        if let Some(max_id) = spec.id_max {
            parts.push(format!("{qcol} <= {max_id}"));
        }
    }
    if let Some(w) = spec
        .where_clause
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!("({w})"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" AND "))
    }
}

/// Validates a user-supplied `WHERE` predicate by wrapping it in a synthetic SELECT and parsing with `sqlparser`.
pub fn validate_where_clause(engine: EngineKind, where_clause: &str) -> Result<(), AppError> {
    let synthetic = format!("SELECT 1 FROM _otdb_check WHERE ({where_clause})");
    let stmts = match engine {
        EngineKind::Postgres => Parser::parse_sql(&PostgreSqlDialect {}, &synthetic),
        EngineKind::Mysql | EngineKind::Mariadb => Parser::parse_sql(&MySqlDialect {}, &synthetic),
        EngineKind::Sqlite => Parser::parse_sql(&SQLiteDialect {}, &synthetic),
    }
    .map_err(|e| AppError::Validation(format!("invalid WHERE filter '{where_clause}': {e}")))?;

    if stmts.len() != 1 {
        return Err(AppError::Validation(
            "WHERE filter must be a single boolean expression without semicolons".into(),
        ));
    }
    Ok(())
}
