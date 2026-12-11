use crate::core::schema::EngineKind;

/// Quotes an SQL identifier safely for the target engine dialect to prevent identifier injection.
pub fn quote_ident(engine: EngineKind, ident: &str) -> String {
    match engine {
        EngineKind::Postgres | EngineKind::Sqlite => {
            format!("\"{}\"", ident.replace('"', "\"\""))
        }
        EngineKind::Mysql | EngineKind::Mariadb => {
            format!("`{}`", ident.replace('`', "``"))
        }
    }
}

/// Quotes a qualified `schema.table` or `table` identifier safely.
#[allow(dead_code)]
pub fn quote_qualified(engine: EngineKind, schema: Option<&str>, table: &str) -> String {
    match schema {
        Some(s) if !s.is_empty() => {
            format!("{}.{}", quote_ident(engine, s), quote_ident(engine, table))
        }
        _ => quote_ident(engine, table),
    }
}
