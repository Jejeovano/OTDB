use std::time::Instant;

use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    Extension, Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};

use crate::{
    core::{
        identifiers::{quote_ident, quote_qualified},
        schema::{EngineKind, NormalizedSchema},
    },
    db::repo_connections::{ConnectionPublic, CreateConnectionInput, UpdateConnectionInput},
    error::AppError,
    migration::ddl_gen::DdlGenerator,
    security::{
        crypto::{decrypt_vault_export, encrypt_vault_export},
        lock_manager::{ConnectionDisconnectAlert, UnlockedSession},
        readonly::enforce_writable_connection,
    },
    state::AppState,
};

#[derive(Serialize)]
pub struct ConnectionTestResult {
    pub ok: bool,
    pub server_version: String,
    pub latency_ms: u128,
    pub is_read_only: bool,
}

#[derive(Deserialize)]
pub struct ListConnectionsQuery {
    pub tested_only: Option<bool>,
}

pub async fn list_connections(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Query(params): Query<ListConnectionsQuery>,
) -> Result<Json<Vec<ConnectionPublic>>, AppError> {
    let mut items = state
        .connections
        .with_vault(session.vault.clone())
        .list_for_profile(&session.profile_id)
        .await?;
    let tested_ids = state
        .lock_manager
        .tested_connection_ids(&session.profile_id)
        .await;
    for item in &mut items {
        item.tested_in_session = tested_ids.contains(&item.id);
    }
    if params.tested_only.unwrap_or(false) {
        items.retain(|item| item.tested_in_session);
    }
    Ok(Json(items))
}

pub async fn get_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<ConnectionPublic>, AppError> {
    let item = state
        .connections
        .with_vault(session.vault.clone())
        .get_public_for_profile(&session.profile_id, &id)
        .await?;
    Ok(Json(item))
}

pub async fn create_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(input): Json<CreateConnectionInput>,
) -> Result<(StatusCode, Json<ConnectionPublic>), AppError> {
    let created = state
        .connections
        .with_vault(session.vault.clone())
        .create_for_profile(&session.profile_id, input)
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn update_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<UpdateConnectionInput>,
) -> Result<Json<ConnectionPublic>, AppError> {
    let updated = state
        .connections
        .with_vault(session.vault.clone())
        .update_for_profile(&session.profile_id, &id, input)
        .await?;
    state
        .lock_manager
        .unmark_connection_tested(&session.profile_id, &id)
        .await;
    Ok(Json(updated))
}

pub async fn delete_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    state
        .connections
        .delete_for_profile(&session.profile_id, &id)
        .await?;
    state
        .lock_manager
        .unmark_connection_tested(&session.profile_id, &id)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn test_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<Json<ConnectionTestResult>, AppError> {
    let resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    let is_read_only = resolved.is_read_only;

    let start = Instant::now();
    let connected = match state.drivers.connect(&resolved).await {
        Ok(c) => c,
        Err(err) => {
            state
                .lock_manager
                .unmark_connection_tested(&session.profile_id, &id)
                .await;
            return Err(err);
        }
    };
    let server_version = match connected.driver.ping().await {
        Ok(v) => v,
        Err(err) => {
            state
                .lock_manager
                .unmark_connection_tested(&session.profile_id, &id)
                .await;
            return Err(err);
        }
    };
    let latency_ms = start.elapsed().as_millis();
    state
        .lock_manager
        .mark_connection_tested(&session.profile_id, &id, session.vault.clone())
        .await;

    Ok(Json(ConnectionTestResult {
        ok: true,
        server_version,
        latency_ms,
        is_read_only,
    }))
}

