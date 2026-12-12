use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use futures::StreamExt;
use sqlx::{
    pool::PoolConnection,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow},
    Column, Either, Executor, Row, Sqlite, SqlitePool, TypeInfo, ValueRef,
};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::{
            EngineKind, ForeignKeyDef, IndexDef, NormalizedColumn, NormalizedSchema,
            NormalizedTable, PrimaryKeyDef, SchemaNamespace, TriggerDef, ViewDef,
        },
        value::{CanonicalRow, CanonicalValue},
    },
    db::repo_connections::ResolvedConnection,
    error::AppError,
    security::request_guard::SqlitePathPolicy,
};

use super::{
    AnalysisTelemetry, CapabilityNotice, DatabaseDriver, DriverQueryOutput, InsertMode,
    QueryColumnMeta, TableTelemetry, TransferOptions, WriteSession,
};

pub struct SqliteDriver {
    pool: SqlitePool,
    db_path: String,
}

impl SqliteDriver {
    pub async fn connect(
        conn: &ResolvedConnection,
        sqlite_policy: &SqlitePathPolicy,
    ) -> Result<Self, AppError> {
        let raw_path = conn
            .sqlite_path
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::Validation("SQLite connection missing sqlite_path".into()))?;

        let canonical_path = sqlite_policy.validate(&raw_path)?;
        let path_str = canonical_path.to_string_lossy().to_string();

        let opts = SqliteConnectOptions::new()
            .filename(&canonical_path)
            .read_only(conn.is_read_only)
            .create_if_missing(false);

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite open error for '{raw_path}': {e}")))?;

        Ok(Self {
            pool,
            db_path: path_str,
        })
    }
}

#[async_trait]
impl DatabaseDriver for SqliteDriver {
    async fn ping(&self) -> Result<String, AppError> {
        let version: String = sqlx::query_scalar("SELECT sqlite_version()")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite ping failed: {e}")))?;
        Ok(format!("SQLite {version}"))
    }

