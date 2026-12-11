use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{
    core::schema::{EngineKind, NormalizedColumn},
    db::repo_presets::MappingPreset,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MappingTier {
    Builtin,
    Preset,
    ColumnOverride,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedColumnType {
    pub target_type: String,
    pub tier: MappingTier,
    pub warning: Option<String>,
}

/// Resolves target SQL column types using a 3-tier precedence hierarchy:
/// `Builtin` -> `MappingPreset` -> `Per-Column Override`.
pub struct TypeMappingEngine;

impl TypeMappingEngine {
    pub fn resolve(
        source_engine: EngineKind,
        target_engine: EngineKind,
        col: &NormalizedColumn,
        preset: Option<&MappingPreset>,
        column_override: Option<&str>,
    ) -> ResolvedColumnType {
        // Tier 3: Explicit Per-Column Override
        if let Some(ov) = column_override.map(str::trim).filter(|s| !s.is_empty()) {
            return ResolvedColumnType {
                target_type: ov.to_string(),
                tier: MappingTier::ColumnOverride,
                warning: None,
            };
        }

        let family = normalize_family(col);

        // Tier 2: Saved / Selected Preset rule
        if let Some(p) = preset {
            let preset_map: HashMap<String, String> = p
                .rules
                .iter()
                .map(|r| (r.source_family.to_ascii_lowercase(), r.target_type.clone()))
                .collect();
            if let Some(mapped) = preset_map.get(&family) {
                return ResolvedColumnType {
                    target_type: mapped.clone(),
                    tier: MappingTier::Preset,
                    warning: None,
                };
            }
        }

        // Tier 1: Built-in Rule Matrix
        let (target_type, warning) = builtin_map(source_engine, target_engine, col, &family);
        ResolvedColumnType {
            target_type,
            tier: MappingTier::Builtin,
            warning,
        }
    }
}

fn normalize_family(col: &NormalizedColumn) -> String {
    let base = col.data_type_family.trim().to_ascii_lowercase();
    let native = col.native_type.trim().to_ascii_lowercase();

    if native.contains("tinyint(1)") || base == "bool" || base == "boolean" {
        return "boolean".to_string();
    }
    if col.is_unsigned {
        if base.contains("bigint") {
            return "bigint_unsigned".to_string();
        }
        if base == "int" || base == "integer" || base == "mediumint" {
            return "int_unsigned".to_string();
        }
        if base == "smallint" || base == "tinyint" {
            return "tinyint_unsigned".to_string();
        }
    }
    base
}

fn builtin_map(
    source_engine: EngineKind,
    target_engine: EngineKind,
    col: &NormalizedColumn,
    family: &str,
) -> (String, Option<String>) {
    // Same-engine identity (with clean DDL normalization)
    if source_engine == target_engine {
        return (col.native_type.clone(), None);
    }

    match target_engine {
        EngineKind::Postgres => match family {
            "boolean" => ("BOOLEAN".into(), None),
            "tinyint" | "tinyint_unsigned" | "smallint" => ("SMALLINT".into(), None),
            "int" | "integer" | "mediumint" => ("INTEGER".into(), None),
            "int_unsigned" | "bigint" => ("BIGINT".into(), None),
            "bigint_unsigned" => (
                "NUMERIC(20,0)".into(),
                Some(format!(
                    "Column '{}' is UNSIGNED BIGINT; mapped to NUMERIC(20,0) to prevent signed i64 overflow",
                    col.name
                )),
            ),
            "float" => ("REAL".into(), None),
            "double" | "real" => ("DOUBLE PRECISION".into(), None),
            "decimal" | "numeric" => {
                let p = col.numeric_precision.unwrap_or(18);
                let s = col.numeric_scale.unwrap_or(4);
                (format!("NUMERIC({p},{s})"), None)
            }
            "varchar" | "char" | "string" => {
                if let Some(len) = col.max_length.filter(|&l| l > 0 && l <= 10485760) {
                    (format!("VARCHAR({len})"), None)
                } else {
                    ("TEXT".into(), None)
                }
            }
            "text" | "mediumtext" | "longtext" | "clob" => ("TEXT".into(), None),
            "json" | "jsonb" => ("JSONB".into(), None),
            "uuid" => ("UUID".into(), None),
            "blob" | "bytea" | "binary" | "varbinary" | "longblob" | "mediumblob" => {
                ("BYTEA".into(), None)
            }
            "date" => ("DATE".into(), None),
            "time" => ("TIME".into(), None),
            "datetime" | "timestamp" => ("TIMESTAMP WITHOUT TIME ZONE".into(), None),
            "timestamptz" => ("TIMESTAMP WITH TIME ZONE".into(), None),
            "enum" => (
                "TEXT".into(),
                Some(format!(
                    "Column '{}' ENUM mapped to TEXT in PostgreSQL",
                    col.name
                )),
            ),
            _ => ("TEXT".into(), None),
        },
        EngineKind::Mysql | EngineKind::Mariadb => match family {
            "boolean" => ("TINYINT(1)".into(), None),
            "tinyint" => ("TINYINT".into(), None),
            "tinyint_unsigned" => ("TINYINT UNSIGNED".into(), None),
            "smallint" => ("SMALLINT".into(), None),
            "int" | "integer" => ("INT".into(), None),
            "int_unsigned" => ("INT UNSIGNED".into(), None),
            "bigint" => ("BIGINT".into(), None),
            "bigint_unsigned" => ("BIGINT UNSIGNED".into(), None),
            "float" | "real" => ("FLOAT".into(), None),
            "double" => ("DOUBLE".into(), None),
            "decimal" | "numeric" => {
                let p = col.numeric_precision.unwrap_or(18).min(65);
                let s = col.numeric_scale.unwrap_or(4).min(30);
                (format!("DECIMAL({p},{s})"), None)
            }
            "varchar" | "string" => {
                let len = col.max_length.unwrap_or(255).clamp(1, 16383);
                (format!("VARCHAR({len})"), None)
            }
            "char" => {
                let len = col.max_length.unwrap_or(36).clamp(1, 255);
                (format!("CHAR({len})"), None)
            }
            "text" | "mediumtext" | "longtext" | "clob" => ("LONGTEXT".into(), None),
            "json" | "jsonb" => ("JSON".into(), None),
            "uuid" => ("CHAR(36)".into(), None),
            "blob" | "bytea" | "binary" | "varbinary" => ("LONGBLOB".into(), None),
            "date" => ("DATE".into(), None),
            "time" => ("TIME".into(), None),
            "datetime" | "timestamp" | "timestamptz" => ("DATETIME(6)".into(), None),
            _ => ("LONGTEXT".into(), None),
        },
        EngineKind::Sqlite => match family {
            "boolean" | "tinyint" | "tinyint_unsigned" | "smallint" | "int" | "integer"
            | "int_unsigned" | "bigint" => ("INTEGER".into(), None),
            "bigint_unsigned" | "decimal" | "numeric" => (
                "TEXT".into(),
                Some(format!(
                    "Column '{}' stored as TEXT in SQLite to preserve exact numeric precision",
                    col.name
                )),
            ),
            "float" | "double" | "real" => ("REAL".into(), None),
            "blob" | "bytea" | "binary" | "varbinary" => ("BLOB".into(), None),
            _ => ("TEXT".into(), None),
        },
    }
}