pub async fn disconnect_connection(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    // Ensure connection belongs to this profile before modifying session state.
    let _ = state
        .connections
        .with_vault(session.vault.clone())
        .get_public_for_profile(&session.profile_id, &id)
        .await?;
    state
        .lock_manager
        .unmark_connection_tested(&session.profile_id, &id)
        .await;
    state
        .lock_manager
        .clear_disconnect_alerts_for_connection(&session.profile_id, &id)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ReorderConnectionsInput {
    pub ordered_ids: Vec<String>,
}

pub async fn reorder_connections(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(input): Json<ReorderConnectionsInput>,
) -> Result<StatusCode, AppError> {
    state
        .connections
        .reorder_for_profile(&session.profile_id, &input.ordered_ids)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_connection_alerts(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<Json<Vec<ConnectionDisconnectAlert>>, AppError> {
    let alerts = state
        .lock_manager
        .list_disconnect_alerts(&session.profile_id)
        .await;
    Ok(Json(alerts))
}

pub async fn dismiss_connection_alert(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(alert_id): Path<String>,
) -> Result<StatusCode, AppError> {
    state
        .lock_manager
        .dismiss_disconnect_alert(&session.profile_id, &alert_id)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn dismiss_all_connection_alerts(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
) -> Result<StatusCode, AppError> {
    state
        .lock_manager
        .dismiss_all_disconnect_alerts(&session.profile_id)
        .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct SchemaQueryParams {
    pub database: Option<String>,
}

pub async fn get_connection_schema(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Query(params): Query<SchemaQueryParams>,
) -> Result<Json<NormalizedSchema>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    if let Some(db) = params.database.filter(|d| !d.trim().is_empty()) {
        resolved.database_name = Some(db);
    }
    let connected = state.drivers.connect(&resolved).await?;
    let schema = connected.driver.introspect_schema(&id).await?;
    Ok(Json(schema))
}

#[derive(Deserialize)]
pub struct CreateDatabaseInput {
    pub name: String,
}

#[derive(Serialize)]
pub struct CreateDatabaseResult {
    pub database_name: String,
}

fn validate_database_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Database name must not be empty.".to_string(),
        ));
    }
    if trimmed.len() > 64 {
        return Err(AppError::Validation(
            "Database name must be 64 characters or fewer.".to_string(),
        ));
    }
    if trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(AppError::Validation(
            "Database name contains invalid control characters.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub async fn create_database(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<CreateDatabaseInput>,
) -> Result<(StatusCode, Json<CreateDatabaseResult>), AppError> {
    let resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "create database")?;

    if resolved.engine == EngineKind::Sqlite {
        return Err(AppError::Validation(
            "SQLite uses file-based databases; create a new SQLite connection with a new file path instead.".to_string(),
        ));
    }

    let db_name = validate_database_name(&input.name)?;
    let quoted = quote_ident(resolved.engine, &db_name);
    let sql = format!("CREATE DATABASE {quoted}");

    let connected = state.drivers.connect(&resolved).await?;
    connected.driver.execute_ddl(&sql).await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateDatabaseResult {
            database_name: db_name,
        }),
    ))
}

#[derive(Serialize)]
pub struct DatabaseActionResult {
    pub database_name: String,
    pub affected_count: usize,
    pub message: String,
}

#[derive(Deserialize)]
pub struct TableActionInput {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub table: String,
}

#[derive(Deserialize)]
pub struct RenameTableInput {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub new_name: String,
}

#[derive(Deserialize)]
pub struct SetAutoIncrementInput {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub table: String,
    pub column: Option<String>,
    pub next_value: i64,
}

#[derive(Serialize)]
pub struct TableActionResult {
    pub table: String,
    pub message: String,
}

fn validate_ident_name(raw: &str, label: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(format!("{label} must not be empty.")));
    }
    if trimmed.len() > 64 {
        return Err(AppError::Validation(format!(
            "{label} must be 64 characters or fewer."
        )));
    }
    if trimmed.chars().any(|c| c == '\0' || c.is_control()) {
        return Err(AppError::Validation(format!(
            "{label} contains invalid control characters."
        )));
    }
    Ok(trimmed.to_string())
}