    async fn introspect_schema(&self, connection_id: &str) -> Result<NormalizedSchema, AppError> {
        let server_version = self.ping().await?;

        let table_names: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master
             WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("SQLite table list failed: {e}")))?;

        let mut sqlite_seq_map: HashMap<String, i64> = HashMap::new();
        if let Ok(seq_rows) = sqlx::query("SELECT name, seq FROM sqlite_sequence")
            .fetch_all(&self.pool)
            .await
        {
            for r in seq_rows {
                let tname: String = r.get("name");
                let seq: i64 = r.get("seq");
                sqlite_seq_map.insert(tname, seq + 1);
            }
        }

        let mut tables = Vec::with_capacity(table_names.len());
        for table_name in table_names {
            let quoted = quote_ident(EngineKind::Sqlite, &table_name);

            // Columns + PK
            let pragma_cols = format!("PRAGMA table_info({quoted})");
            let col_rows = sqlx::query(&pragma_cols)
                .fetch_all(&self.pool)
                .await
                .map_err(|e| AppError::Driver(format!("SQLite PRAGMA table_info failed: {e}")))?;

            let mut columns = Vec::new();
            let mut pk_cols: Vec<(i32, String)> = Vec::new();

            for (i, row) in col_rows.iter().enumerate() {
                let col_name: String = row.get("name");
                let raw_type: String = row.get("type");
                let notnull: i32 = row.get("notnull");
                let dflt: Option<String> = row.get("dflt_value");
                let pk_pos: i32 = row.get("pk");
                if pk_pos > 0 {
                    pk_cols.push((pk_pos, col_name.clone()));
                }

                columns.push(NormalizedColumn {
                    name: col_name,
                    ordinal_position: (i + 1) as i32,
                    native_type: raw_type.clone(),
                    data_type_family: raw_type.to_ascii_lowercase(),
                    is_nullable: notnull == 0 && pk_pos == 0,
                    is_unsigned: false,
                    is_auto_increment: pk_pos == 1 && raw_type.eq_ignore_ascii_case("INTEGER"),
                    max_length: None,
                    numeric_precision: None,
                    numeric_scale: None,
                    charset: Some("UTF-8".to_string()),
                    collation: None,
                    default_expr: dflt,
                });
            }

            pk_cols.sort_by_key(|(pos, _)| *pos);
            let primary_key = if pk_cols.is_empty() {
                None
            } else {
                Some(PrimaryKeyDef {
                    name: None,
                    columns: pk_cols.into_iter().map(|(_, c)| c).collect(),
                })
            };

            // Indexes
            let pragma_idx_list = format!("PRAGMA index_list({quoted})");
            let idx_list_rows = sqlx::query(&pragma_idx_list)
                .fetch_all(&self.pool)
                .await
                .unwrap_or_default();

            let mut indexes = Vec::new();
            for irow in idx_list_rows {
                let idx_name: String = irow.get("name");
                let is_unique: i32 = irow.get("unique");
                let origin: String = irow.get("origin");
                let pragma_idx_info = format!(
                    "PRAGMA index_info({})",
                    quote_ident(EngineKind::Sqlite, &idx_name)
                );
                let info_rows = sqlx::query(&pragma_idx_info)
                    .fetch_all(&self.pool)
                    .await
                    .unwrap_or_default();
                let cols: Vec<String> = info_rows
                    .into_iter()
                    .filter_map(|r| r.try_get::<String, _>("name").ok())
                    .collect();

                indexes.push(IndexDef {
                    name: idx_name,
                    columns: cols,
                    is_unique: is_unique != 0,
                    is_primary: origin == "pk",
                    index_type: Some("BTREE".to_string()),
                });
            }

            // Foreign keys
            let pragma_fk = format!("PRAGMA foreign_key_list({quoted})");
            let fk_rows = sqlx::query(&pragma_fk)
                .fetch_all(&self.pool)
                .await
                .unwrap_or_default();

            let mut fk_grouped: BTreeMap<i32, ForeignKeyDef> = BTreeMap::new();
            for frow in fk_rows {
                let fk_id: i32 = frow.get("id");
                let ref_table: String = frow.get("table");
                let from_col: String = frow.get("from");
                let to_col: String = frow.get("to");
                let on_update: String = frow.get("on_update");
                let on_delete: String = frow.get("on_delete");

                let entry = fk_grouped.entry(fk_id).or_insert_with(|| ForeignKeyDef {
                    name: format!("fk_{table_name}_{fk_id}"),
                    columns: Vec::new(),
                    referenced_schema: "main".to_string(),
                    referenced_table: ref_table,
                    referenced_columns: Vec::new(),
                    on_delete: Some(on_delete),
                    on_update: Some(on_update),
                });
                entry.columns.push(from_col);
                entry.referenced_columns.push(to_col);
            }

            let size_bytes: Option<i64> = sqlx::query_scalar(
                "SELECT CAST(SUM(pgsize) AS INTEGER) FROM dbstat WHERE name = ?",
            )
            .bind(&table_name)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten();

            let stat1_row: Option<String> = sqlx::query_scalar(
                "SELECT stat FROM sqlite_stat1 WHERE tbl = ? LIMIT 1",
            )
            .bind(&table_name)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten();

            let row_count_estimate: Option<i64> = stat1_row
                .and_then(|s| s.split_whitespace().next().and_then(|n| n.parse::<i64>().ok()));

            let row_count_estimate = match row_count_estimate {
                Some(count) => Some(count),
                None => {
                    let count_sql = format!("SELECT COUNT(*) FROM {quoted}");
                    sqlx::query_scalar::<_, i64>(&count_sql)
                        .fetch_optional(&self.pool)
                        .await
                        .ok()
                        .flatten()
                }
            };

            let auto_increment_value = sqlite_seq_map.get(&table_name).copied();
            tables.push(NormalizedTable {
                schema: "main".to_string(),
                name: table_name,
                columns,
                primary_key,
                foreign_keys: fk_grouped.into_values().collect(),
                indexes,
                row_count_estimate,
                size_bytes,
                auto_increment_value,
                charset: Some("UTF-8".to_string()),
                collation: None,
            });
        }

        let view_rows = sqlx::query(
            "SELECT name, sql FROM sqlite_master WHERE type = 'view' AND sql IS NOT NULL ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        let views: Vec<ViewDef> = view_rows
            .into_iter()
            .filter_map(|r| {
                let name: String = r.try_get("name").ok()?;
                let sql: String = r.try_get("sql").ok()?;
                Some(ViewDef {
                    schema: "main".to_string(),
                    name,
                    definition_sql: sql,
                })
            })
            .collect();

        let trig_rows = sqlx::query(
            "SELECT name, tbl_name, sql FROM sqlite_master WHERE type = 'trigger' AND sql IS NOT NULL ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        let triggers: Vec<TriggerDef> = trig_rows
            .into_iter()
            .filter_map(|r| {
                let name: String = r.try_get("name").ok()?;
                let table_name: String = r.try_get("tbl_name").ok()?;
                let sql: String = r.try_get("sql").ok()?;
                Some(TriggerDef {
                    schema: "main".to_string(),
                    name,
                    table_name,
                    definition_sql: sql,
                })
            })
            .collect();

        Ok(NormalizedSchema {
            connection_id: connection_id.to_string(),
            engine: EngineKind::Sqlite,
            server_version,
            database_name: self.db_path.clone(),
            available_databases: vec![self.db_path.clone()],
            default_charset: Some("UTF-8".to_string()),
            default_collation: None,
            namespaces: vec![SchemaNamespace {
                name: "main".to_string(),
                tables,
                sequences: Vec::new(),
                views,
                routines: Vec::new(),
                triggers,
                events: Vec::new(),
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
            match item.map_err(|e| AppError::Driver(format!("SQLite query failed: {e}")))? {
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
                    rows.push(decode_sqlite_row(&row));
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
        sqlx::raw_sql(sql)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite DDL execution failed: {e}")))?;
        Ok(())
    }

    async fn execute_ddl_no_fk(&self, sql: &str) -> Result<(), AppError> {
        run_sqlite_ddl_no_fk(&self.pool, sql).await
    }

    async fn count_rows(
        &self,
        _schema: Option<&str>,
        table: &str,
        where_clause: Option<&str>,
    ) -> Result<i64, AppError> {
        let q_table = quote_ident(EngineKind::Sqlite, table);
        let mut sql = format!("SELECT COUNT(*) FROM {q_table}");
        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" WHERE ({w})"));
        }
        sqlx::query_scalar::<_, i64>(&sql)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite count_rows failed: {e}")))
    }

    async fn read_table_batch(
        &self,
        _schema: Option<&str>,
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
            .map(|c| quote_ident(EngineKind::Sqlite, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_ident(EngineKind::Sqlite, table);

        let mut qb =
            sqlx::QueryBuilder::<sqlx::Sqlite>::new(format!("SELECT {col_list} FROM {q_table}"));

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
                            qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[j]));
                            qb.push(" = ");
                            push_bind_sqlite(&mut qb, &last_vals[j]);
                            qb.push(" AND ");
                        }
                        qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[i]));
                        qb.push(" > ");
                        push_bind_sqlite(&mut qb, &last_vals[i]);
                        qb.push(")");
                    }
                    qb.push(")");
                }
            }
            let order_list = pk_columns
                .iter()
                .map(|c| format!("{} ASC", quote_ident(EngineKind::Sqlite, c)))
                .collect::<Vec<_>>()
                .join(", ");
            qb.push(" ORDER BY ");
            qb.push(order_list);
            qb.push(" LIMIT ");
            qb.push_bind(batch_size.max(1) as i64);
        }

        let rows = qb
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite read_table_batch failed: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| decode_sqlite_row(&r).values)
            .collect())
    }

    async fn read_updated_batch(
        &self,
        _schema: Option<&str>,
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
            .map(|c| quote_ident(EngineKind::Sqlite, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_ident(EngineKind::Sqlite, table);

        let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(format!(
            "SELECT {col_list} FROM {q_table} WHERE ("
        ));
        // pk <= max_pk_values
        for i in 0..pk_columns.len() {
            if i > 0 {
                qb.push(" OR ");
            }
            qb.push("(");
            for j in 0..i {
                qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[j]));
                qb.push(" = ");
                push_bind_sqlite(&mut qb, &max_pk_values[j]);
                qb.push(" AND ");
            }
            qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[i]));
            qb.push(if i + 1 == pk_columns.len() {
                " <= "
            } else {
                " < "
            });
            push_bind_sqlite(&mut qb, &max_pk_values[i]);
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
                        qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[j]));
                        qb.push(" = ");
                        push_bind_sqlite(&mut qb, &last_vals[j]);
                        qb.push(" AND ");
                    }
                    qb.push(quote_ident(EngineKind::Sqlite, &pk_columns[i]));
                    qb.push(" > ");
                    push_bind_sqlite(&mut qb, &last_vals[i]);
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
            qb.push(quote_ident(EngineKind::Sqlite, u_col));
            qb.push(" >= ");
            qb.push_bind(u_since);
        }

        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            qb.push(" AND (");
            qb.push(w);
            qb.push(")");
        }

        let order_list = pk_columns
            .iter()
            .map(|c| format!("{} ASC", quote_ident(EngineKind::Sqlite, c)))
            .collect::<Vec<_>>()
            .join(", ");
        qb.push(" ORDER BY ");
        qb.push(order_list);
        qb.push(" LIMIT ");
        qb.push_bind(batch_size.max(1) as i64);

        let rows = qb
            .build()
            .fetch_all(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite read_updated_batch failed: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| decode_sqlite_row(&r).values)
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
            .map_err(|e| AppError::Driver(format!("SQLite acquire write conn failed: {e}")))?;

        if options.disable_foreign_keys {
            sqlx::query("PRAGMA foreign_keys = OFF;")
                .execute(&mut *conn)
                .await
                .map_err(|e| AppError::Driver(format!("SQLite disable FK failed: {e}")))?;
        }

        Ok(Box::new(SqliteWriteSession {
            conn,
            use_transaction: options.use_transaction,
            disable_foreign_keys: options.disable_foreign_keys,
            in_tx: false,
        }))
    }

    async fn bulk_insert_batch(
        &self,
        _schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        ignore_conflicts: bool,
    ) -> Result<u64, AppError> {
        if rows.is_empty() || columns.is_empty() {
            return Ok(0);
        }
        let q_table = quote_qualified(EngineKind::Sqlite, None, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(EngineKind::Sqlite, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = if ignore_conflicts {
            format!("INSERT OR IGNORE INTO {q_table} ({col_list}) VALUES ")
        } else {
            format!("INSERT INTO {q_table} ({col_list}) VALUES ")
        };

        // SQLite max bind params is 32766 (or 999 on older builds); keep chunk safe
        let max_rows_per_stmt = (900 / columns.len().max(1)).clamp(1, 500);
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::Driver(format!("SQLite begin tx failed: {e}")))?;

        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_sqlite(&mut qb, val);
                }
                qb.push(")");
            }
            let done =
                qb.build().execute(&mut *tx).await.map_err(|e| {
                    AppError::Driver(format!("SQLite bulk_insert_batch failed: {e}"))
                })?;
            total = total.saturating_add(done.rows_affected());
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Driver(format!("SQLite commit tx failed: {e}")))?;
        Ok(total)
    }

    async fn sync_sequences(
        &self,
        _schema: Option<&str>,
        table: &str,
        pk_col: Option<&str>,
    ) -> Result<(), AppError> {
        let Some(pk) = pk_col else {
            return Ok(());
        };
        let q_table = quote_ident(EngineKind::Sqlite, table);
        let q_pk = quote_ident(EngineKind::Sqlite, pk);
        let sql = format!(
            "UPDATE sqlite_sequence SET seq = COALESCE((SELECT MAX({q_pk}) FROM {q_table}), 0) WHERE name = ?1"
        );
        let _ = sqlx::query(&sql).bind(table).execute(&self.pool).await;
        Ok(())
    }

    async fn set_auto_increment(
        &self,
        _schema: Option<&str>,
        table: &str,
        _column: Option<&str>,
        next_value: i64,
    ) -> Result<(), AppError> {
        if next_value < 1 {
            return Err(AppError::Validation(
                "Next auto-increment value must be >= 1.".to_string(),
            ));
        }
        let has_seq_table: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_sequence'",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("SQLite sqlite_sequence check failed: {e}")))?;

        if has_seq_table.is_none() {
            return Err(AppError::Validation(
                "This SQLite database has no AUTOINCREMENT tables (sqlite_sequence does not exist).".to_string(),
            ));
        }

        let seq_val = next_value - 1;
        let updated = sqlx::query("UPDATE sqlite_sequence SET seq = ?1 WHERE name = ?2")
            .bind(seq_val)
            .bind(table)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("SQLite sequence update failed: {e}")))?;

        if updated.rows_affected() == 0 {
            sqlx::query("INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)")
                .bind(table)
                .bind(seq_val)
                .execute(&self.pool)
                .await
                .map_err(|e| AppError::Driver(format!("SQLite sequence insert failed: {e}")))?;
        }
        Ok(())
    }

    async fn truncate_all_tables(&self, schema: &NormalizedSchema) -> Result<usize, AppError> {
        let targets: Vec<String> = schema
            .namespaces
            .iter()
            .flat_map(|ns| {
                ns.tables
                    .iter()
                    .map(|t| quote_ident(EngineKind::Sqlite, &t.name))
            })
            .collect();
        if targets.is_empty() {
            return Ok(0);
        }

        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| AppError::Driver(format!("SQLite pool acquire failed: {e}")))?;

        conn.execute("PRAGMA foreign_keys = OFF")
            .await
            .map_err(|e| AppError::Driver(format!("Failed to disable SQLite foreign_keys: {e}")))?;

        let mut err: Option<AppError> = None;
        for q_table in &targets {
            if let Err(e) = conn
                .execute(format!("DELETE FROM {q_table}").as_str())
                .await
            {
                err = Some(AppError::Driver(format!(
                    "DELETE FROM {q_table} failed: {e}"
                )));
                break;
            }
        }

        let _ = conn.execute("PRAGMA foreign_keys = ON").await;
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
            .map_err(|e| AppError::Driver(format!("SQLite pool acquire failed: {e}")))?;

        conn.execute("PRAGMA foreign_keys = OFF")
            .await
            .map_err(|e| AppError::Driver(format!("Failed to disable SQLite foreign_keys: {e}")))?;

        let mut dropped = 0usize;
        let mut err: Option<AppError> = None;

        'outer: for ns in &schema.namespaces {
            for tr in &ns.triggers {
                let q = quote_ident(EngineKind::Sqlite, &tr.name);
                if let Err(e) = conn
                    .execute(format!("DROP TRIGGER IF EXISTS {q}").as_str())
                    .await
                {
                    err = Some(AppError::Driver(format!("DROP TRIGGER {q} failed: {e}")));
                    break 'outer;
                }
                dropped += 1;
            }
            for view in &ns.views {
                let q = quote_ident(EngineKind::Sqlite, &view.name);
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
                let q = quote_ident(EngineKind::Sqlite, &table.name);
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

        let _ = conn.execute("PRAGMA foreign_keys = ON").await;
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

        let page_count: i64 = sqlx::query_scalar("PRAGMA page_count")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0);
        let page_size: i64 = sqlx::query_scalar("PRAGMA page_size")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(4096);
        let freelist_count: i64 = sqlx::query_scalar("PRAGMA freelist_count")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0);

        telemetry.database_total_bytes = Some(page_count.saturating_mul(page_size));
        telemetry.database_freelist_bytes = Some(freelist_count.saturating_mul(page_size));

        let stat1_exists: Option<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1'",
        )
        .fetch_optional(&self.pool)
        .await
        .unwrap_or(None);

        let mut analyzed_tables = std::collections::HashSet::new();
        if stat1_exists.is_some() {
            if let Ok(rows) = sqlx::query("SELECT DISTINCT tbl FROM sqlite_stat1")
                .fetch_all(&self.pool)
                .await
            {
                for r in rows {
                    if let Ok(t) = r.try_get::<String, _>(0) {
                        analyzed_tables.insert(t);
                    }
                }
            }
            telemetry.notices.push(CapabilityNotice {
                capability: "sqlite_stat1".into(),
                available: true,
                message: "SQLite planner statistics (sqlite_stat1) present.".into(),
            });
        } else {
            telemetry.notices.push(CapabilityNotice {
                capability: "sqlite_stat1".into(),
                available: false,
                message:
                    "sqlite_stat1 not found; run ANALYZE to populate SQLite planner statistics."
                        .into(),
            });
        }

        for ns in &schema.namespaces {
            for t in &ns.tables {
                telemetry.tables.push(TableTelemetry {
                    schema: ns.name.clone(),
                    table: t.name.clone(),
                    data_bytes: t.size_bytes,
                    index_bytes: None,
                    total_bytes: t.size_bytes,
                    dead_tuples_or_free_bytes: None,
                    live_tuples_or_rows: t.row_count_estimate,
                    seq_scans: None,
                    idx_scans: None,
                    last_analyzed_at: if analyzed_tables.contains(&t.name) {
                        Some("sqlite_stat1".into())
                    } else {
                        None
                    },
                    last_vacuumed_at: None,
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
            .map_err(|e| AppError::Driver(format!("SQLite acquire failed: {e}")))?;

        let _ = conn.execute("BEGIN").await;
        let fetch_res = sqlx::query(explain_sql).fetch_all(&mut *conn).await;
        let _ = conn.execute("ROLLBACK").await;

        let sqlite_rows =
            fetch_res.map_err(|e| AppError::Driver(format!("SQLite EXPLAIN failed: {e}")))?;

        let columns = sqlite_rows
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

        let rows = sqlite_rows.iter().map(decode_sqlite_row).collect();
        Ok(DriverQueryOutput {
            columns,
            rows,
            rows_affected: 0,
            truncated: false,
        })
    }
}

struct SqliteWriteSession {
    conn: PoolConnection<Sqlite>,
    use_transaction: bool,
    disable_foreign_keys: bool,
    in_tx: bool,
}

#[async_trait]
impl WriteSession for SqliteWriteSession {
    async fn begin_tx(&mut self) -> Result<(), AppError> {
        if self.use_transaction && !self.in_tx {
            self.conn
                .execute("BEGIN IMMEDIATE")
                .await
                .map_err(|e| AppError::Driver(format!("SQLite BEGIN failed: {e}")))?;
            self.in_tx = true;
        }
        Ok(())
    }

    async fn insert_batch(
        &mut self,
        _schema: Option<&str>,
        table: &str,
        columns: &[String],
        rows: &[Vec<CanonicalValue>],
        mode: InsertMode<'_>,
    ) -> Result<u64, AppError> {
        if rows.is_empty() || columns.is_empty() {
            return Ok(0);
        }
        let q_table = quote_qualified(EngineKind::Sqlite, None, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(EngineKind::Sqlite, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = match &mode {
            InsertMode::IgnoreConflicts => {
                format!("INSERT OR IGNORE INTO {q_table} ({col_list}) VALUES ")
            }
            InsertMode::Insert | InsertMode::Upsert { .. } => {
                format!("INSERT INTO {q_table} ({col_list}) VALUES ")
            }
        };

        let upsert_suffix = match &mode {
            InsertMode::Upsert { pk_columns } if !pk_columns.is_empty() => {
                let pk_list = pk_columns
                    .iter()
                    .map(|c| quote_ident(EngineKind::Sqlite, c))
                    .collect::<Vec<_>>()
                    .join(", ");
                let non_pk_updates: Vec<String> = columns
                    .iter()
                    .filter(|c| !pk_columns.contains(c))
                    .map(|c| {
                        let qc = quote_ident(EngineKind::Sqlite, c);
                        format!("{qc} = excluded.{qc}")
                    })
                    .collect();
                if non_pk_updates.is_empty() {
                    format!(" ON CONFLICT({pk_list}) DO NOTHING")
                } else {
                    format!(
                        " ON CONFLICT({pk_list}) DO UPDATE SET {}",
                        non_pk_updates.join(", ")
                    )
                }
            }
            _ => String::new(),
        };

        let max_rows_per_stmt = (900 / columns.len().max(1)).clamp(1, 500);
        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::Sqlite>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_sqlite(&mut qb, val);
                }
                qb.push(")");
            }
            if !upsert_suffix.is_empty() {
                qb.push(&upsert_suffix);
            }
            let done = qb
                .build()
                .execute(&mut *self.conn)
                .await
                .map_err(|e| AppError::Driver(format!("SQLite session insert failed: {e}")))?;
            total = total.saturating_add(done.rows_affected());
        }
        Ok(total)
    }

    async fn commit(&mut self) -> Result<(), AppError> {
        if self.in_tx {
            self.conn
                .execute("COMMIT")
                .await
                .map_err(|e| AppError::Driver(format!("SQLite COMMIT failed: {e}")))?;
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
            let _ = sqlx::query("PRAGMA foreign_keys = ON;")
                .execute(&mut *self.conn)
                .await;
        }
        Ok(())
    }
}

async fn run_sqlite_ddl_no_fk(pool: &sqlx::SqlitePool, sql: &str) -> Result<(), AppError> {
    if sql.trim().is_empty() {
        return Ok(());
    }
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::Driver(format!("Failed to acquire SQLite connection: {e}")))?;
    conn.execute("PRAGMA foreign_keys = OFF")
        .await
        .map_err(|e| AppError::Driver(format!("Failed to disable SQLite foreign_keys: {e}")))?;
    let res = conn.execute(sql).await;
    let _ = conn.execute("PRAGMA foreign_keys = ON").await;
    res.map_err(|e| AppError::Driver(format!("SQLite DDL execution failed: {e}")))?;
    Ok(())
}

