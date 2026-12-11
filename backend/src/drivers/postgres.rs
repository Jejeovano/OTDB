use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use futures::StreamExt;
use rust_decimal::Decimal;
use sqlx::{
    pool::PoolConnection,
    postgres::{PgConnectOptions, PgPoolOptions, PgRow, PgSslMode},
    Column, Either, Executor, PgPool, Postgres, Row, TypeInfo, ValueRef,
};
use uuid::Uuid;

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::{
            EngineKind, ForeignKeyDef, IndexDef, NormalizedColumn, NormalizedSchema,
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

pub struct PostgresDriver {
    pool: PgPool,
    database_name: String,
}

impl PostgresDriver {
    pub async fn connect(
        conn: &ResolvedConnection,
        host: &str,
        port: u16,
    ) -> Result<Self, AppError> {
        let db_name = conn
            .database_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "postgres".to_string());

        let ssl_mode = match conn.ssl_mode.to_ascii_lowercase().as_str() {
            "disable" => PgSslMode::Disable,
            "allow" => PgSslMode::Allow,
            "require" => PgSslMode::Require,
            "verify-ca" => PgSslMode::VerifyCa,
            "verify-full" => PgSslMode::VerifyFull,
            _ => PgSslMode::Prefer,
        };

        let mut opts = PgConnectOptions::new()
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
                opts = opts.ssl_root_cert_from_pem(ca.as_bytes().to_vec());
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
        let session_tz =
            crate::db::repo_connections::normalize_and_validate_timezone(conn.timezone.as_deref())?;
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .after_connect(move |pg_conn, _meta| {
                let session_tz = session_tz.clone();
                Box::pin(async move {
                    if let Some(tz) = session_tz {
                        let sql = format!("SET TIME ZONE '{tz}'");
                        sqlx::query(&sql).execute(&mut *pg_conn).await?;
                    }
                    if is_read_only {
                        if let Some(sql) = read_only_session_init_sql(EngineKind::Postgres) {
                            sqlx::query(sql).execute(pg_conn).await?;
                        }
                    }
                    Ok(())
                })
            })
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL connect error: {e}")))?;

        Ok(Self {
            pool,
            database_name: db_name,
        })
    }
}

#[async_trait]
impl DatabaseDriver for PostgresDriver {
    async fn ping(&self) -> Result<String, AppError> {
        let version: String = sqlx::query_scalar("SELECT version()")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL ping failed: {e}")))?;
        Ok(version)
    }