fn is_protected_system_database(engine: EngineKind, db_name: &str, allow_postgres: bool) -> bool {
    let lower = db_name.to_ascii_lowercase();
    match engine {
        EngineKind::Postgres => {
            matches!(lower.as_str(), "template0" | "template1")
                || (!allow_postgres && lower == "postgres")
        }
        EngineKind::Mysql | EngineKind::Mariadb => matches!(
            lower.as_str(),
            "mysql" | "information_schema" | "performance_schema" | "sys"
        ),
        EngineKind::Sqlite => false,
    }
}

pub async fn drop_database(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path((id, db)): Path<(String, String)>,
) -> Result<Json<DatabaseActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "drop database")?;

    if resolved.engine == EngineKind::Sqlite {
        return Err(AppError::Validation(
            "SQLite uses file-based databases; delete the connection or file instead.".to_string(),
        ));
    }

    let db_name = validate_database_name(&db)?;
    if is_protected_system_database(resolved.engine, &db_name, false) {
        return Err(AppError::Validation(format!(
            "System database '{db_name}' cannot be dropped."
        )));
    }

    if resolved.engine == EngineKind::Postgres {
        resolved.database_name = Some("postgres".to_string());
    }

    let quoted = quote_ident(resolved.engine, &db_name);
    let sql = format!("DROP DATABASE {quoted}");
    let connected = state.drivers.connect(&resolved).await?;
    connected.driver.execute_ddl(&sql).await?;

    Ok(Json(DatabaseActionResult {
        database_name: db_name.clone(),
        affected_count: 1,
        message: format!("Dropped database '{db_name}'."),
    }))
}

pub async fn truncate_database(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path((id, db)): Path<(String, String)>,
) -> Result<Json<DatabaseActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "truncate database")?;

    let db_name = validate_database_name(&db)?;
    if is_protected_system_database(resolved.engine, &db_name, true) {
        return Err(AppError::Validation(format!(
            "System database '{db_name}' cannot be truncated."
        )));
    }
    if resolved.engine != EngineKind::Sqlite {
        resolved.database_name = Some(db_name.clone());
    }

    let connected = state.drivers.connect(&resolved).await?;
    let schema = connected.driver.introspect_schema(&id).await?;
    let count = connected.driver.truncate_all_tables(&schema).await?;

    Ok(Json(DatabaseActionResult {
        database_name: db_name.clone(),
        affected_count: count,
        message: format!("Truncated {count} table(s) in '{db_name}'."),
    }))
}

pub async fn empty_database(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path((id, db)): Path<(String, String)>,
) -> Result<Json<DatabaseActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "empty database")?;

    let db_name = validate_database_name(&db)?;
    if is_protected_system_database(resolved.engine, &db_name, true) {
        return Err(AppError::Validation(format!(
            "System database '{db_name}' cannot be emptied."
        )));
    }
    if resolved.engine != EngineKind::Sqlite {
        resolved.database_name = Some(db_name.clone());
    }

    let connected = state.drivers.connect(&resolved).await?;
    let schema = connected.driver.introspect_schema(&id).await?;
    let count = connected.driver.empty_database(&schema).await?;

    Ok(Json(DatabaseActionResult {
        database_name: db_name.clone(),
        affected_count: count,
        message: format!("Dropped {count} object(s) in '{db_name}'."),
    }))
}

pub async fn truncate_table(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<TableActionInput>,
) -> Result<Json<TableActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "truncate table")?;

    if let Some(db) = input.database.filter(|d| !d.trim().is_empty()) {
        if resolved.engine != EngineKind::Sqlite {
            resolved.database_name = Some(db);
        }
    }
    let table = validate_ident_name(&input.table, "Table name")?;
    let sql = DdlGenerator::build_truncate_table(resolved.engine, input.schema.as_deref(), &table);

    let connected = state.drivers.connect(&resolved).await?;
    connected.driver.execute_ddl(&sql).await?;

    Ok(Json(TableActionResult {
        table: table.clone(),
        message: format!("Truncated table '{table}'."),
    }))
}