fn push_bind_sqlite<'a>(qb: &mut sqlx::QueryBuilder<'a, sqlx::Sqlite>, val: &'a CanonicalValue) {
    match val {
        CanonicalValue::Null => {
            qb.push_bind(Option::<String>::None);
        }
        CanonicalValue::Bool(b) => {
            qb.push_bind(if *b { 1_i64 } else { 0_i64 });
        }
        CanonicalValue::I64(n) => {
            qb.push_bind(*n);
        }
        CanonicalValue::U64(n) => {
            if let Ok(signed) = i64::try_from(*n) {
                qb.push_bind(signed);
            } else {
                qb.push_bind(n.to_string());
            }
        }
        CanonicalValue::F64(f) => {
            qb.push_bind(*f);
        }
        CanonicalValue::Decimal(d) => {
            qb.push_bind(d.as_str());
        }
        CanonicalValue::String(s) => {
            qb.push_bind(s.as_str());
        }
        CanonicalValue::Bytes(b) => {
            qb.push_bind(b.as_slice());
        }
        CanonicalValue::Date(d) => {
            qb.push_bind(d.format("%Y-%m-%d").to_string());
        }
        CanonicalValue::Time(t) => {
            qb.push_bind(t.format("%H:%M:%S%.f").to_string());
        }
        CanonicalValue::DateTime(dt) => {
            qb.push_bind(dt.format("%Y-%m-%d %H:%M:%S%.f").to_string());
        }
        CanonicalValue::DateTimeUtc(dt) => {
            qb.push_bind(dt.to_rfc3339());
        }
        CanonicalValue::Uuid(u) => {
            qb.push_bind(u.to_string());
        }
        CanonicalValue::Json(v) => {
            qb.push_bind(v.to_string());
        }
    }
}