    async fn introspect_schema(&self, connection_id: &str) -> Result<NormalizedSchema, AppError> {
        let server_version = self.ping().await?;

        let available_databases: Vec<String> = sqlx::query_scalar(
            "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_else(|_| vec![self.database_name.clone()]);

        let db_encoding: Option<String> = sqlx::query_scalar(
            "SELECT pg_encoding_to_char(encoding) FROM pg_database WHERE datname = current_database()",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("Failed to read PG encoding: {e}")))?;

        // 1. Tables & row estimates
        let table_rows = sqlx::query(
            "SELECT n.nspname AS schema_name,
                    c.relname AS table_name,
                    c.reltuples::bigint AS row_estimate,
                    pg_total_relation_size(c.oid)::bigint AS size_bytes
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind IN ('r', 'p')
               AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
             ORDER BY n.nspname, c.relname",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("PG table introspection failed: {e}")))?;

        let mut namespaces: BTreeMap<String, Vec<NormalizedTable>> = BTreeMap::new();
        let mut table_index: HashMap<(String, String), usize> = HashMap::new();

        for row in table_rows {
            let schema: String = row.get("schema_name");
            let name: String = row.get("table_name");
            let est: i64 = row.get("row_estimate");
            let size_bytes: Option<i64> = row.try_get("size_bytes").ok();
            let list = namespaces.entry(schema.clone()).or_default();
            let idx = list.len();
            table_index.insert((schema.clone(), name.clone()), idx);
            list.push(NormalizedTable {
                schema,
                name,
                columns: Vec::new(),
                primary_key: None,
                foreign_keys: Vec::new(),
                indexes: Vec::new(),
                row_count_estimate: if est >= 0 { Some(est) } else { None },
                size_bytes: size_bytes.filter(|&s| s >= 0),
                auto_increment_value: None,
                charset: db_encoding.clone(),
                collation: None,
            });
        }

        // 2. Columns
        let col_rows = sqlx::query(
            "SELECT table_schema,
                    table_name,
                    column_name,
                    ordinal_position,
                    udt_name,
                    data_type,
                    is_nullable,
                    character_maximum_length,
                    numeric_precision,
                    numeric_scale,
                    collation_name,
                    column_default
             FROM information_schema.columns
             WHERE table_schema NOT IN ('pg_catalog', 'information_schema')
             ORDER BY table_schema, table_name, ordinal_position",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("PG column introspection failed: {e}")))?;

        for row in col_rows {
            let schema: String = row.get("table_schema");
            let table: String = row.get("table_name");
            if let Some(&t_idx) = table_index.get(&(schema.clone(), table)) {
                let default_expr: Option<String> = row.get("column_default");
                let udt_name: String = row.get("udt_name");
                let data_type: String = row.get("data_type");
                let is_nullable_str: String = row.get("is_nullable");
                let is_auto = default_expr
                    .as_deref()
                    .map(|d| d.contains("nextval("))
                    .unwrap_or(false);

                let table_ref = &mut namespaces.get_mut(&schema).unwrap()[t_idx];
                table_ref.columns.push(NormalizedColumn {
                    name: row.get("column_name"),
                    ordinal_position: row.get("ordinal_position"),
                    native_type: udt_name,
                    data_type_family: data_type,
                    is_nullable: is_nullable_str.eq_ignore_ascii_case("YES"),
                    is_unsigned: false,
                    is_auto_increment: is_auto,
                    max_length: row
                        .get::<Option<i32>, _>("character_maximum_length")
                        .map(|v| v as i64),
                    numeric_precision: row.get("numeric_precision"),
                    numeric_scale: row.get("numeric_scale"),
                    charset: db_encoding.clone(),
                    collation: row.get("collation_name"),
                    default_expr,
                });
            }
        }

        // 3. Primary keys & indexes
        let idx_rows = sqlx::query(
            "SELECT n.nspname AS schema_name,
                    t.relname AS table_name,
                    i.relname AS index_name,
                    ix.indisunique AS is_unique,
                    ix.indisprimary AS is_primary,
                    am.amname AS index_type,
                    array_agg(a.attname ORDER BY array_position(ix.indkey, a.attnum)) AS col_names
             FROM pg_index ix
             JOIN pg_class t ON t.oid = ix.indrelid
             JOIN pg_class i ON i.oid = ix.indexrelid
             JOIN pg_namespace n ON n.oid = t.relnamespace
             JOIN pg_am am ON am.oid = i.relam
             JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = ANY(ix.indkey)
             WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
             GROUP BY n.nspname, t.relname, i.relname, ix.indisunique, ix.indisprimary, am.amname",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("PG index introspection failed: {e}")))?;

        for row in idx_rows {
            let schema: String = row.get("schema_name");
            let table: String = row.get("table_name");
            if let Some(&t_idx) = table_index.get(&(schema.clone(), table)) {
                let index_name: String = row.get("index_name");
                let is_unique: bool = row.get("is_unique");
                let is_primary: bool = row.get("is_primary");
                let columns: Vec<String> = row.get("col_names");
                let index_type: Option<String> = row.get("index_type");

                let table_ref = &mut namespaces.get_mut(&schema).unwrap()[t_idx];
                if is_primary {
                    table_ref.primary_key = Some(PrimaryKeyDef {
                        name: Some(index_name.clone()),
                        columns: columns.clone(),
                    });
                }
                table_ref.indexes.push(IndexDef {
                    name: index_name,
                    columns,
                    is_unique,
                    is_primary,
                    index_type,
                });
            }
        }

        // 4. Foreign keys
        let fk_rows = sqlx::query(
            "SELECT tc.table_schema,
                    tc.table_name,
                    tc.constraint_name,
                    kcu.column_name,
                    ccu.table_schema AS referenced_schema,
                    ccu.table_name AS referenced_table,
                    ccu.column_name AS referenced_column,
                    rc.delete_rule,
                    rc.update_rule
             FROM information_schema.table_constraints tc
             JOIN information_schema.key_column_usage kcu
               ON tc.constraint_name = kcu.constraint_name
              AND tc.table_schema = kcu.table_schema
             JOIN information_schema.constraint_column_usage ccu
               ON ccu.constraint_name = tc.constraint_name
              AND ccu.table_schema = tc.table_schema
             JOIN information_schema.referential_constraints rc
               ON rc.constraint_name = tc.constraint_name
              AND rc.constraint_schema = tc.table_schema
             WHERE tc.constraint_type = 'FOREIGN KEY'
             ORDER BY tc.table_schema, tc.table_name, tc.constraint_name, kcu.ordinal_position",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("PG FK introspection failed: {e}")))?;

        let mut fk_map: HashMap<(String, String, String), ForeignKeyDef> = HashMap::new();
        for row in fk_rows {
            let schema: String = row.get("table_schema");
            let table: String = row.get("table_name");
            let cname: String = row.get("constraint_name");
            let entry = fk_map
                .entry((schema, table, cname.clone()))
                .or_insert_with(|| ForeignKeyDef {
                    name: cname,
                    columns: Vec::new(),
                    referenced_schema: row.get("referenced_schema"),
                    referenced_table: row.get("referenced_table"),
                    referenced_columns: Vec::new(),
                    on_delete: row.get("delete_rule"),
                    on_update: row.get("update_rule"),
                });
            entry.columns.push(row.get("column_name"));
            entry.referenced_columns.push(row.get("referenced_column"));
        }

        for ((schema, table, _), fk) in fk_map {
            if let Some(&t_idx) = table_index.get(&(schema.clone(), table)) {
                namespaces.get_mut(&schema).unwrap()[t_idx]
                    .foreign_keys
                    .push(fk);
            }
        }

        // 5. Sequences (with last_value and owning table/column)
        let seq_rows = sqlx::query(
            "SELECT
                 n.nspname AS sequence_schema,
                 c.relname AS sequence_name,
                 format_type(s.seqtypid, NULL) AS data_type,
                 ps.last_value,
                 ps.start_value,
                 ps.increment_by,
                 tc.relname AS owned_by_table,
                 ta.attname AS owned_by_column
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             JOIN pg_sequence s ON s.seqrelid = c.oid
             LEFT JOIN pg_sequences ps ON ps.schemaname = n.nspname AND ps.sequencename = c.relname
             LEFT JOIN pg_depend d ON d.objid = c.oid
                 AND d.deptype IN ('a', 'i')
                 AND d.classid = 'pg_class'::regclass
                 AND d.refclassid = 'pg_class'::regclass
             LEFT JOIN pg_class tc ON tc.oid = d.refobjid
             LEFT JOIN pg_attribute ta ON ta.attrelid = tc.oid AND ta.attnum = d.refobjsubid
             WHERE c.relkind = 'S'
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')
             ORDER BY n.nspname, c.relname",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Driver(format!("PG sequence introspection failed: {e}")))?;

        let mut seq_by_schema: HashMap<String, Vec<SequenceDef>> = HashMap::new();
        for row in seq_rows {
            let s: String = row.get("sequence_schema");
            let last_val: Option<i64> = row.try_get("last_value").ok().flatten();
            let start_val: Option<i64> = row.try_get("start_value").ok().flatten();
            let inc_by: Option<i64> = row.try_get("increment_by").ok().flatten();
            let next_val = last_val.map(|v| v + inc_by.unwrap_or(1)).or(start_val);
            let owned_table: Option<String> = row.try_get("owned_by_table").ok().flatten();
            let owned_col: Option<String> = row.try_get("owned_by_column").ok().flatten();

            if let (Some(tbl), Some(val)) = (&owned_table, next_val) {
                if let Some(&t_idx) = table_index.get(&(s.clone(), tbl.clone())) {
                    if let Some(t) = namespaces.get_mut(&s).and_then(|v| v.get_mut(t_idx)) {
                        if t.auto_increment_value.is_none() {
                            t.auto_increment_value = Some(val);
                        }
                    }
                }
            }

            seq_by_schema
                .entry(s.clone())
                .or_default()
                .push(SequenceDef {
                    schema: s,
                    name: row.get("sequence_name"),
                    data_type: row.get("data_type"),
                    current_value: last_val,
                    owned_by_table: owned_table,
                    owned_by_column: owned_col,
                });
        }

        // Views
        let view_rows = sqlx::query(
            "SELECT schemaname, viewname, pg_get_viewdef(format('%I.%I', schemaname, viewname)::regclass, true) AS def
             FROM pg_views
             WHERE schemaname NOT IN ('pg_catalog', 'information_schema')
             ORDER BY schemaname, viewname",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        let mut views_by_schema: HashMap<String, Vec<ViewDef>> = HashMap::new();
        for row in view_rows {
            if let (Ok(s), Ok(v), Ok(def)) = (
                row.try_get::<String, _>("schemaname"),
                row.try_get::<String, _>("viewname"),
                row.try_get::<String, _>("def"),
            ) {
                let ddl = format!(
                    "CREATE OR REPLACE VIEW {}.{} AS\n{};",
                    quote_ident(EngineKind::Postgres, &s),
                    quote_ident(EngineKind::Postgres, &v),
                    def.trim_end_matches(';').trim()
                );
                views_by_schema.entry(s.clone()).or_default().push(ViewDef {
                    schema: s,
                    name: v,
                    definition_sql: ddl,
                });
            }
        }

        // Functions & Procedures
        let routine_rows = sqlx::query(
            "SELECT n.nspname AS schema_name, p.proname AS routine_name, p.prokind::text AS prokind, pg_get_functiondef(p.oid) AS def
             FROM pg_proc p
             JOIN pg_namespace n ON n.oid = p.pronamespace
             WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
               AND p.prokind IN ('f', 'p')
             ORDER BY n.nspname, p.proname",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        let mut routines_by_schema: HashMap<String, Vec<RoutineDef>> = HashMap::new();
        for row in routine_rows {
            if let (Ok(s), Ok(name), Ok(kind), Ok(def)) = (
                row.try_get::<String, _>("schema_name"),
                row.try_get::<String, _>("routine_name"),
                row.try_get::<String, _>("prokind"),
                row.try_get::<String, _>("def"),
            ) {
                let rtype = if kind == "p" { "procedure" } else { "function" };
                routines_by_schema
                    .entry(s.clone())
                    .or_default()
                    .push(RoutineDef {
                        schema: s,
                        name,
                        routine_type: rtype.to_string(),
                        definition_sql: format!("{};", def.trim_end_matches(';')),
                    });
            }
        }

        // Triggers
        let trig_rows = sqlx::query(
            "SELECT n.nspname AS schema_name, c.relname AS table_name, t.tgname AS trigger_name, pg_get_triggerdef(t.oid, true) AS def
             FROM pg_trigger t
             JOIN pg_class c ON c.oid = t.tgrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE NOT t.tgisinternal
               AND n.nspname NOT IN ('pg_catalog', 'information_schema')
             ORDER BY n.nspname, c.relname, t.tgname",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default();
        let mut triggers_by_schema: HashMap<String, Vec<TriggerDef>> = HashMap::new();
        for row in trig_rows {
            if let (Ok(s), Ok(tname), Ok(trname), Ok(def)) = (
                row.try_get::<String, _>("schema_name"),
                row.try_get::<String, _>("table_name"),
                row.try_get::<String, _>("trigger_name"),
                row.try_get::<String, _>("def"),
            ) {
                triggers_by_schema
                    .entry(s.clone())
                    .or_default()
                    .push(TriggerDef {
                        schema: s,
                        name: trname,
                        table_name: tname,
                        definition_sql: format!("{};", def.trim_end_matches(';')),
                    });
            }
        }

        let ns_list = namespaces
            .into_iter()
            .map(|(name, tables)| SchemaNamespace {
                sequences: seq_by_schema.remove(&name).unwrap_or_default(),
                views: views_by_schema.remove(&name).unwrap_or_default(),
                routines: routines_by_schema.remove(&name).unwrap_or_default(),
                triggers: triggers_by_schema.remove(&name).unwrap_or_default(),
                events: Vec::new(),
                name,
                tables,
            })
            .collect();

        Ok(NormalizedSchema {
            connection_id: connection_id.to_string(),
            engine: EngineKind::Postgres,
            server_version,
            database_name: self.database_name.clone(),
            available_databases,
            default_charset: db_encoding,
            default_collation: None,
            namespaces: ns_list,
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
            match item.map_err(|e| AppError::Driver(format!("PostgreSQL query failed: {e}")))? {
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
                    rows.push(decode_pg_row(&row));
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
            .map_err(|e| AppError::Driver(format!("PostgreSQL DDL execution failed: {e}")))?;
        Ok(())
    }

    async fn count_rows(
        &self,
        schema: Option<&str>,
        table: &str,
        where_clause: Option<&str>,
    ) -> Result<i64, AppError> {
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);
        let mut sql = format!("SELECT COUNT(*) FROM {q_table}");
        if let Some(w) = where_clause.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" WHERE ({w})"));
        }
        sqlx::query_scalar::<_, i64>(&sql)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL count_rows failed: {e}")))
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
            .map(|c| quote_ident(EngineKind::Postgres, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);

        let mut qb =
            sqlx::QueryBuilder::<sqlx::Postgres>::new(format!("SELECT {col_list} FROM {q_table}"));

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
                            qb.push(quote_ident(EngineKind::Postgres, &pk_columns[j]));
                            qb.push(" = ");
                            push_bind_pg(&mut qb, &last_vals[j]);
                            qb.push(" AND ");
                        }
                        qb.push(quote_ident(EngineKind::Postgres, &pk_columns[i]));
                        qb.push(" > ");
                        push_bind_pg(&mut qb, &last_vals[i]);
                        qb.push(")");
                    }
                    qb.push(")");
                }
            }
            let order_list = pk_columns
                .iter()
                .map(|c| format!("{} ASC", quote_ident(EngineKind::Postgres, c)))
                .collect::<Vec<_>>()
                .join(", ");
            qb.push(" ORDER BY ");
            qb.push(order_list);
            qb.push(" LIMIT ");
            qb.push_bind(batch_size.max(1) as i64);
        }

        let rows =
            qb.build().fetch_all(&self.pool).await.map_err(|e| {
                AppError::Driver(format!("PostgreSQL read_table_batch failed: {e}"))
            })?;

        Ok(rows.into_iter().map(|r| decode_pg_row(&r).values).collect())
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
            .map(|c| quote_ident(EngineKind::Postgres, c))
            .collect::<Vec<_>>()
            .join(", ");
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);

        let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new(format!(
            "SELECT {col_list} FROM {q_table} WHERE ("
        ));
        for i in 0..pk_columns.len() {
            if i > 0 {
                qb.push(" OR ");
            }
            qb.push("(");
            for j in 0..i {
                qb.push(quote_ident(EngineKind::Postgres, &pk_columns[j]));
                qb.push(" = ");
                push_bind_pg(&mut qb, &max_pk_values[j]);
                qb.push(" AND ");
            }
            qb.push(quote_ident(EngineKind::Postgres, &pk_columns[i]));
            qb.push(if i + 1 == pk_columns.len() {
                " <= "
            } else {
                " < "
            });
            push_bind_pg(&mut qb, &max_pk_values[i]);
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
                        qb.push(quote_ident(EngineKind::Postgres, &pk_columns[j]));
                        qb.push(" = ");
                        push_bind_pg(&mut qb, &last_vals[j]);
                        qb.push(" AND ");
                    }
                    qb.push(quote_ident(EngineKind::Postgres, &pk_columns[i]));
                    qb.push(" > ");
                    push_bind_pg(&mut qb, &last_vals[i]);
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
            qb.push(quote_ident(EngineKind::Postgres, u_col));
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
            .map(|c| format!("{} ASC", quote_ident(EngineKind::Postgres, c)))
            .collect::<Vec<_>>()
            .join(", ");
        qb.push(" ORDER BY ");
        qb.push(order_list);
        qb.push(" LIMIT ");
        qb.push_bind(batch_size.max(1) as i64);

        let rows =
            qb.build().fetch_all(&self.pool).await.map_err(|e| {
                AppError::Driver(format!("PostgreSQL read_updated_batch failed: {e}"))
            })?;

        Ok(rows.into_iter().map(|r| decode_pg_row(&r).values).collect())
    }

    async fn begin_write_session(
        &self,
        options: &TransferOptions,
    ) -> Result<Box<dyn WriteSession>, AppError> {
        let mut conn =
            self.pool.acquire().await.map_err(|e| {
                AppError::Driver(format!("PostgreSQL acquire write conn failed: {e}"))
            })?;

        let mut replica_enabled = false;
        if options.disable_foreign_keys {
            // Best-effort: succeeds for superusers; non-superusers rely on PreData/PostData DDL + defer_constraints
            if conn
                .execute("SET session_replication_role = 'replica'")
                .await
                .is_ok()
            {
                replica_enabled = true;
            }
        }

        Ok(Box::new(PgWriteSession {
            conn,
            use_transaction: options.use_transaction,
            defer_constraints: options.defer_constraints,
            replica_enabled,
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
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(EngineKind::Postgres, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = format!("INSERT INTO {q_table} ({col_list}) VALUES ");
        let max_rows_per_stmt = (30_000 / columns.len().max(1)).clamp(1, 1000);

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL begin tx failed: {e}")))?;

        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_pg(&mut qb, val);
                }
                qb.push(")");
            }
            if ignore_conflicts {
                qb.push(" ON CONFLICT DO NOTHING");
            }
            let done = qb.build().execute(&mut *tx).await.map_err(|e| {
                AppError::Driver(format!("PostgreSQL bulk_insert_batch failed: {e}"))
            })?;
            total = total.saturating_add(done.rows_affected());
        }

        tx.commit()
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL commit tx failed: {e}")))?;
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
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);
        let q_pk = quote_ident(EngineKind::Postgres, pk);
        let reg_name = match schema.filter(|s| !s.trim().is_empty()) {
            Some(s) => format!("{s}.{table}"),
            None => table.to_string(),
        };
        let sql = format!(
            "SELECT setval(pg_get_serial_sequence($1, $2), COALESCE((SELECT MAX({q_pk})::bigint FROM {q_table}), 1), true)"
        );
        let _ = sqlx::query(&sql)
            .bind(reg_name)
            .bind(pk)
            .execute(&self.pool)
            .await;
        Ok(())
    }

    async fn set_auto_increment(
        &self,
        schema: Option<&str>,
        table: &str,
        column: Option<&str>,
        next_value: i64,
    ) -> Result<(), AppError> {
        if next_value < 1 {
            return Err(AppError::Validation(
                "Next auto-increment value must be >= 1.".to_string(),
            ));
        }
        let col = column
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| {
                AppError::Validation(
                    "Column name is required to update a PostgreSQL sequence.".to_string(),
                )
            })?;
        let reg_name = match schema.filter(|s| !s.trim().is_empty()) {
            Some(s) => format!("{s}.{table}"),
            None => table.to_string(),
        };
        let seq_name: Option<String> = sqlx::query_scalar("SELECT pg_get_serial_sequence($1, $2)")
            .bind(&reg_name)
            .bind(col)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL sequence lookup failed: {e}")))?;

        let seq = seq_name.ok_or_else(|| {
            AppError::Validation(format!(
                "Column '{col}' on '{reg_name}' does not have an associated serial/identity sequence."
            ))
        })?;

        sqlx::query("SELECT setval($1::regclass, $2, false)")
            .bind(&seq)
            .bind(next_value)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL setval failed: {e}")))?;
        Ok(())
    }

    async fn truncate_all_tables(&self, schema: &NormalizedSchema) -> Result<usize, AppError> {
        let targets: Vec<String> = schema
            .namespaces
            .iter()
            .flat_map(|ns| {
                ns.tables
                    .iter()
                    .map(|t| quote_qualified(EngineKind::Postgres, Some(&ns.name), &t.name))
            })
            .collect();
        if targets.is_empty() {
            return Ok(0);
        }
        let sql = format!(
            "TRUNCATE TABLE {} RESTART IDENTITY CASCADE;",
            targets.join(", ")
        );
        self.execute_ddl(&sql).await?;
        Ok(targets.len())
    }

    async fn empty_database(&self, schema: &NormalizedSchema) -> Result<usize, AppError> {
        let mut dropped = 0usize;
        for ns in &schema.namespaces {
            for view in &ns.views {
                let q = quote_qualified(EngineKind::Postgres, Some(&ns.name), &view.name);
                self.execute_ddl(&format!("DROP VIEW IF EXISTS {q} CASCADE;"))
                    .await?;
                dropped += 1;
            }
            for table in &ns.tables {
                let q = quote_qualified(EngineKind::Postgres, Some(&ns.name), &table.name);
                self.execute_ddl(&format!("DROP TABLE IF EXISTS {q} CASCADE;"))
                    .await?;
                dropped += 1;
            }
            for seq in &ns.sequences {
                let q = quote_qualified(EngineKind::Postgres, Some(&ns.name), &seq.name);
                self.execute_ddl(&format!("DROP SEQUENCE IF EXISTS {q} CASCADE;"))
                    .await?;
                dropped += 1;
            }
            for routine in &ns.routines {
                let q = quote_qualified(EngineKind::Postgres, Some(&ns.name), &routine.name);
                let kind = if routine.routine_type.eq_ignore_ascii_case("procedure") {
                    "PROCEDURE"
                } else {
                    "FUNCTION"
                };
                self.execute_ddl(&format!("DROP {kind} IF EXISTS {q} CASCADE;"))
                    .await?;
                dropped += 1;
            }
        }
        Ok(dropped)
    }

    async fn collect_analysis_telemetry(
        &self,
        _schema: &NormalizedSchema,
    ) -> Result<AnalysisTelemetry, AppError> {
        let mut telemetry = AnalysisTelemetry::default();

        let table_rows = sqlx::query(
            "SELECT
                schemaname,
                relname,
                COALESCE(n_live_tup, 0)::BIGINT AS live_tup,
                COALESCE(n_dead_tup, 0)::BIGINT AS dead_tup,
                seq_scan::BIGINT AS seq_scan,
                idx_scan::BIGINT AS idx_scan,
                to_char(COALESCE(last_analyze, last_autoanalyze) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_analyzed,
                to_char(COALESCE(last_vacuum, last_autovacuum) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_vacuumed,
                pg_relation_size(relid)::BIGINT AS data_bytes,
                pg_indexes_size(relid)::BIGINT AS index_bytes,
                pg_total_relation_size(relid)::BIGINT AS total_bytes
             FROM pg_stat_user_tables",
        )
        .fetch_all(&self.pool)
        .await;

        match table_rows {
            Ok(rows) => {
                for r in rows {
                    telemetry.tables.push(TableTelemetry {
                        schema: r.try_get::<String, _>("schemaname").unwrap_or_default(),
                        table: r.try_get::<String, _>("relname").unwrap_or_default(),
                        data_bytes: r.try_get::<Option<i64>, _>("data_bytes").ok().flatten(),
                        index_bytes: r.try_get::<Option<i64>, _>("index_bytes").ok().flatten(),
                        total_bytes: r.try_get::<Option<i64>, _>("total_bytes").ok().flatten(),
                        dead_tuples_or_free_bytes: r
                            .try_get::<Option<i64>, _>("dead_tup")
                            .ok()
                            .flatten(),
                        live_tuples_or_rows: r.try_get::<Option<i64>, _>("live_tup").ok().flatten(),
                        seq_scans: r.try_get::<Option<i64>, _>("seq_scan").ok().flatten(),
                        idx_scans: r.try_get::<Option<i64>, _>("idx_scan").ok().flatten(),
                        last_analyzed_at: r
                            .try_get::<Option<String>, _>("last_analyzed")
                            .ok()
                            .flatten(),
                        last_vacuumed_at: r
                            .try_get::<Option<String>, _>("last_vacuumed")
                            .ok()
                            .flatten(),
                    });
                }
                telemetry.notices.push(CapabilityNotice {
                    capability: "pg_stat_user_tables".into(),
                    available: true,
                    message: "PostgreSQL table & dead-tuple statistics collected.".into(),
                });
            }
            Err(e) => {
                telemetry.notices.push(CapabilityNotice {
                    capability: "pg_stat_user_tables".into(),
                    available: false,
                    message: format!("pg_stat_user_tables unavailable: {e}"),
                });
            }
        }

        let index_rows = sqlx::query(
            "SELECT
                schemaname,
                relname,
                indexrelname,
                COALESCE(idx_scan, 0)::BIGINT AS idx_scan,
                pg_relation_size(indexrelid)::BIGINT AS size_bytes
             FROM pg_stat_user_indexes",
        )
        .fetch_all(&self.pool)
        .await;

        match index_rows {
            Ok(rows) => {
                for r in rows {
                    telemetry.indexes.push(IndexTelemetry {
                        schema: r.try_get::<String, _>("schemaname").unwrap_or_default(),
                        table: r.try_get::<String, _>("relname").unwrap_or_default(),
                        index_name: r.try_get::<String, _>("indexrelname").unwrap_or_default(),
                        scans: r.try_get::<Option<i64>, _>("idx_scan").ok().flatten(),
                        size_bytes: r.try_get::<Option<i64>, _>("size_bytes").ok().flatten(),
                    });
                }
            }
            Err(e) => {
                telemetry.notices.push(CapabilityNotice {
                    capability: "pg_stat_user_indexes".into(),
                    available: false,
                    message: format!("pg_stat_user_indexes unavailable: {e}"),
                });
            }
        }

        let has_pgss: Result<i64, _> = sqlx::query_scalar(
            "SELECT COUNT(*)::BIGINT FROM pg_extension WHERE extname = 'pg_stat_statements'",
        )
        .fetch_one(&self.pool)
        .await;
        match has_pgss {
            Ok(c) if c > 0 => telemetry.notices.push(CapabilityNotice {
                capability: "pg_stat_statements".into(),
                available: true,
                message: "pg_stat_statements extension is installed.".into(),
            }),
            _ => telemetry.notices.push(CapabilityNotice {
                capability: "pg_stat_statements".into(),
                available: false,
                message: "pg_stat_statements extension not installed; structural & index checks completed.".into(),
            }),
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
            .map_err(|e| AppError::Driver(format!("PostgreSQL acquire failed: {e}")))?;

        conn.execute("BEGIN")
            .await
            .map_err(|e| AppError::Driver(format!("PostgreSQL BEGIN failed: {e}")))?;

        let fetch_res = sqlx::query(explain_sql).fetch_all(&mut *conn).await;
        let _ = conn.execute("ROLLBACK").await;

        let pg_rows =
            fetch_res.map_err(|e| AppError::Driver(format!("PostgreSQL EXPLAIN failed: {e}")))?;

        let columns = pg_rows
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

        let rows = pg_rows.iter().map(decode_pg_row).collect();
        Ok(DriverQueryOutput {
            columns,
            rows,
            rows_affected: 0,
            truncated: false,
        })
    }
}

struct PgWriteSession {
    conn: PoolConnection<Postgres>,
    use_transaction: bool,
    defer_constraints: bool,
    replica_enabled: bool,
    in_tx: bool,
}

#[async_trait]
impl WriteSession for PgWriteSession {
    async fn begin_tx(&mut self) -> Result<(), AppError> {
        if self.use_transaction && !self.in_tx {
            self.conn
                .execute("BEGIN")
                .await
                .map_err(|e| AppError::Driver(format!("PostgreSQL BEGIN failed: {e}")))?;
            if self.defer_constraints {
                let _ = self.conn.execute("SET CONSTRAINTS ALL DEFERRED").await;
            }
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
        let q_table = quote_qualified(EngineKind::Postgres, schema, table);
        let col_list = columns
            .iter()
            .map(|c| quote_ident(EngineKind::Postgres, c))
            .collect::<Vec<_>>()
            .join(", ");
        let prefix = format!("INSERT INTO {q_table} ({col_list}) VALUES ");
        let suffix = match &mode {
            InsertMode::Insert => String::new(),
            InsertMode::IgnoreConflicts => " ON CONFLICT DO NOTHING".to_string(),
            InsertMode::Upsert { pk_columns } if !pk_columns.is_empty() => {
                let pk_list = pk_columns
                    .iter()
                    .map(|c| quote_ident(EngineKind::Postgres, c))
                    .collect::<Vec<_>>()
                    .join(", ");
                let updates: Vec<String> = columns
                    .iter()
                    .filter(|c| !pk_columns.contains(c))
                    .map(|c| {
                        let qc = quote_ident(EngineKind::Postgres, c);
                        format!("{qc} = EXCLUDED.{qc}")
                    })
                    .collect();
                if updates.is_empty() {
                    format!(" ON CONFLICT ({pk_list}) DO NOTHING")
                } else {
                    format!(
                        " ON CONFLICT ({pk_list}) DO UPDATE SET {}",
                        updates.join(", ")
                    )
                }
            }
            InsertMode::Upsert { .. } => " ON CONFLICT DO NOTHING".to_string(),
        };

        let max_rows_per_stmt = (30_000 / columns.len().max(1)).clamp(1, 1000);
        let mut total: u64 = 0;
        for chunk in rows.chunks(max_rows_per_stmt) {
            let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new(&prefix);
            for (r_idx, row) in chunk.iter().enumerate() {
                if r_idx > 0 {
                    qb.push(", ");
                }
                qb.push("(");
                for (c_idx, val) in row.iter().enumerate() {
                    if c_idx > 0 {
                        qb.push(", ");
                    }
                    push_bind_pg(&mut qb, val);
                }
                qb.push(")");
            }
            if !suffix.is_empty() {
                qb.push(&suffix);
            }
            let done =
                qb.build().execute(&mut *self.conn).await.map_err(|e| {
                    AppError::Driver(format!("PostgreSQL session insert failed: {e}"))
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
                .map_err(|e| AppError::Driver(format!("PostgreSQL COMMIT failed: {e}")))?;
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
        if self.replica_enabled {
            let _ = self
                .conn
                .execute("SET session_replication_role = 'origin'")
                .await;
        }
        Ok(())
    }
}

fn push_bind_pg<'a>(qb: &mut sqlx::QueryBuilder<'a, sqlx::Postgres>, val: &'a CanonicalValue) {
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
            if let Ok(signed) = i64::try_from(*n) {
                qb.push_bind(signed);
            } else {
                let dec = Decimal::from(*n);
                qb.push_bind(dec);
            }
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
            qb.push_bind(*u);
        }
        CanonicalValue::Json(v) => {
            qb.push_bind(sqlx::types::Json(v.clone()));
        }
    }
}

fn decode_pg_row(row: &PgRow) -> CanonicalRow {
    let mut values = Vec::with_capacity(row.columns().len());
    for (idx, col) in row.columns().iter().enumerate() {
        let is_null = row.try_get_raw(idx).map(|r| r.is_null()).unwrap_or(true);
        if is_null {
            values.push(CanonicalValue::Null);
            continue;
        }
        let type_name = col.type_info().name();
        let val = match type_name {
            "BOOL" => row
                .try_get::<bool, _>(idx)
                .map(CanonicalValue::Bool)
                .unwrap_or(CanonicalValue::Null),
            "INT2" => row
                .try_get::<i16, _>(idx)
                .map(|v| CanonicalValue::I64(v as i64))
                .unwrap_or(CanonicalValue::Null),
            "INT4" => row
                .try_get::<i32, _>(idx)
                .map(|v| CanonicalValue::I64(v as i64))
                .unwrap_or(CanonicalValue::Null),
            "INT8" => row
                .try_get::<i64, _>(idx)
                .map(CanonicalValue::I64)
                .unwrap_or(CanonicalValue::Null),
            "FLOAT4" => row
                .try_get::<f32, _>(idx)
                .map(|v| CanonicalValue::F64(v as f64))
                .unwrap_or(CanonicalValue::Null),
            "FLOAT8" => row
                .try_get::<f64, _>(idx)
                .map(CanonicalValue::F64)
                .unwrap_or(CanonicalValue::Null),
            "NUMERIC" => row
                .try_get::<Decimal, _>(idx)
                .map(|d| CanonicalValue::Decimal(d.normalize().to_string()))
                .unwrap_or_else(|_| {
                    row.try_get::<String, _>(idx)
                        .map(CanonicalValue::Decimal)
                        .unwrap_or(CanonicalValue::Null)
                }),
            "UUID" => row
                .try_get::<Uuid, _>(idx)
                .map(CanonicalValue::Uuid)
                .unwrap_or(CanonicalValue::Null),
            "DATE" => row
                .try_get::<NaiveDate, _>(idx)
                .map(CanonicalValue::Date)
                .unwrap_or(CanonicalValue::Null),
            "TIME" => row
                .try_get::<NaiveTime, _>(idx)
                .map(CanonicalValue::Time)
                .unwrap_or(CanonicalValue::Null),
            "TIMESTAMP" => row
                .try_get::<NaiveDateTime, _>(idx)
                .map(CanonicalValue::DateTime)
                .unwrap_or(CanonicalValue::Null),
            "TIMESTAMPTZ" => row
                .try_get::<DateTime<Utc>, _>(idx)
                .map(CanonicalValue::DateTimeUtc)
                .unwrap_or(CanonicalValue::Null),
            "JSON" | "JSONB" => row
                .try_get::<serde_json::Value, _>(idx)
                .map(CanonicalValue::Json)
                .unwrap_or(CanonicalValue::Null),
            "BYTEA" => row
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