pub async fn drop_table(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<TableActionInput>,
) -> Result<Json<TableActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "drop table")?;

    if let Some(db) = input.database.filter(|d| !d.trim().is_empty()) {
        if resolved.engine != EngineKind::Sqlite {
            resolved.database_name = Some(db);
        }
    }
    let table = validate_ident_name(&input.table, "Table name")?;
    let sql = DdlGenerator::build_drop_table(resolved.engine, input.schema.as_deref(), &table);

    let connected = state.drivers.connect(&resolved).await?;
    connected.driver.execute_ddl(&sql).await?;

    Ok(Json(TableActionResult {
        table: table.clone(),
        message: format!("Dropped table '{table}'."),
    }))
}

pub async fn rename_table(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<RenameTableInput>,
) -> Result<Json<TableActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "rename table")?;

    if let Some(db) = input.database.filter(|d| !d.trim().is_empty()) {
        if resolved.engine != EngineKind::Sqlite {
            resolved.database_name = Some(db);
        }
    }
    let table = validate_ident_name(&input.table, "Table name")?;
    let new_name = validate_ident_name(&input.new_name, "New table name")?;
    if table == new_name {
        return Err(AppError::Validation(
            "New table name must be different from the current name.".to_string(),
        ));
    }

    let q_old = quote_qualified(resolved.engine, input.schema.as_deref(), &table);
    let q_new = match resolved.engine {
        EngineKind::Postgres | EngineKind::Sqlite => quote_ident(resolved.engine, &new_name),
        EngineKind::Mysql | EngineKind::Mariadb => {
            quote_qualified(resolved.engine, input.schema.as_deref(), &new_name)
        }
    };
    let sql = format!("ALTER TABLE {q_old} RENAME TO {q_new}");

    let connected = state.drivers.connect(&resolved).await?;
    connected.driver.execute_ddl(&sql).await?;

    Ok(Json(TableActionResult {
        table: new_name.clone(),
        message: format!("Renamed table '{table}' to '{new_name}'."),
    }))
}

pub async fn set_table_auto_increment(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Path(id): Path<String>,
    Json(input): Json<SetAutoIncrementInput>,
) -> Result<Json<TableActionResult>, AppError> {
    let mut resolved = state
        .connections
        .with_vault(session.vault.clone())
        .get_resolved_for_profile(&session.profile_id, &id)
        .await?;
    enforce_writable_connection(&resolved.name, resolved.is_read_only, "set auto-increment")?;

    if let Some(db) = input.database.filter(|d| !d.trim().is_empty()) {
        if resolved.engine != EngineKind::Sqlite {
            resolved.database_name = Some(db);
        }
    }
    let table = validate_ident_name(&input.table, "Table name")?;
    if input.next_value < 1 {
        return Err(AppError::Validation(
            "Next auto-increment value must be >= 1.".to_string(),
        ));
    }

    let connected = state.drivers.connect(&resolved).await?;
    connected
        .driver
        .set_auto_increment(
            input.schema.as_deref(),
            &table,
            input.column.as_deref(),
            input.next_value,
        )
        .await?;

    Ok(Json(TableActionResult {
        table: table.clone(),
        message: format!(
            "Updated auto-increment for '{table}' to {}.",
            input.next_value
        ),
    }))
}

#[derive(Serialize, Deserialize)]
struct VaultExportPayload {
    version: u8,
    exported_at: String,
    profile_username: String,
    connections: Vec<VaultExportConnection>,
}

#[derive(Serialize, Deserialize)]
struct VaultExportConnection {
    name: String,
    engine: EngineKind,
    host: Option<String>,
    port: Option<u16>,
    database_name: Option<String>,
    sqlite_path: Option<String>,
    username: Option<String>,
    password: Option<String>,
    ssl_mode: String,
    ssl_ca_pem: Option<String>,
    ssl_client_cert_pem: Option<String>,
    ssl_client_key_pem: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<u16>,
    ssh_username: Option<String>,
    ssh_auth_kind: Option<String>,
    ssh_password: Option<String>,
    ssh_private_key: Option<String>,
    ssh_passphrase: Option<String>,
    is_read_only: bool,
    #[serde(default)]
    timezone: Option<String>,
}