fn decode_sqlite_row(row: &SqliteRow) -> CanonicalRow {
    let mut values = Vec::with_capacity(row.columns().len());
    for (idx, col) in row.columns().iter().enumerate() {
        let is_null = row.try_get_raw(idx).map(|r| r.is_null()).unwrap_or(true);
        if is_null {
            values.push(CanonicalValue::Null);
            continue;
        }
        let type_name = col.type_info().name().to_ascii_uppercase();
        let val = match type_name.as_str() {
            "BOOLEAN" => row
                .try_get::<bool, _>(idx)
                .map(CanonicalValue::Bool)
                .unwrap_or(CanonicalValue::Null),
            "INTEGER" | "INT" | "BIGINT" | "SMALLINT" | "TINYINT" => row
                .try_get::<i64, _>(idx)
                .map(CanonicalValue::I64)
                .unwrap_or(CanonicalValue::Null),
            "REAL" | "FLOAT" | "DOUBLE" => row
                .try_get::<f64, _>(idx)
                .map(CanonicalValue::F64)
                .unwrap_or(CanonicalValue::Null),
            "BLOB" => row
                .try_get::<Vec<u8>, _>(idx)
                .map(CanonicalValue::Bytes)
                .unwrap_or(CanonicalValue::Null),
            _ => row
                .try_get::<i64, _>(idx)
                .map(CanonicalValue::I64)
                .or_else(|_| row.try_get::<f64, _>(idx).map(CanonicalValue::F64))
                .or_else(|_| row.try_get::<String, _>(idx).map(CanonicalValue::String))
                .or_else(|_| row.try_get::<Vec<u8>, _>(idx).map(CanonicalValue::Bytes))
                .unwrap_or(CanonicalValue::Null),
        };
        values.push(val);
    }
    CanonicalRow { values }
}
