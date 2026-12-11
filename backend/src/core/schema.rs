use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Postgres,
    Mysql,
    Mariadb,
    Sqlite,
}

impl EngineKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EngineKind::Postgres => "postgres",
            EngineKind::Mysql => "mysql",
            EngineKind::Mariadb => "mariadb",
            EngineKind::Sqlite => "sqlite",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "postgres" | "postgresql" => Ok(EngineKind::Postgres),
            "mysql" => Ok(EngineKind::Mysql),
            "mariadb" => Ok(EngineKind::Mariadb),
            "sqlite" | "sqlite3" => Ok(EngineKind::Sqlite),
            other => Err(AppError::Validation(format!(
                "unsupported engine: '{other}'"
            ))),
        }
    }

    pub fn default_port(&self) -> Option<u16> {
        match self {
            EngineKind::Postgres => Some(5432),
            EngineKind::Mysql | EngineKind::Mariadb => Some(3306),
            EngineKind::Sqlite => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedSchema {
    pub connection_id: String,
    pub engine: EngineKind,
    pub server_version: String,
    pub database_name: String,
    #[serde(default)]
    pub available_databases: Vec<String>,
    pub default_charset: Option<String>,
    pub default_collation: Option<String>,
    pub namespaces: Vec<SchemaNamespace>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaNamespace {
    pub name: String,
    pub tables: Vec<NormalizedTable>,
    pub sequences: Vec<SequenceDef>,
    #[serde(default)]
    pub views: Vec<ViewDef>,
    #[serde(default)]
    pub routines: Vec<RoutineDef>,
    #[serde(default)]
    pub triggers: Vec<TriggerDef>,
    #[serde(default)]
    pub events: Vec<EventDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedTable {
    pub schema: String,
    pub name: String,
    pub columns: Vec<NormalizedColumn>,
    pub primary_key: Option<PrimaryKeyDef>,
    pub foreign_keys: Vec<ForeignKeyDef>,
    pub indexes: Vec<IndexDef>,
    pub row_count_estimate: Option<i64>,
    #[serde(default)]
    pub size_bytes: Option<i64>,
    #[serde(default)]
    pub auto_increment_value: Option<i64>,
    pub charset: Option<String>,
    pub collation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedColumn {
    pub name: String,
    pub ordinal_position: i32,
    pub native_type: String,
    pub data_type_family: String,
    pub is_nullable: bool,
    pub is_unsigned: bool,
    pub is_auto_increment: bool,
    pub max_length: Option<i64>,
    pub numeric_precision: Option<i32>,
    pub numeric_scale: Option<i32>,
    pub charset: Option<String>,
    pub collation: Option<String>,
    pub default_expr: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimaryKeyDef {
    pub name: Option<String>,
    pub columns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForeignKeyDef {
    pub name: String,
    pub columns: Vec<String>,
    pub referenced_schema: String,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    pub on_delete: Option<String>,
    pub on_update: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexDef {
    pub name: String,
    pub columns: Vec<String>,
    pub is_unique: bool,
    pub is_primary: bool,
    pub index_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SequenceDef {
    pub schema: String,
    pub name: String,
    pub data_type: Option<String>,
    pub current_value: Option<i64>,
    pub owned_by_table: Option<String>,
    pub owned_by_column: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewDef {
    pub schema: String,
    pub name: String,
    pub definition_sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutineDef {
    pub schema: String,
    pub name: String,
    /// `"function"` or `"procedure"`
    pub routine_type: String,
    pub definition_sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerDef {
    pub schema: String,
    pub name: String,
    pub table_name: String,
    pub definition_sql: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventDef {
    pub schema: String,
    pub name: String,
    pub definition_sql: String,
}