#[derive(Deserialize)]
pub struct ExportVaultRequest {
    pub pin: String,
    pub backup_passphrase: String,
}

pub async fn export_connections_vault(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<ExportVaultRequest>,
) -> Result<impl IntoResponse, AppError> {
    state
        .lock_manager
        .verify_pin_for_profile(&session.profile_id, &req.pin)
        .await?;

    if req.backup_passphrase.chars().count() < 6 {
        return Err(AppError::Validation(
            "Backup passphrase must be at least 6 characters".into(),
        ));
    }

    let resolved = state
        .connections
        .with_vault(session.vault.clone())
        .list_resolved_for_profile(&session.profile_id)
        .await?;

    let payload = VaultExportPayload {
        version: 1,
        exported_at: chrono::Utc::now().to_rfc3339(),
        profile_username: session.username.clone(),
        connections: resolved
            .into_iter()
            .map(|c| VaultExportConnection {
                name: c.name,
                engine: c.engine,
                host: c.host,
                port: c.port,
                database_name: c.database_name,
                sqlite_path: c.sqlite_path,
                username: c.username,
                password: c.password,
                ssl_mode: c.ssl_mode,
                ssl_ca_pem: c.ssl_ca_pem,
                ssl_client_cert_pem: c.ssl_client_cert_pem,
                ssl_client_key_pem: c.ssl_client_key_pem,
                ssh_enabled: c.ssh_enabled,
                ssh_host: c.ssh_host,
                ssh_port: c.ssh_port,
                ssh_username: c.ssh_username,
                ssh_auth_kind: c.ssh_auth_kind,
                ssh_password: c.ssh_password,
                ssh_private_key: c.ssh_private_key,
                ssh_passphrase: c.ssh_passphrase,
                is_read_only: c.is_read_only,
                timezone: c.timezone,
            })
            .collect(),
    };

    let json_bytes = serde_json::to_vec(&payload)
        .map_err(|e| AppError::Internal(format!("failed to serialize vault export: {e}")))?;
    let encrypted = encrypt_vault_export(&req.backup_passphrase, &json_bytes)?;

    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"otdb-connections.otdb-vault\"",
        ),
    ];

    Ok((StatusCode::OK, headers, Body::from(encrypted)))
}

#[derive(Deserialize)]
pub struct PreviewVaultRequest {
    pub backup_passphrase: String,
    pub file_base64: String,
}

#[derive(Serialize)]
pub struct VaultPreviewConnection {
    pub name: String,
    pub engine: EngineKind,
    pub host: Option<String>,
    pub database_name: Option<String>,
    pub already_exists: bool,
}

#[derive(Serialize)]
pub struct PreviewVaultResponse {
    pub exported_at: String,
    pub profile_username: String,
    pub total_count: usize,
    pub connections: Vec<VaultPreviewConnection>,
}

