use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use futures::StreamExt;
use rust_decimal::Decimal;
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlRow, MySqlSslMode},
    pool::PoolConnection,
    Column, Either, Executor, MySql, MySqlPool, Row, TypeInfo, ValueRef,
};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::{
            EngineKind, EventDef, ForeignKeyDef, IndexDef, NormalizedColumn, NormalizedSchema,
            NormalizedTable, PrimaryKeyDef, RoutineDef, SchemaNamespace, SequenceDef, TriggerDef,
            ViewDef,
        },
        value::{CanonicalRow, CanonicalValue},
    },
    db::repo_connections::ResolvedConnection,
    error::AppError,
    security::readonly::read_only_session_init_sql,
};

use super::{
    AnalysisTelemetry, CapabilityNotice, DatabaseDriver, DriverQueryOutput, IndexTelemetry,
    InsertMode, QueryColumnMeta, TableTelemetry, TransferOptions, WriteSession,
};

pub struct MySqlMariaDriver {
    pool: MySqlPool,
    engine: EngineKind,
    database_name: String,
}

fn strip_mysql_definer(ddl: &str) -> String {
    // Strip `DEFINER=`user`@`host` ` so SHOW CREATE VIEW/FUNCTION/PROCEDURE/TRIGGER executes cleanly on any target user
    if let Some(idx) = ddl.find("DEFINER=") {
        let rest = &ddl[idx + 8..];
        if let Some(space_rel) = rest.find(' ') {
            return format!("{}{}", &ddl[..idx], &rest[space_rel + 1..]);
        }
    }
    ddl.to_string()
}

fn col_opt_str(row: &MySqlRow, col: &str) -> Option<String> {
    if let Ok(v) = row.try_get::<Option<String>, _>(col) {
        return v;
    }
    if let Ok(v) = row.try_get::<Option<Vec<u8>>, _>(col) {
        return v.map(|b| String::from_utf8_lossy(&b).into_owned());
    }
    None
}

fn col_str(row: &MySqlRow, col: &str) -> Result<String, AppError> {
    col_opt_str(row, col).ok_or_else(|| {
        AppError::Driver(format!("MySQL introspection missing string column '{col}'"))
    })
}

fn col_opt_i64(row: &MySqlRow, col: &str) -> Option<i64> {
    if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(col) {
        return Some(v);
    }
    if let Ok(Some(v)) = row.try_get::<Option<u64>, _>(col) {
        return i64::try_from(v).ok();
    }
    if let Ok(Some(v)) = row.try_get::<Option<i32>, _>(col) {
        return Some(v as i64);
    }
    if let Ok(Some(v)) = row.try_get::<Option<u32>, _>(col) {
        return Some(v as i64);
    }
    None
}

impl MySqlMariaDriver {
    pub async fn connect(
        conn: &ResolvedConnection,
        host: &str,
        port: u16,
    ) -> Result<Self, AppError> {
        let db_name = conn
            .database_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "information_schema".to_string());

        let ssl_mode = match conn.ssl_mode.to_ascii_lowercase().as_str() {
            "disable" => MySqlSslMode::Disabled,
            "require" => MySqlSslMode::Required,
            "verify-ca" => MySqlSslMode::VerifyCa,
            "verify-full" => MySqlSslMode::VerifyIdentity,
            _ => MySqlSslMode::Preferred,
        };

        let mut opts = MySqlConnectOptions::new()
            .host(host)
            .port(port)
            .database(&db_name)
            .ssl_mode(ssl_mode);

        if let Some(user) = &conn.username {
            opts = opts.username(user);
        }
        if let Some(pw) = &conn.password {
            opts = opts.password(pw);
        }
        if let Some(ca) = &conn.ssl_ca_pem {
            if !ca.trim().is_empty() {
                opts = opts.ssl_ca_from_pem(ca.as_bytes().to_vec());
            }
        }
        if let Some(cert) = &conn.ssl_client_cert_pem {
            if !cert.trim().is_empty() {
                opts = opts.ssl_client_cert_from_pem(cert.as_bytes());
            }
        }
        if let Some(key) = &conn.ssl_client_key_pem {
            if !key.trim().is_empty() {
                opts = opts.ssl_client_key_from_pem(key.as_bytes());
            }
        }

        let is_read_only = conn.is_read_only;
        let engine = conn.engine;
        let session_tz =
            crate::db::repo_connections::normalize_and_validate_timezone(conn.timezone.as_deref())?;
        let pool = MySqlPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .after_connect(move |mysql_conn, _meta| {
                let session_tz = session_tz.clone();
                Box::pin(async move {
                    if let Some(tz) = session_tz {
                        let sql = format!("SET time_zone = '{tz}'");
                        sqlx::query(&sql).execute(&mut *mysql_conn).await?;
                    }
                    if is_read_only {
                        if let Some(sql) = read_only_session_init_sql(engine) {
                            sqlx::query(sql).execute(mysql_conn).await?;
                        }
                    }
                    Ok(())
                })
            })
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Driver(format!("MySQL/MariaDB connect error: {e}")))?;

        Ok(Self {
            pool,
            engine: conn.engine,
            database_name: db_name,
        })
    }
}

