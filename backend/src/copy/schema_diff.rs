use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::{
    core::{
        identifiers::quote_qualified,
        schema::{EngineKind, NormalizedColumn, NormalizedSchema, NormalizedTable},
    },
    migration::{
        ddl_gen::{DdlGenerator, TargetColumnDdl, TargetTableDdlSpec},
        type_mapper::TypeMappingEngine,
    },
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    MissingInTarget,
    ExtraInTarget,
    Modified,
    Matched,
}

#[derive(Debug, Clone, Serialize)]
pub struct ColumnDiffItem {
    pub column_name: String,
    pub kind: DiffKind,
    pub source_type: Option<String>,
    pub target_type: Option<String>,
    pub details: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableDiffItem {
    pub table_name: String,
    pub kind: DiffKind,
    pub column_diffs: Vec<ColumnDiffItem>,
    pub sync_ddl: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchemaDiffReport {
    pub source_engine: EngineKind,
    pub target_engine: EngineKind,
    pub tables: Vec<TableDiffItem>,
    pub full_sync_script: String,
}

pub struct SchemaDiffEngine;

impl SchemaDiffEngine {
    #[allow(dead_code)]
    pub fn compare(source: &NormalizedSchema, target: &NormalizedSchema) -> SchemaDiffReport {
        Self::compare_tables(source, target, &[])
    }

    pub fn compare_tables(
        source: &NormalizedSchema,
        target: &NormalizedSchema,
        selected_tables: &[String],
    ) -> SchemaDiffReport {
        let filter_set: std::collections::HashSet<&str> =
            selected_tables.iter().map(String::as_str).collect();

        let mut src_tables: BTreeMap<String, &NormalizedTable> = BTreeMap::new();
        for ns in &source.namespaces {
            for t in &ns.tables {
                if filter_set.is_empty() || filter_set.contains(t.name.as_str()) {
                    src_tables.insert(t.name.clone(), t);
                }
            }
        }

        let mut dst_tables: BTreeMap<String, &NormalizedTable> = BTreeMap::new();
        for ns in &target.namespaces {
            for t in &ns.tables {
                if filter_set.is_empty() || filter_set.contains(t.name.as_str()) {
                    dst_tables.insert(t.name.clone(), t);
                }
            }
        }

        let all_names: BTreeSet<String> = src_tables
            .keys()
            .chain(dst_tables.keys())
            .cloned()
            .collect();

        let mut table_items = Vec::new();
        let mut all_ddl = Vec::new();

        for name in all_names {
            match (src_tables.get(&name), dst_tables.get(&name)) {
                (Some(src_t), None) => {
                    let cols = src_t
                        .columns
                        .iter()
                        .map(|c| {
                            let resolved = TypeMappingEngine::resolve(
                                source.engine,
                                target.engine,
                                c,
                                None,
                                None,
                            );
                            TargetColumnDdl {
                                name: c.name.clone(),
                                target_type: resolved.target_type,
                                is_nullable: c.is_nullable,
                                is_auto_increment: c.is_auto_increment,
                                charset: c.charset.clone(),
                                collation: c.collation.clone(),
                            }
                        })
                        .collect();
                    let spec = TargetTableDdlSpec {
                        schema: None,
                        name: src_t.name.clone(),
                        columns: cols,
                        primary_key: src_t.primary_key.clone(),
                        indexes: src_t.indexes.clone(),
                        foreign_keys: src_t.foreign_keys.clone(),
                        charset: src_t.charset.clone(),
                        collation: src_t.collation.clone(),
                    };
                    let create_sql = DdlGenerator::build_create_table(target.engine, &spec);
                    all_ddl.push(create_sql.clone());

                    let col_diffs = src_t
                        .columns
                        .iter()
                        .map(|c| ColumnDiffItem {
                            column_name: c.name.clone(),
                            kind: DiffKind::MissingInTarget,
                            source_type: Some(c.native_type.clone()),
                            target_type: None,
                            details: Some("Table missing in target".into()),
                        })
                        .collect();

                    table_items.push(TableDiffItem {
                        table_name: name,
                        kind: DiffKind::MissingInTarget,
                        column_diffs: col_diffs,
                        sync_ddl: vec![create_sql],
                    });
                }
                (None, Some(dst_t)) => {
                    let col_diffs = dst_t
                        .columns
                        .iter()
                        .map(|c| ColumnDiffItem {
                            column_name: c.name.clone(),
                            kind: DiffKind::ExtraInTarget,
                            source_type: None,
                            target_type: Some(c.native_type.clone()),
                            details: Some("Table exists only in target".into()),
                        })
                        .collect();
                    table_items.push(TableDiffItem {
                        table_name: name,
                        kind: DiffKind::ExtraInTarget,
                        column_diffs: col_diffs,
                        sync_ddl: Vec::new(),
                    });
                }
                (Some(src_t), Some(dst_t)) => {
                    let (col_diffs, sync_ddl, has_diff) =
                        compare_columns(source.engine, target.engine, src_t, dst_t);
                    all_ddl.extend(sync_ddl.clone());
                    table_items.push(TableDiffItem {
                        table_name: name,
                        kind: if has_diff {
                            DiffKind::Modified
                        } else {
                            DiffKind::Matched
                        },
                        column_diffs: col_diffs,
                        sync_ddl,
                    });
                }
                (None, None) => {}
            }
        }

        SchemaDiffReport {
            source_engine: source.engine,
            target_engine: target.engine,
            tables: table_items,
            full_sync_script: all_ddl.join("\n"),
        }
    }
}

fn compare_columns(
    src_engine: EngineKind,
    dst_engine: EngineKind,
    src_t: &NormalizedTable,
    dst_t: &NormalizedTable,
) -> (Vec<ColumnDiffItem>, Vec<String>, bool) {
    let src_cols: BTreeMap<&str, &NormalizedColumn> =
        src_t.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    let dst_cols: BTreeMap<&str, &NormalizedColumn> =
        dst_t.columns.iter().map(|c| (c.name.as_str(), c)).collect();

    let all_col_names: BTreeSet<&str> = src_cols.keys().chain(dst_cols.keys()).copied().collect();

    let q_table = quote_qualified(dst_engine, None, &dst_t.name);
    let mut diffs = Vec::new();
    let mut sync_ddl = Vec::new();
    let mut has_diff = false;

    for col_name in all_col_names {
        match (src_cols.get(col_name), dst_cols.get(col_name)) {
            (Some(sc), None) => {
                has_diff = true;
                let resolved = TypeMappingEngine::resolve(src_engine, dst_engine, sc, None, None);
                let null_sql = if sc.is_nullable { "" } else { " NOT NULL" };
                let q_col = crate::core::identifiers::quote_ident(dst_engine, col_name);
                sync_ddl.push(format!(
                    "ALTER TABLE {q_table} ADD COLUMN {q_col} {}{null_sql};",
                    resolved.target_type
                ));
                diffs.push(ColumnDiffItem {
                    column_name: col_name.to_string(),
                    kind: DiffKind::MissingInTarget,
                    source_type: Some(sc.native_type.clone()),
                    target_type: None,
                    details: Some(format!("Add column as {}", resolved.target_type)),
                });
            }
            (None, Some(dc)) => {
                has_diff = true;
                diffs.push(ColumnDiffItem {
                    column_name: col_name.to_string(),
                    kind: DiffKind::ExtraInTarget,
                    source_type: None,
                    target_type: Some(dc.native_type.clone()),
                    details: Some("Extra column in target (manual drop if unwanted)".into()),
                });
            }
            (Some(sc), Some(dc)) => {
                let type_diff = !sc.native_type.eq_ignore_ascii_case(&dc.native_type)
                    && !sc
                        .data_type_family
                        .eq_ignore_ascii_case(&dc.data_type_family);
                let null_diff = sc.is_nullable != dc.is_nullable;
                if type_diff || null_diff {
                    has_diff = true;
                    let mut notes = Vec::new();
                    if type_diff {
                        notes.push(format!("type: {} vs {}", sc.native_type, dc.native_type));
                    }
                    if null_diff {
                        notes.push(format!(
                            "nullable: {} vs {}",
                            sc.is_nullable, dc.is_nullable
                        ));
                    }
                    diffs.push(ColumnDiffItem {
                        column_name: col_name.to_string(),
                        kind: DiffKind::Modified,
                        source_type: Some(sc.native_type.clone()),
                        target_type: Some(dc.native_type.clone()),
                        details: Some(notes.join("; ")),
                    });
                } else {
                    diffs.push(ColumnDiffItem {
                        column_name: col_name.to_string(),
                        kind: DiffKind::Matched,
                        source_type: Some(sc.native_type.clone()),
                        target_type: Some(dc.native_type.clone()),
                        details: None,
                    });
                }
            }
            (None, None) => {}
        }
    }

    (diffs, sync_ddl, has_diff)
}