pub async fn preview_connections_vault(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<PreviewVaultRequest>,
) -> Result<Json<PreviewVaultResponse>, AppError> {
    let payload = decode_and_decrypt_vault(&req.backup_passphrase, &req.file_base64)?;
    let existing = state
        .connections
        .with_vault(session.vault.clone())
        .list_for_profile(&session.profile_id)
        .await?;

    let existing_names: std::collections::HashSet<String> = existing
        .into_iter()
        .map(|c| c.name.to_lowercase())
        .collect();

    let connections: Vec<VaultPreviewConnection> = payload
        .connections
        .iter()
        .map(|c| VaultPreviewConnection {
            name: c.name.clone(),
            engine: c.engine,
            host: c.host.clone(),
            database_name: c.database_name.clone(),
            already_exists: existing_names.contains(&c.name.to_lowercase()),
        })
        .collect();

    Ok(Json(PreviewVaultResponse {
        exported_at: payload.exported_at,
        profile_username: payload.profile_username,
        total_count: connections.len(),
        connections,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultConflictMode {
    Skip,
    Overwrite,
    Copy,
}

#[derive(Deserialize)]
pub struct RestoreVaultRequest {
    pub backup_passphrase: String,
    pub file_base64: String,
    pub conflict_mode: VaultConflictMode,
}

#[derive(Serialize)]
pub struct RestoreVaultResponse {
    pub imported_count: usize,
    pub skipped_count: usize,
    pub updated_count: usize,
}

pub async fn restore_connections_vault(
    State(state): State<AppState>,
    Extension(session): Extension<UnlockedSession>,
    Json(req): Json<RestoreVaultRequest>,
) -> Result<Json<RestoreVaultResponse>, AppError> {
    let payload = decode_and_decrypt_vault(&req.backup_passphrase, &req.file_base64)?;
    let repo = state.connections.with_vault(session.vault.clone());
    let existing = repo.list_for_profile(&session.profile_id).await?;
    let mut existing_by_name: std::collections::HashMap<String, String> = existing
        .into_iter()
        .map(|c| (c.name.to_lowercase(), c.id))
        .collect();

    let mut imported_count = 0usize;
    let mut skipped_count = 0usize;
    let mut updated_count = 0usize;

    for conn in payload.connections {
        let key = conn.name.to_lowercase();
        if let Some(existing_id) = existing_by_name.get(&key).cloned() {
            match req.conflict_mode {
                VaultConflictMode::Skip => {
                    skipped_count += 1;
                    continue;
                }
                VaultConflictMode::Overwrite => {
                    repo.update_for_profile(
                        &session.profile_id,
                        &existing_id,
                        UpdateConnectionInput {
                            name: conn.name,
                            engine: conn.engine,
                            host: conn.host,
                            port: conn.port,
                            database_name: conn.database_name,
                            sqlite_path: conn.sqlite_path,
                            username: conn.username,
                            password: conn.password,
                            clear_password: false,
                            ssl_mode: conn.ssl_mode,
                            ssl_ca_pem: conn.ssl_ca_pem,
                            ssl_client_cert_pem: conn.ssl_client_cert_pem,
                            ssl_client_key_pem: conn.ssl_client_key_pem,
                            clear_ssl_client_key: false,
                            ssh_enabled: conn.ssh_enabled,
                            ssh_host: conn.ssh_host,
                            ssh_port: conn.ssh_port,
                            ssh_username: conn.ssh_username,
                            ssh_auth_kind: conn.ssh_auth_kind,
                            ssh_password: conn.ssh_password,
                            clear_ssh_password: false,
                            ssh_private_key: conn.ssh_private_key,
                            clear_ssh_private_key: false,
                            ssh_passphrase: conn.ssh_passphrase,
                            clear_ssh_passphrase: false,
                            clear_ssh_host_key: false,
                            is_read_only: conn.is_read_only,
                            color_tag: None,
                            timezone: conn.timezone,
                        },
                    )
                    .await?;
                    updated_count += 1;
                    continue;
                }
                VaultConflictMode::Copy => {
                    let copy_name = format!("{} (restored)", conn.name);
                    let created = repo
                        .create_for_profile(
                            &session.profile_id,
                            CreateConnectionInput {
                                name: copy_name.clone(),
                                engine: conn.engine,
                                host: conn.host,
                                port: conn.port,
                                database_name: conn.database_name,
                                sqlite_path: conn.sqlite_path,
                                username: conn.username,
                                password: conn.password,
                                ssl_mode: conn.ssl_mode,
                                ssl_ca_pem: conn.ssl_ca_pem,
                                ssl_client_cert_pem: conn.ssl_client_cert_pem,
                                ssl_client_key_pem: conn.ssl_client_key_pem,
                                ssh_enabled: conn.ssh_enabled,
                                ssh_host: conn.ssh_host,
                                ssh_port: conn.ssh_port,
                                ssh_username: conn.ssh_username,
                                ssh_auth_kind: conn.ssh_auth_kind,
                                ssh_password: conn.ssh_password,
                                ssh_private_key: conn.ssh_private_key,
                                ssh_passphrase: conn.ssh_passphrase,
                                is_read_only: conn.is_read_only,
                                color_tag: None,
                                timezone: conn.timezone,
                            },
                        )
                        .await?;
                    existing_by_name.insert(copy_name.to_lowercase(), created.id);
                    imported_count += 1;
                    continue;
                }
            }
        }

        let created = repo
            .create_for_profile(
                &session.profile_id,
                CreateConnectionInput {
                    name: conn.name.clone(),
                    engine: conn.engine,
                    host: conn.host,
                    port: conn.port,
                    database_name: conn.database_name,
                    sqlite_path: conn.sqlite_path,
                    username: conn.username,
                    password: conn.password,
                    ssl_mode: conn.ssl_mode,
                    ssl_ca_pem: conn.ssl_ca_pem,
                    ssl_client_cert_pem: conn.ssl_client_cert_pem,
                    ssl_client_key_pem: conn.ssl_client_key_pem,
                    ssh_enabled: conn.ssh_enabled,
                    ssh_host: conn.ssh_host,
                    ssh_port: conn.ssh_port,
                    ssh_username: conn.ssh_username,
                    ssh_auth_kind: conn.ssh_auth_kind,
                    ssh_password: conn.ssh_password,
                    ssh_private_key: conn.ssh_private_key,
                    ssh_passphrase: conn.ssh_passphrase,
                    is_read_only: conn.is_read_only,
                    color_tag: None,
                    timezone: conn.timezone,
                },
            )
            .await?;
        existing_by_name.insert(conn.name.to_lowercase(), created.id);
        imported_count += 1;
    }

    Ok(Json(RestoreVaultResponse {
        imported_count,
        skipped_count,
        updated_count,
    }))
}

fn decode_and_decrypt_vault(
    passphrase: &str,
    file_base64: &str,
) -> Result<VaultExportPayload, AppError> {
    let raw = BASE64_STANDARD.decode(file_base64.trim()).map_err(|_| {
        AppError::Validation("Invalid base64 encoding in uploaded vault file".into())
    })?;
    let decrypted = decrypt_vault_export(passphrase, &raw)?;
    serde_json::from_slice(&decrypted)
        .map_err(|e| AppError::Validation(format!("Invalid vault payload structure: {e}")))
}

#[cfg(test)]
mod tests {
    use super::{is_protected_system_database, validate_database_name, validate_ident_name};
    use crate::core::schema::EngineKind;

    #[test]
    fn validate_database_name_accepts_valid_and_trims() {
        assert_eq!(
            validate_database_name("  analytics_db ").unwrap(),
            "analytics_db"
        );
    }

    #[test]
    fn validate_database_name_rejects_empty_long_and_control_chars() {
        assert!(validate_database_name("   ").is_err());
        assert!(validate_database_name(&"a".repeat(65)).is_err());
        assert!(validate_database_name("bad\0name").is_err());
    }

    #[test]
    fn validate_ident_name_checks_boundaries() {
        assert_eq!(validate_ident_name(" users ", "Table").unwrap(), "users");
        assert!(validate_ident_name("", "Table").is_err());
        assert!(validate_ident_name("bad\nname", "Table").is_err());
    }

    #[test]
    fn protected_system_databases_are_blocked() {
        assert!(is_protected_system_database(
            EngineKind::Postgres,
            "postgres",
            false
        ));
        assert!(!is_protected_system_database(
            EngineKind::Postgres,
            "postgres",
            true
        ));
        assert!(is_protected_system_database(
            EngineKind::Postgres,
            "template1",
            true
        ));
        assert!(is_protected_system_database(
            EngineKind::Mysql,
            "information_schema",
            true
        ));
        assert!(is_protected_system_database(
            EngineKind::Mariadb,
            "mysql",
            false
        ));
        assert!(!is_protected_system_database(
            EngineKind::Mysql,
            "app_db",
            false
        ));
    }
}