#[async_trait]
impl DatabaseDriver for MySqlMariaDriver {
    async fn ping(&self) -> Result<String, AppError> {
        let version: String = sqlx::query_scalar("SELECT VERSION()")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("MySQL/MariaDB ping failed: {e}")))?;
        Ok(version)
    }

    async fn introspect_schema(&self, connection_id: &str) -> Result<NormalizedSchema, AppError> {
        let server_version = self.ping().await?;

        let db_rows = sqlx::query(
            "SELECT CAST(SCHEMA_NAME AS CHAR) AS SCHEMA_NAME
             FROM INFORMATION_SCHEMA.SCHEMATA
             WHERE SCHEMA_NAME NOT IN ('information_schema', 'mysql', 'performance_schema', 'sys')
             ORDER BY SCHEMA_NAME",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();

        let available_databases: Vec<String> = db_rows
            .iter()
            .filter_map(|r| col_opt_str(r, "SCHEMA_NAME"))
            .collect();

        let active_db = if self
            .database_name
            .eq_ignore_ascii_case("information_schema")
        {
            available_databases
                .first()
                .cloned()
                .unwrap_or_else(|| self.database_name.clone())
        } else {
            self.database_name.clone()
        };

        let db_meta = sqlx::query(
            "SELECT CAST(DEFAULT_CHARACTER_SET_NAME AS CHAR) AS DEFAULT_CHARACTER_SET_NAME,
                    CAST(DEFAULT_COLLATION_NAME AS CHAR) AS DEFAULT_COLLATION_NAME
             FROM INFORMATION_SCHEMA.SCHEMATA
             WHERE SCHEMA_NAME = ?",
        )
        .bind(&active_db)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("MySQL schema metadata failed: {e}")))?;

        let default_charset = db_meta
            .as_ref()
            .and_then(|r| col_opt_str(r, "DEFAULT_CHARACTER_SET_NAME"));
        let default_collation = db_meta
            .as_ref()
            .and_then(|r| col_opt_str(r, "DEFAULT_COLLATION_NAME"));

        // 1. Tables (bypass MySQL 8+ 24h INFORMATION_SCHEMA stats cache when supported)
        let mut stats_conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL connection acquire failed: {e}")))?;
        let _ = stats_conn
            .execute("SET SESSION information_schema_stats_expiry = 0")
            .await;
        let table_rows = sqlx::query(
            "SELECT CAST(t.TABLE_SCHEMA AS CHAR) AS TABLE_SCHEMA,
                    CAST(t.TABLE_NAME AS CHAR) AS TABLE_NAME,
                    CAST(t.TABLE_ROWS AS SIGNED) AS TABLE_ROWS,
                    CAST((COALESCE(t.DATA_LENGTH, 0) + COALESCE(t.INDEX_LENGTH, 0)) AS SIGNED) AS SIZE_BYTES,
                    CAST(t.AUTO_INCREMENT AS SIGNED) AS AUTO_INCREMENT,
                    CAST(t.TABLE_COLLATION AS CHAR) AS TABLE_COLLATION,
                    CAST(ccsa.CHARACTER_SET_NAME AS CHAR) AS TABLE_CHARSET
             FROM INFORMATION_SCHEMA.TABLES t
             LEFT JOIN INFORMATION_SCHEMA.COLLATION_CHARACTER_SET_APPLICABILITY ccsa
               ON ccsa.COLLATION_NAME = t.TABLE_COLLATION
             WHERE t.TABLE_SCHEMA = ?
               AND t.TABLE_TYPE = 'BASE TABLE'
             ORDER BY t.TABLE_NAME",
        )
        .bind(&active_db)
        .fetch_all(&mut *stats_conn)
        .await
        .map_err(|e| AppError::Driver(format!("MySQL table introspection failed: {e}")))?;
        drop(stats_conn);

        let mut tables = Vec::new();
        let mut table_idx: HashMap<String, usize> = HashMap::new();
        let mut sequences = Vec::new();

        for row in &table_rows {
            let name = col_str(row, "TABLE_NAME")?;
            let est = col_opt_i64(row, "TABLE_ROWS");
            let auto_inc = col_opt_i64(row, "AUTO_INCREMENT");
            if let Some(val) = auto_inc {
                sequences.push(SequenceDef {
                    schema: active_db.clone(),
                    name: format!("{name}_auto_increment"),
                    data_type: Some("bigint".to_string()),
                    current_value: Some(val),
                    owned_by_table: Some(name.clone()),
                    owned_by_column: None,
                });
            }

            table_idx.insert(name.clone(), tables.len());
            tables.push(NormalizedTable {
                schema: active_db.clone(),
                name,
                columns: Vec::new(),
                primary_key: None,
                foreign_keys: Vec::new(),
                indexes: Vec::new(),
                row_count_estimate: est,
                size_bytes: col_opt_i64(row, "SIZE_BYTES"),
                auto_increment_value: auto_inc,
                charset: col_opt_str(row, "TABLE_CHARSET"),
                collation: col_opt_str(row, "TABLE_COLLATION"),
            });
        }

        // 2. Columns
        let col_rows = sqlx::query(
            "SELECT CAST(TABLE_NAME AS CHAR) AS TABLE_NAME,
                    CAST(COLUMN_NAME AS CHAR) AS COLUMN_NAME,
                    CAST(ORDINAL_POSITION AS SIGNED) AS ORDINAL_POSITION,
                    CAST(COLUMN_TYPE AS CHAR) AS COLUMN_TYPE,
                    CAST(DATA_TYPE AS CHAR) AS DATA_TYPE,
                    CAST(IS_NULLABLE AS CHAR) AS IS_NULLABLE,
                    CHARACTER_MAXIMUM_LENGTH,
                    NUMERIC_PRECISION,
                    NUMERIC_SCALE,
                    CAST(CHARACTER_SET_NAME AS CHAR) AS CHARACTER_SET_NAME,
                    CAST(COLLATION_NAME AS CHAR) AS COLLATION_NAME,
                    CAST(COLUMN_DEFAULT AS CHAR) AS COLUMN_DEFAULT,
                    CAST(EXTRA AS CHAR) AS EXTRA
             FROM INFORMATION_SCHEMA.COLUMNS
             WHERE TABLE_SCHEMA = ?
             ORDER BY TABLE_NAME, ORDINAL_POSITION",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("MySQL column introspection failed: {e}")))?;

        for row in &col_rows {
            let tname = col_str(row, "TABLE_NAME")?;
            if let Some(&idx) = table_idx.get(&tname) {
                let column_type = col_str(row, "COLUMN_TYPE")?;
                let extra = col_opt_str(row, "EXTRA").unwrap_or_default();
                let is_nullable_str = col_opt_str(row, "IS_NULLABLE").unwrap_or_default();

                tables[idx].columns.push(NormalizedColumn {
                    name: col_str(row, "COLUMN_NAME")?,
                    ordinal_position: col_opt_i64(row, "ORDINAL_POSITION").unwrap_or(0) as i32,
                    native_type: column_type.clone(),
                    data_type_family: col_opt_str(row, "DATA_TYPE").unwrap_or_default(),
                    is_nullable: is_nullable_str.eq_ignore_ascii_case("YES"),
                    is_unsigned: column_type.to_ascii_lowercase().contains("unsigned"),
                    is_auto_increment: extra.to_ascii_lowercase().contains("auto_increment"),
                    max_length: col_opt_i64(row, "CHARACTER_MAXIMUM_LENGTH"),
                    numeric_precision: col_opt_i64(row, "NUMERIC_PRECISION").map(|v| v as i32),
                    numeric_scale: col_opt_i64(row, "NUMERIC_SCALE").map(|v| v as i32),
                    charset: col_opt_str(row, "CHARACTER_SET_NAME"),
                    collation: col_opt_str(row, "COLLATION_NAME"),
                    default_expr: col_opt_str(row, "COLUMN_DEFAULT"),
                });
            }
        }

        // 3. Indexes & Primary Keys
        let idx_rows = sqlx::query(
            "SELECT CAST(TABLE_NAME AS CHAR) AS TABLE_NAME,
                    CAST(INDEX_NAME AS CHAR) AS INDEX_NAME,
                    CAST(NON_UNIQUE AS SIGNED) AS NON_UNIQUE,
                    CAST(COLUMN_NAME AS CHAR) AS COLUMN_NAME,
                    CAST(INDEX_TYPE AS CHAR) AS INDEX_TYPE
             FROM INFORMATION_SCHEMA.STATISTICS
             WHERE TABLE_SCHEMA = ?
             ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("MySQL index introspection failed: {e}")))?;

        let mut grouped_idx: BTreeMap<(String, String), (bool, Option<String>, Vec<String>)> =
            BTreeMap::new();
        for row in &idx_rows {
            let tname = col_str(row, "TABLE_NAME")?;
            let iname = col_str(row, "INDEX_NAME")?;
            let non_unique = col_opt_i64(row, "NON_UNIQUE").unwrap_or(1);
            let col = col_opt_str(row, "COLUMN_NAME").unwrap_or_else(|| "<expr>".to_string());
            let itype = col_opt_str(row, "INDEX_TYPE");
            let entry = grouped_idx
                .entry((tname, iname))
                .or_insert_with(|| (non_unique == 0, itype, Vec::new()));
            entry.2.push(col);
        }

        for ((tname, iname), (is_unique, index_type, columns)) in grouped_idx {
            if let Some(&idx) = table_idx.get(&tname) {
                let is_primary = iname.eq_ignore_ascii_case("PRIMARY");
                if is_primary {
                    tables[idx].primary_key = Some(PrimaryKeyDef {
                        name: Some(iname.clone()),
                        columns: columns.clone(),
                    });
                }
                tables[idx].indexes.push(IndexDef {
                    name: iname,
                    columns,
                    is_unique,
                    is_primary,
                    index_type,
                });
            }
        }

        // 4. Foreign Keys
        let fk_rows = sqlx::query(
            "SELECT CAST(kcu.TABLE_NAME AS CHAR) AS TABLE_NAME,
                    CAST(kcu.CONSTRAINT_NAME AS CHAR) AS CONSTRAINT_NAME,
                    CAST(kcu.COLUMN_NAME AS CHAR) AS COLUMN_NAME,
                    CAST(kcu.REFERENCED_TABLE_SCHEMA AS CHAR) AS REFERENCED_TABLE_SCHEMA,
                    CAST(kcu.REFERENCED_TABLE_NAME AS CHAR) AS REFERENCED_TABLE_NAME,
                    CAST(kcu.REFERENCED_COLUMN_NAME AS CHAR) AS REFERENCED_COLUMN_NAME,
                    CAST(rc.DELETE_RULE AS CHAR) AS DELETE_RULE,
                    CAST(rc.UPDATE_RULE AS CHAR) AS UPDATE_RULE
             FROM INFORMATION_SCHEMA.KEY_COLUMN_USAGE kcu
             JOIN INFORMATION_SCHEMA.REFERENTIAL_CONSTRAINTS rc
               ON rc.CONSTRAINT_SCHEMA = kcu.CONSTRAINT_SCHEMA
              AND rc.CONSTRAINT_NAME = kcu.CONSTRAINT_NAME
              AND rc.TABLE_NAME = kcu.TABLE_NAME
             WHERE kcu.TABLE_SCHEMA = ?
               AND kcu.REFERENCED_TABLE_NAME IS NOT NULL
             ORDER BY kcu.TABLE_NAME, kcu.CONSTRAINT_NAME, kcu.ORDINAL_POSITION",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("MySQL FK introspection failed: {e}")))?;

        let mut grouped_fk: BTreeMap<(String, String), ForeignKeyDef> = BTreeMap::new();
        for row in &fk_rows {
            let tname = col_str(row, "TABLE_NAME")?;
            let cname = col_str(row, "CONSTRAINT_NAME")?;
            let ref_schema =
                col_opt_str(row, "REFERENCED_TABLE_SCHEMA").unwrap_or_else(|| active_db.clone());
            let ref_table = col_str(row, "REFERENCED_TABLE_NAME")?;
            let entry = grouped_fk
                .entry((tname, cname.clone()))
                .or_insert_with(|| ForeignKeyDef {
                    name: cname,
                    columns: Vec::new(),
                    referenced_schema: ref_schema,
                    referenced_table: ref_table,
                    referenced_columns: Vec::new(),
                    on_delete: col_opt_str(row, "DELETE_RULE"),
                    on_update: col_opt_str(row, "UPDATE_RULE"),
                });
            if let Some(c) = col_opt_str(row, "COLUMN_NAME") {
                entry.columns.push(c);
            }
            if let Some(rc) = col_opt_str(row, "REFERENCED_COLUMN_NAME") {
                entry.referenced_columns.push(rc);
            }
        }

        for ((tname, _), fk) in grouped_fk {
            if let Some(&idx) = table_idx.get(&tname) {
                tables[idx].foreign_keys.push(fk);
            }
        }

        let mut views = Vec::new();
        let view_names = sqlx::query_scalar::<_, String>(
            "SELECT TABLE_NAME FROM INFORMATION_SCHEMA.VIEWS WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        for vname in view_names {
            let show_sql = format!(
                "SHOW CREATE VIEW {}.{}",
                quote_ident(self.engine, &active_db),
                quote_ident(self.engine, &vname)
            );
            if let Ok(row) = sqlx::query(&show_sql).fetch_one(&self.pool).await {
                if let Some(def) = col_opt_str(&row, "Create View") {
                    views.push(ViewDef {
                        schema: active_db.clone(),
                        name: vname,
                        definition_sql: strip_mysql_definer(&def),
                    });
                }
            }
        }

        let mut routines = Vec::new();
        let routine_rows = sqlx::query(
            "SELECT ROUTINE_NAME, ROUTINE_TYPE FROM INFORMATION_SCHEMA.ROUTINES WHERE ROUTINE_SCHEMA = ? ORDER BY ROUTINE_TYPE, ROUTINE_NAME",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        for r in routine_rows {
            if let (Some(rname), Some(rtype)) = (
                col_opt_str(&r, "ROUTINE_NAME"),
                col_opt_str(&r, "ROUTINE_TYPE"),
            ) {
                let kind_upper = rtype.to_ascii_uppercase();
                let show_sql = format!(
                    "SHOW CREATE {kind_upper} {}.{}",
                    quote_ident(self.engine, &active_db),
                    quote_ident(self.engine, &rname)
                );
                let col_key = if kind_upper == "PROCEDURE" {
                    "Create Procedure"
                } else {
                    "Create Function"
                };
                if let Ok(row) = sqlx::query(&show_sql).fetch_one(&self.pool).await {
                    if let Some(def) = col_opt_str(&row, col_key) {
                        routines.push(RoutineDef {
                            schema: active_db.clone(),
                            name: rname,
                            routine_type: rtype.to_ascii_lowercase(),
                            definition_sql: strip_mysql_definer(&def),
                        });
                    }
                }
            }
        }

        let mut triggers = Vec::new();
        let trig_rows = sqlx::query(
            "SELECT TRIGGER_NAME, EVENT_OBJECT_TABLE FROM INFORMATION_SCHEMA.TRIGGERS WHERE TRIGGER_SCHEMA = ? ORDER BY TRIGGER_NAME",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        for tr in trig_rows {
            if let (Some(trname), Some(tname)) = (
                col_opt_str(&tr, "TRIGGER_NAME"),
                col_opt_str(&tr, "EVENT_OBJECT_TABLE"),
            ) {
                let show_sql = format!(
                    "SHOW CREATE TRIGGER {}.{}",
                    quote_ident(self.engine, &active_db),
                    quote_ident(self.engine, &trname)
                );
                if let Ok(row) = sqlx::query(&show_sql).fetch_one(&self.pool).await {
                    if let Some(def) = col_opt_str(&row, "SQL Original Statement") {
                        triggers.push(TriggerDef {
                            schema: active_db.clone(),
                            name: trname,
                            table_name: tname,
                            definition_sql: strip_mysql_definer(&def),
                        });
                    }
                }
            }
        }

        let mut events = Vec::new();
        let event_names = sqlx::query_scalar::<_, String>(
            "SELECT EVENT_NAME FROM INFORMATION_SCHEMA.EVENTS WHERE EVENT_SCHEMA = ? ORDER BY EVENT_NAME",
        )
        .bind(&active_db)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        for ename in event_names {
            let show_sql = format!(
                "SHOW CREATE EVENT {}.{}",
                quote_ident(self.engine, &active_db),
                quote_ident(self.engine, &ename)
            );
            if let Ok(row) = sqlx::query(&show_sql).fetch_one(&self.pool).await {
                if let Some(def) = col_opt_str(&row, "Create Event") {
                    events.push(EventDef {
                        schema: active_db.clone(),
                        name: ename,
                        definition_sql: strip_mysql_definer(&def),
                    });
                }
            }
        }

        Ok(NormalizedSchema {
            connection_id: connection_id.to_string(),
            engine: self.engine,
            server_version,
            database_name: active_db.clone(),
            available_databases,
            default_charset,
            default_collation,
            namespaces: vec![SchemaNamespace {
                name: active_db,
                tables,
                sequences,
                views,
                routines,
                triggers,
                events,
            }],
        })
    }

    async fn execute_query(
        &self,
        sql: &str,
        max_rows: usize,
    ) -> Result<DriverQueryOutput, AppError> {
        let mut columns: Vec<QueryColumnMeta> = Vec::new();
        let mut rows: Vec<CanonicalRow> = Vec::new();
        let mut rows_affected: u64 = 0;
        let mut truncated = false;

        let mut stream = sqlx::raw_sql(sql).fetch_many(&self.pool);
        while let Some(item) = stream.next().await {
            match item.map_err(|e| AppError::Driver(format!("MySQL/MariaDB query failed: {e}")))? {
                Either::Left(done) => {
                    rows_affected = rows_affected.saturating_add(done.rows_affected());
                }
                Either::Right(row) => {
                    if columns.is_empty() {
                        columns = row
                            .columns()
                            .iter()
                            .map(|c| QueryColumnMeta {
                                name: c.name().to_string(),
                                type_name: c.type_info().name().to_string(),
                            })
                            .collect();
                    }
                    if max_rows > 0 && rows.len() >= max_rows {
                        truncated = true;
                        break;
                    }
                    rows.push(decode_mysql_row(&row));
                }
            }
        }

        Ok(DriverQueryOutput {
            columns,
            rows,
            rows_affected,
            truncated,
        })
    }

    async fn execute_ddl(&self, sql: &str) -> Result<(), AppError> {
        if sql.trim().is_empty() {
            return Ok(());
        }
        sqlx::raw_sql(sql).execute(&self.pool).await.map_err(|e| {
            let preview: String = sql.chars().take(400).collect();
            tracing::error!(error = %e, sql = %sql, "MySQL DDL execution failed");
            AppError::Driver(format!("MySQL DDL execution failed: {e} (SQL: {preview})"))
        })?;
        Ok(())
    }

    async fn execute_ddl_no_fk(&self, sql: &str) -> Result<(), AppError> {
        run_mysql_ddl_no_fk(&self.pool, sql).await
    }

    async fn count_rows(
        &self,
        schema: Option<&str>,
        table: &str,
        where_clause: Option<&str>,
    ) -> Result<i64, AppError> {
        let q_table = quote_qualified(self.engine, schema, table);
        let mut sql = format!("SELECT COUNT(*) FROM {q_table}");
        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" WHERE ({w})"));
        }
        sqlx::query_scalar::<_, i64>(&sql)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("MySQL count_rows failed: {e}")))
    }

    async fn read_table_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        pk_columns: &[String],
        last_pk_values: Option<&[CanonicalValue]>,
        where_clause: Option<&str>,
        batch_size: usize,
    ) -> Result<Vec<Vec<CanonicalValue>>, AppError> {
        if columns.is_empty() {
            return Ok(Vec::new());
        }
        let col_list = columns
            .iter()
            .map(|c| quote_ident(self.engine, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_qualified(self.engine, schema, table);

        let mut qb =
            sqlx::QueryBuilder::<sqlx::MySql>::new(format!("SELECT {col_list} FROM {q_table}"));

        let mut has_where = false;
        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            qb.push(" WHERE (");
            qb.push(w);
            qb.push(")");
            has_where = true;
        }

        if !pk_columns.is_empty() {
            if let Some(last_vals) = last_pk_values {
                if last_vals.len() == pk_columns.len() {
                    qb.push(if has_where { " AND (" } else { " WHERE (" });
                    for i in 0..pk_columns.len() {
                        if i > 0 {
                            qb.push(" OR ");
                        }
                        qb.push("(");
                        for j in 0..i {
                            qb.push(quote_ident(self.engine, &pk_columns[j]));
                            qb.push(" = ");
                            push_bind_mysql(&mut qb, &last_vals[j]);
                            qb.push(" AND ");
                        }
                        qb.push(quote_ident(self.engine, &pk_columns[i]));
                        qb.push(" > ");
                        push_bind_mysql(&mut qb, &last_vals[i]);
                        qb.push(")");
                    }
                    qb.push(")");
                }
            }
            let order_list = pk_columns
                .iter()
                .map(|c| format!("{} ASC", quote_ident(self.engine, c)))
                .collect::<Vec<_>>()
                .join(", ");
            qb.push(" ORDER BY ");
            qb.push(order_list);
            qb.push(" LIMIT ");
            qb.push_bind(batch_size.max(1) as i64);
        }

        let sql_preview: String = qb.sql().chars().take(600).collect();
        let rows = qb.build().fetch_all(&self.pool).await.map_err(|e| {
            tracing::error!(error = %e, sql = %sql_preview, "MySQL read_table_batch failed");
            AppError::Driver(format!(
                "MySQL read_table_batch failed: {e} (SQL: {sql_preview})"
            ))
        })?;

        Ok(rows
            .into_iter()
            .map(|r| decode_mysql_row(&r).values)
            .collect())
    }

    async fn read_updated_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        pk_columns: &[String],
        last_pk_values: Option<&[CanonicalValue]>,
        max_pk_values: &[CanonicalValue],
        updated_at_column: Option<&str>,
        updated_since: Option<&str>,
        where_clause: Option<&str>,
        batch_size: usize,
    ) -> Result<Vec<Vec<CanonicalValue>>, AppError> {
        if columns.is_empty() || pk_columns.is_empty() || max_pk_values.len() != pk_columns.len() {
            return Ok(Vec::new());
        }
        let col_list = columns
            .iter()
            .map(|c| quote_ident(self.engine, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_qualified(self.engine, schema, table);

        let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(format!(
            "SELECT {col_list} FROM {q_table} WHERE ("
        ));
        for i in 0..pk_columns.len() {
            if i > 0 {
                qb.push(" OR ");
            }
            qb.push("(");
            for j in 0..i {
                qb.push(quote_ident(self.engine, &pk_columns[j]));
                qb.push(" = ");
                push_bind_mysql(&mut qb, &max_pk_values[j]);
                qb.push(" AND ");
            }
            qb.push(quote_ident(self.engine, &pk_columns[i]));
            qb.push(if i + 1 == pk_columns.len() {
                " <= "
            } else {
                " < "
            });
            push_bind_mysql(&mut qb, &max_pk_values[i]);
            qb.push(")");
        }
        qb.push(")");

        if let Some(last_vals) = last_pk_values {
            if last_vals.len() == pk_columns.len() {
                qb.push(" AND (");
                for i in 0..pk_columns.len() {
                    if i > 0 {
                        qb.push(" OR ");
                    }
                    qb.push("(");
                    for j in 0..i {
                        qb.push(quote_ident(self.engine, &pk_columns[j]));
                        qb.push(" = ");
                        push_bind_mysql(&mut qb, &last_vals[j]);
                        qb.push(" AND ");
                    }
                    qb.push(quote_ident(self.engine, &pk_columns[i]));
                    qb.push(" > ");
                    push_bind_mysql(&mut qb, &last_vals[i]);
                    qb.push(")");
                }
                qb.push(")");
            }
        }

        if let (Some(u_col), Some(u_since)) = (
            updated_at_column.map(str::trim).filter(|s| !s.is_empty()),
            updated_since.map(str::trim).filter(|s| !s.is_empty()),
        ) {
            qb.push(" AND ");
            qb.push(quote_ident(self.engine, u_col));
            qb.push(" >= ");
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(u_since) {
                qb.push_bind(dt.with_timezone(&Utc));
            } else {
                qb.push_bind(u_since);
            }
        }

        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            qb.push(" AND (");
            qb.push(w);
            qb.push(")");
        }

        let order_list = pk_columns
            .iter()
            .map(|c| format!("{} ASC", quote_ident(self.engine, c)))
            .collect::<Vec<_>>()
            .join(", ");
        qb.push(" ORDER BY ");
        qb.push(order_list);
        qb.push(" LIMIT ");
        qb.push_bind(batch_size.max(1) as i64);

        let sql_preview: String = qb.sql().chars().take(600).collect();
        let rows = qb.build().fetch_all(&self.pool).await.map_err(|e| {
            tracing::error!(error = %e, sql = %sql_preview, "MySQL read_updated_batch failed");
            AppError::Driver(format!(
                "MySQL read_updated_batch failed: {e} (SQL: {sql_preview})"
            ))
        })?;

        Ok(rows
            .into_iter()
            .map(|r| decode_mysql_row(&r).values)
            .collect())
    }

    async fn begin_write_session(
        &self,
        options: &TransferOptions,
    ) -> Result<Box<dyn WriteSession>, AppError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL acquire write conn failed: {e}")))?;

        if options.disable_foreign_keys {
            conn.execute("SET FOREIGN_KEY_CHECKS = 0")
                .await
                .map_err(|e| AppError::Driver(format!("MySQL disable FK failed: {e}")))?;
        }

        Ok(Box::new(MysqlWriteSession {
            conn,
            engine: self.engine,
            use_transaction: options.use_transaction,
            disable_foreign_keys: options.disable_foreign_keys,
            in_tx: false,
        }))
    }

    async fn bulk_insert_batch(
        &self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        ignore_conflicts: bool,
    ) -> Result<u64, AppError> {
        if rows.is_empty() || columns.is_empty() {
            return Ok(0);
        }
        let q_table = quote_qualified(self.engine, schema, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(self.engine, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = if ignore_conflicts {
            format!("INSERT IGNORE INTO {q_table} ({col_list}) VALUES ")
        } else {
            format!("INSERT INTO {q_table} ({col_list}) VALUES ")
        };
        let max_rows_per_stmt = (30_000 / columns.len().max(1)).clamp(1, 1000);

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL begin tx failed: {e}")))?;

        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_mysql(&mut qb, val);
                }
                qb.push(")");
            }
            let done =
                qb.build().execute(&mut *tx).await.map_err(|e| {
                    AppError::Driver(format!("MySQL bulk_insert_batch failed: {e}"))
                })?;
            total = total.saturating_add(done.rows_affected());
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL commit tx failed: {e}")))?;
        Ok(total)
    }

    async fn sync_sequences(
        &self,
        schema: Option<&str>,
        table: &str,
        pk_col: Option<&str>,
    ) -> Result<(), AppError> {
        let Some(pk) = pk_col else {
            return Ok(());
        };
        let q_table = quote_qualified(self.engine, schema, table);
        let q_pk = quote_ident(self.engine, pk);
        let next_sql = format!("SELECT COALESCE(MAX({q_pk}), 0) + 1 FROM {q_table}");
        if let Ok(next_val) = sqlx::query_scalar::<_, i64>(&next_sql)
            .fetch_one(&self.pool)
            .await
        {
            let alter = format!("ALTER TABLE {q_table} AUTO_INCREMENT = {}", next_val.max(1));
            let _ = sqlx::query(&alter).execute(&self.pool).await;
        }
        Ok(())
    }

    async fn set_auto_increment(
        &self,
        schema: Option<&str>,
        table: &str,
        _column: Option<&str>,
        next_value: i64,
    ) -> Result<(), AppError> {
        if next_value < 1 {
            return Err(AppError::Validation(
                "Next auto-increment value must be >= 1.".to_string(),
            ));
        }
        let q_table = quote_qualified(self.engine, schema, table);
        let alter = format!("ALTER TABLE {q_table} AUTO_INCREMENT = {next_value}");
        sqlx::query(&alter).execute(&self.pool).await.map_err(|e| {
            AppError::Driver(format!("MySQL ALTER TABLE AUTO_INCREMENT failed: {e}"))
        })?;
        Ok(())
    }

    async fn truncate_all_tables(&self, schema: &NormalizedSchema) -> Result<usize, AppError> {
        let targets: Vec<String> = schema
            .namespaces
            .iter()
            .flat_map(|ns| {
                ns.tables
                    .iter()
                    .map(|t| quote_qualified(self.engine, Some(&ns.name), &t.name))
            })
            .collect();
        if targets.is_empty() {
            return Ok(0);
        }

        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL pool acquire failed: {e}")))?;

        conn.execute("SET FOREIGN_KEY_CHECKS = 0")
            .await
            .map_err(|e| AppError::Driver(format!("Failed to disable FOREIGN_KEY_CHECKS: {e}")))?;

        let mut err: Option<AppError> = None;
        for q_table in &targets {
            if let Err(e) = conn
                .execute(format!("TRUNCATE TABLE {q_table}").as_str())
                .await
            {
                err = Some(AppError::Driver(format!(
                    "TRUNCATE TABLE {q_table} failed: {e}"
                )));
                break;
            }
        }

        let _ = conn.execute("SET FOREIGN_KEY_CHECKS = 1").await;
        if let Some(e) = err {
            return Err(e);
        }
        Ok(targets.len())
    }

    async fn empty_database(&self, schema: &NormalizedSchema) -> Result<usize, AppError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL pool acquire failed: {e}")))?;

        conn.execute("SET FOREIGN_KEY_CHECKS = 0")
            .await
            .map_err(|e| AppError::Driver(format!("Failed to disable FOREIGN_KEY_CHECKS: {e}")))?;

        let mut dropped = 0usize;
        let mut err: Option<AppError> = None;

        'outer: for ns in &schema.namespaces {
            for ev in &ns.events {
                let q = quote_qualified(self.engine, Some(&ns.name), &ev.name);
                if let Err(e) = conn
                    .execute(format!("DROP EVENT IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP EVENT {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
            for tr in &ns.triggers {
                let q = quote_qualified(self.engine, Some(&ns.name), &tr.name);
                if let Err(e) = conn
                    .execute(format!("DROP TRIGGER IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP TRIGGER {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
            for routine in &ns.routines {
                let q = quote_qualified(self.engine, Some(&ns.name), &routine.name);
                let kind = if routine.routine_type.eq_ignore_ascii_case("procedure") {
                    "PROCEDURE"
                } else {
                    "FUNCTION"
                };
                if let Err(e) = conn
                    .execute(format!("DROP {kind} IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP {kind} {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
            for view in &ns.views {
                let q = quote_qualified(self.engine, Some(&ns.name), &view.name);
                if let Err(e) = conn
                    .execute(format!("DROP VIEW IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP VIEW {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
            for table in &ns.tables {
                let q = quote_qualified(self.engine, Some(&ns.name), &table.name);
                if let Err(e) = conn
                    .execute(format!("DROP TABLE IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP TABLE {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
        }

        let _ = conn.execute("SET FOREIGN_KEY_CHECKS = 1").await;
        if let Some(e) = err {
            return Err(e);
        }
        Ok(dropped)
    }

    async fn collect_analysis_telemetry(
        &self,
        schema: &NormalizedSchema,
    ) -> Result<AnalysisTelemetry, AppError> {
        let mut telemetry = AnalysisTelemetry::default();
        let db_name = if !schema.database_name.is_empty() {
            schema.database_name.clone()
        } else {
            self.database_name.clone()
        };

        let table_rows = sqlx::query(
            "SELECT
                TABLE_SCHEMA,
                TABLE_NAME,
                CAST(COALESCE(DATA_LENGTH, 0) AS SIGNED) AS data_bytes,
                CAST(COALESCE(INDEX_LENGTH, 0) AS SIGNED) AS index_bytes,
                CAST(COALESCE(DATA_FREE, 0) AS SIGNED) AS data_free,
                CAST(COALESCE(TABLE_ROWS, 0) AS SIGNED) AS table_rows,
                DATE_FORMAT(UPDATE_TIME, '%Y-%m-%dT%H:%i:%sZ') AS update_time
             FROM INFORMATION_SCHEMA.TABLES
             WHERE TABLE_SCHEMA = ? AND TABLE_TYPE = 'BASE TABLE'",
        )
        .bind(&db_name)
        .fetch_all(&self.pool)
        .await;

        match table_rows {
            Ok(rows) => {
                for r in rows {
                    let data_b = r.try_get::<Option<i64>, _>("data_bytes").ok().flatten();
                    let idx_b = r.try_get::<Option<i64>, _>("index_bytes").ok().flatten();
                    let total_b = match (data_b, idx_b) {
                        (Some(d), Some(i)) => Some(d + i),
                        (Some(d), None) => Some(d),
                        (None, Some(i)) => Some(i),
                        (None, None) => None,
                    };
                    telemetry.tables.push(TableTelemetry {
                        schema: col_opt_str(&r, "TABLE_SCHEMA").unwrap_or_else(|| db_name.clone()),
                        table: col_opt_str(&r, "TABLE_NAME").unwrap_or_default(),
                        data_bytes: data_b,
                        index_bytes: idx_b,
                        total_bytes: total_b,
                        dead_tuples_or_free_bytes: r
                            .try_get::<Option<i64>, _>("data_free")
                            .ok()
                            .flatten(),
                        live_tuples_or_rows: r
                            .try_get::<Option<i64>, _>("table_rows")
                            .ok()
                            .flatten(),
                        seq_scans: None,
                        idx_scans: None,
                        last_analyzed_at: col_opt_str(&r, "update_time"),
                        last_vacuumed_at: None,
                    });
                }
            }
            Err(e) => {
                telemetry.notices.push(CapabilityNotice {
                    capability: "information_schema_tables".into(),
                    available: false,
                    message: format!("INFORMATION_SCHEMA.TABLES query failed: {e}"),
                });
            }
        }

        let perf_rows = sqlx::query(
            "SELECT
                OBJECT_SCHEMA,
                OBJECT_NAME,
                INDEX_NAME,
                CAST(COUNT_STAR AS SIGNED) AS scans
             FROM performance_schema.table_io_waits_summary_by_index_usage
             WHERE OBJECT_SCHEMA = ? AND INDEX_NAME IS NOT NULL",
        )
        .bind(&db_name)
        .fetch_all(&self.pool)
        .await;

        match perf_rows {
            Ok(rows) => {
                for r in rows {
                    telemetry.indexes.push(IndexTelemetry {
                        schema: col_opt_str(&r, "OBJECT_SCHEMA").unwrap_or_else(|| db_name.clone()),
                        table: col_opt_str(&r, "OBJECT_NAME").unwrap_or_default(),
                        index_name: col_opt_str(&r, "INDEX_NAME").unwrap_or_default(),
                        scans: r.try_get::<Option<i64>, _>("scans").ok().flatten(),
                        size_bytes: None,
                    });
                }
                telemetry.notices.push(CapabilityNotice {
                    capability: "performance_schema".into(),
                    available: true,
                    message: "performance_schema index usage statistics collected.".into(),
                });
            }
            Err(_) => {
                telemetry.notices.push(CapabilityNotice {
                    capability: "performance_schema".into(),
                    available: false,
                    message: "performance_schema index usage unavailable or restricted; unused-index scan skipped.".into(),
                });
            }
        }

        Ok(telemetry)
    }

    async fn execute_explain_rolled_back(
        &self,
        explain_sql: &str,
    ) -> Result<DriverQueryOutput, AppError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("MySQL acquire failed: {e}")))?;

        conn.execute("START TRANSACTION")
            .await
            .map_err(|e| AppError::Driver(format!("MySQL START TRANSACTION failed: {e}")))?;

        let fetch_res = sqlx::query(explain_sql).fetch_all(&mut *conn).await;
        let _ = conn.execute("ROLLBACK").await;

        let mysql_rows =
            fetch_res.map_err(|e| AppError::Driver(format!("MySQL EXPLAIN failed: {e}")))?;

        let columns = mysql_rows
            .first()
            .map(|r| {
                r.columns()
                    .iter()
                    .map(|c| QueryColumnMeta {
                        name: c.name().to_string(),
                        type_name: c.type_info().name().to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let rows = mysql_rows.iter().map(decode_mysql_row).collect();
        Ok(DriverQueryOutput {
            columns,
            rows,
            rows_affected: 0,
            truncated: false,
        })
    }
}

struct MysqlWriteSession {
    conn: PoolConnection<MySql>,
    engine: EngineKind,
    use_transaction: bool,
    disable_foreign_keys: bool,
    in_tx: bool,
}

#[async_trait]
impl WriteSession for MysqlWriteSession {
    async fn begin_tx(&mut self) -> Result<(), AppError> {
        if self.use_transaction && !self.in_tx {
            self.conn
                .execute("START TRANSACTION")
                .await
                .map_err(|e| AppError::Driver(format!("MySQL START TRANSACTION failed: {e}")))?;
            self.in_tx = true;
        }
        Ok(())
    }

    async fn insert_batch(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        mode: InsertMode<'_>,
    ) -> Result<u64, AppError> {
        if rows.is_empty() || columns.is_empty() {
            return Ok(0);
        }
        let q_table = quote_qualified(self.engine, schema, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(self.engine, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = match &mode {
            InsertMode::IgnoreConflicts => {
                format!("INSERT IGNORE INTO {q_table} ({col_list}) VALUES ")
            }
            InsertMode::Insert | InsertMode::Upsert { .. } => {
                format!("INSERT INTO {q_table} ({col_list}) VALUES ")
            }
        };

        let upsert_suffix = match &mode {
            InsertMode::Upsert { pk_columns } => {
                let updates: Vec<String> = columns
                    .iter()
                    .filter(|c| !pk_columns.contains(c))
                    .map(|c| {
                        let qc = quote_ident(self.engine, c);
                        format!("{qc} = VALUES({qc})")
                    })
                    .collect();
                if updates.is_empty() {
                    if let Some(first) = columns.first() {
                        let qf = quote_ident(self.engine, first);
                        format!(" ON DUPLICATE KEY UPDATE {qf} = {qf}")
                    } else {
                        String::new()
                    }
                } else {
                    format!(" ON DUPLICATE KEY UPDATE {}", updates.join(", "))
                }
            }
            _ => String::new(),
        };

        let max_rows_per_stmt = (30_000 / columns.len().max(1)).clamp(1, 1000);
        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_mysql(&mut qb, val);
                }
                qb.push(")");
            }
            if !upsert_suffix.is_empty() {
                qb.push(&upsert_suffix);
            }
            let sql_preview: String = qb.sql().chars().take(600).collect();
            let done = qb.build().execute(&mut *self.conn).await.map_err(|e| {
                tracing::error!(error = %e, sql = %sql_preview, "MySQL session insert failed");
                AppError::Driver(format!(
                    "MySQL session insert failed: {e} (SQL: {sql_preview})"
                ))
            })?;
            total = total.saturating_add(done.rows_affected());
        }
        Ok(total)
    }

    async fn commit(&mut self) -> Result<(), AppError> {
        if self.in_tx {
            self.conn
                .execute("COMMIT")
                .await
                .map_err(|e| AppError::Driver(format!("MySQL COMMIT failed: {e}")))?;
            self.in_tx = false;
        }
        Ok(())
    }

    async fn rollback(&mut self) -> Result<(), AppError> {
        if self.in_tx {
            let _ = self.conn.execute("ROLLBACK").await;
            self.in_tx = false;
        }
        Ok(())
    }

    async fn finish(mut self: Box<Self>) -> Result<(), AppError> {
        if self.in_tx {
            self.commit().await?;
        }
        if self.disable_foreign_keys {
            let _ = self.conn.execute("SET FOREIGN_KEY_CHECKS = 1").await;
        }
        Ok(())
    }
}

fn push_bind_mysql<'a>(qb: &mut sqlx::QueryBuilder<'a, sqlx::MySql>, val: &'a CanonicalValue) {
    match val {
        CanonicalValue::Null => {
            qb.push("NULL");
        }
        CanonicalValue::Bool(b) => {
            qb.push_bind(*b);
        }
        CanonicalValue::I64(n) => {
            qb.push_bind(*n);
        }
        CanonicalValue::U64(n) => {
            qb.push_bind(*n);
        }
        CanonicalValue::F64(f) => {
            qb.push_bind(*f);
        }
        CanonicalValue::Decimal(d) => {
            if let Ok(dec) = d.parse::<Decimal>() {
                qb.push_bind(dec);
            } else {
                qb.push_bind(d.as_str());
            }
        }
        CanonicalValue::String(s) => {
            qb.push_bind(s.as_str());
        }
        CanonicalValue::Bytes(b) => {
            qb.push_bind(b.as_slice());
        }
        CanonicalValue::Date(d) => {
            qb.push_bind(*d);
        }
        CanonicalValue::Time(t) => {
            qb.push_bind(*t);
        }
        CanonicalValue::DateTime(dt) => {
            qb.push_bind(*dt);
        }
        CanonicalValue::DateTimeUtc(dt) => {
            qb.push_bind(*dt);
        }
        CanonicalValue::Uuid(u) => {
            qb.push_bind(u.to_string());
        }
        CanonicalValue::Json(v) => {
            qb.push_bind(v.to_string());
        }
    }
}

fn decode_mysql_row(row: &MySqlRow) -> CanonicalRow {
    let mut values = Vec::with_capacity(row.columns().len());
    for (idx, col) in row.columns().iter().enumerate() {
        let is_null = row.try_get_raw(idx).map(|r| r.is_null()).unwrap_or(true);
        if is_null {
            values.push(CanonicalValue::Null);
            continue;
        }
        let type_name = col.type_info().name();
        let val = match type_name {
            "BOOLEAN" => row
                .try_get::<bool, _>(idx)
                .map(CanonicalValue::Bool)
                .unwrap_or(CanonicalValue::Null),
            "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => row
                .try_get::<i64, _>(idx)
                .map(CanonicalValue::I64)
                .unwrap_or(CanonicalValue::Null),
            "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
            | "BIGINT UNSIGNED" => row
                .try_get::<u64, _>(idx)
                .map(CanonicalValue::U64)
                .unwrap_or(CanonicalValue::Null),
            "FLOAT" => row
                .try_get::<f32, _>(idx)
                .map(|v| CanonicalValue::F64(v as f64))
                .unwrap_or(CanonicalValue::Null),
            "DOUBLE" => row
                .try_get::<f64, _>(idx)
                .map(CanonicalValue::F64)
                .unwrap_or(CanonicalValue::Null),
            "DECIMAL" | "NEWDECIMAL" => row
                .try_get::<Decimal, _>(idx)
                .map(|d| CanonicalValue::Decimal(d.normalize().to_string()))
                .unwrap_or_else(|_| {
                    row.try_get::<String, _>(idx)
                        .map(CanonicalValue::Decimal)
                        .unwrap_or(CanonicalValue::Null)
                }),
            "DATE" => row
                .try_get::<NaiveDate, _>(idx)
                .map(CanonicalValue::Date)
                .or_else(|_| row.try_get::<String, _>(idx).map(CanonicalValue::String))
                .unwrap_or(CanonicalValue::Null),
            "TIME" => row
                .try_get::<NaiveTime, _>(idx)
                .map(CanonicalValue::Time)
                .or_else(|_| row.try_get::<String, _>(idx).map(CanonicalValue::String))
                .unwrap_or(CanonicalValue::Null),
            "DATETIME" => row
                .try_get::<NaiveDateTime, _>(idx)
                .map(CanonicalValue::DateTime)
                .or_else(|_| row.try_get::<String, _>(idx).map(CanonicalValue::String))
                .unwrap_or(CanonicalValue::Null),
            "TIMESTAMP" => row
                .try_get::<DateTime<Utc>, _>(idx)
                .map(CanonicalValue::DateTimeUtc)
                .or_else(|_| row.try_get::<String, _>(idx).map(CanonicalValue::String))
                .unwrap_or(CanonicalValue::Null),
            "JSON" => row
                .try_get::<serde_json::Value, _>(idx)
                .map(CanonicalValue::Json)
                .unwrap_or(CanonicalValue::Null),
            "BINARY" | "VARBINARY" | "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" => row
                .try_get::<Vec<u8>, _>(idx)
                .map(CanonicalValue::Bytes)
                .unwrap_or(CanonicalValue::Null),
            _ => row
                .try_get::<String, _>(idx)
                .map(CanonicalValue::String)
                .or_else(|_| row.try_get::<Vec<u8>, _>(idx).map(CanonicalValue::Bytes))
                .unwrap_or(CanonicalValue::Null),
        };
        values.push(val);
    }
    CanonicalRow { values }
}

async fn run_mysql_ddl_no_fk(pool: &sqlx::MySqlPool, sql: &str) -> Result<(), AppError> {
    if sql.trim().is_empty() {
        return Ok(());
    }
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::Driver(format!("Failed to acquire MySQL connection: {e}")))?;
    conn.execute("SET FOREIGN_KEY_CHECKS = 0")
        .await
        .map_err(|e| AppError::Driver(format!("Failed to disable FOREIGN_KEY_CHECKS: {e}")))?;
    let res = conn.execute(sql).await;
    let _ = conn.execute("SET FOREIGN_KEY_CHECKS = 1").await;
    res.map_err(|e| {
        let preview: String = sql.chars().take(400).collect();
        tracing::error!(error = %e, sql = %sql, "MySQL DDL execution failed");
        AppError::Driver(format!("MySQL DDL execution failed: {e} (SQL: {preview})"))
    })?;
    Ok(())
}
