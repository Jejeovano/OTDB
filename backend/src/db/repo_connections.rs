use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use uuid::Uuid;

use crate::{
    core::schema::EngineKind,
    error::AppError,
    security::{crypto::CredentialVault, request_guard::SqlitePathPolicy},
};

/// Public API representation of a connection profile (never includes decrypted or raw secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionPublic {
    pub id: String,
    pub name: String,
    pub engine: EngineKind,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database_name: Option<String>,
    pub sqlite_path: Option<String>,
    pub username: Option<String>,
    pub has_password: bool,
    pub ssl_mode: String,
    pub ssl_ca_pem: Option<String>,
    pub ssl_client_cert_pem: Option<String>,
    pub has_ssl_client_key: bool,
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<u16>,
    pub ssh_username: Option<String>,
    pub ssh_auth_kind: Option<String>,
    pub has_ssh_password: bool,
    pub has_ssh_private_key: bool,
    pub has_ssh_passphrase: bool,
    pub ssh_host_key_sha256: Option<String>,
    pub is_read_only: bool,
    pub color_tag: Option<String>,
    pub timezone: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub tested_in_session: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Returns true when the host targets the local machine (`localhost` or `127.0.0.1`).
pub fn is_localhost_host(host: Option<&str>) -> bool {
    let Some(raw) = host else {
        return false;
    };
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1"
    )
}

/// Internal connection profile with decrypted secrets (only materialized in memory for active driver calls).
#[derive(Clone)]
#[allow(dead_code)]
pub struct ResolvedConnection {
    pub id: String,
    pub name: String,
    pub engine: EngineKind,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database_name: Option<String>,
    pub sqlite_path: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub ssl_mode: String,
    pub ssl_ca_pem: Option<String>,
    pub ssl_client_cert_pem: Option<String>,
    pub ssl_client_key_pem: Option<String>,
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<u16>,
    pub ssh_username: Option<String>,
    pub ssh_auth_kind: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_private_key: Option<String>,
    pub ssh_passphrase: Option<String>,
    pub ssh_host_key_sha256: Option<String>,
    pub is_read_only: bool,
    pub timezone: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateConnectionInput {
    pub name: String,
    pub engine: EngineKind,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database_name: Option<String>,
    pub sqlite_path: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default = "default_ssl_mode")]
    pub ssl_mode: String,
    pub ssl_ca_pem: Option<String>,
    pub ssl_client_cert_pem: Option<String>,
    pub ssl_client_key_pem: Option<String>,
    #[serde(default)]
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<u16>,
    pub ssh_username: Option<String>,
    pub ssh_auth_kind: Option<String>,
    pub ssh_password: Option<String>,
    pub ssh_private_key: Option<String>,
    pub ssh_passphrase: Option<String>,
    #[serde(default)]
    pub is_read_only: bool,
    pub color_tag: Option<String>,
    pub timezone: Option<String>,
}

/// Update payload preserving existing encrypted secrets when optional secret fields are omitted (`None`) or empty.
#[derive(Debug, Deserialize)]
pub struct UpdateConnectionInput {
    pub name: String,
    pub engine: EngineKind,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database_name: Option<String>,
    pub sqlite_path: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    #[serde(default = "default_ssl_mode")]
    pub ssl_mode: String,
    pub ssl_ca_pem: Option<String>,
    pub ssl_client_cert_pem: Option<String>,
    pub ssl_client_key_pem: Option<String>,
    #[serde(default)]
    pub clear_ssl_client_key: bool,
    #[serde(default)]
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<u16>,
    pub ssh_username: Option<String>,
    pub ssh_auth_kind: Option<String>,
    pub ssh_password: Option<String>,
    #[serde(default)]
    pub clear_ssh_password: bool,
    pub ssh_private_key: Option<String>,
    #[serde(default)]
    pub clear_ssh_private_key: bool,
    pub ssh_passphrase: Option<String>,
    #[serde(default)]
    pub clear_ssh_passphrase: bool,
    #[serde(default)]
    pub clear_ssh_host_key: bool,
    #[serde(default)]
    pub is_read_only: bool,
    pub color_tag: Option<String>,
    pub timezone: Option<String>,
}

fn default_ssl_mode() -> String {
    "prefer".to_string()
}

#[derive(FromRow)]
struct ConnectionRow {
    id: String,
    name: String,
    engine: String,
    host: Option<String>,
    port: Option<i64>,
    database_name: Option<String>,
    sqlite_path: Option<String>,
    username: Option<String>,
    encrypted_password: Option<Vec<u8>>,
    ssl_mode: String,
    ssl_ca_pem: Option<String>,
    ssl_client_cert_pem: Option<String>,
    encrypted_ssl_client_key: Option<Vec<u8>>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i64>,
    ssh_username: Option<String>,
    ssh_auth_kind: Option<String>,
    encrypted_ssh_password: Option<Vec<u8>>,
    encrypted_ssh_private_key: Option<Vec<u8>>,
    encrypted_ssh_passphrase: Option<Vec<u8>>,
    ssh_host_key_sha256: Option<String>,
    is_read_only: bool,
    color_tag: Option<String>,
    timezone: Option<String>,
    sort_order: i64,
    created_at: String,
    updated_at: String,
}

impl ConnectionRow {
    fn into_public(self, vault: &CredentialVault) -> Result<ConnectionPublic, AppError> {
        let engine = EngineKind::parse(&self.engine)?;
        Ok(ConnectionPublic {
            id: self.id,
            name: vault.decrypt_string_b64(&self.name)?,
            engine,
            host: decrypt_str_opt(vault, self.host.as_deref())?,
            port: self.port.map(|p| p as u16),
            database_name: decrypt_str_opt(vault, self.database_name.as_deref())?,
            sqlite_path: decrypt_str_opt(vault, self.sqlite_path.as_deref())?,
            username: decrypt_str_opt(vault, self.username.as_deref())?,
            has_password: self.encrypted_password.is_some(),
            ssl_mode: self.ssl_mode,
            ssl_ca_pem: self.ssl_ca_pem,
            ssl_client_cert_pem: self.ssl_client_cert_pem,
            has_ssl_client_key: self.encrypted_ssl_client_key.is_some(),
            ssh_enabled: self.ssh_enabled,
            ssh_host: decrypt_str_opt(vault, self.ssh_host.as_deref())?,
            ssh_port: self.ssh_port.map(|p| p as u16),
            ssh_username: decrypt_str_opt(vault, self.ssh_username.as_deref())?,
            ssh_auth_kind: self.ssh_auth_kind,
            has_ssh_password: self.encrypted_ssh_password.is_some(),
            has_ssh_private_key: self.encrypted_ssh_private_key.is_some(),
            has_ssh_passphrase: self.encrypted_ssh_passphrase.is_some(),
            ssh_host_key_sha256: self.ssh_host_key_sha256,
            is_read_only: self.is_read_only,
            color_tag: self.color_tag,
            timezone: self.timezone,
            sort_order: self.sort_order,
            tested_in_session: false,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }

    fn decrypt_into_resolved(
        self,
        vault: &CredentialVault,
    ) -> Result<ResolvedConnection, AppError> {
        let engine = EngineKind::parse(&self.engine)?;
        Ok(ResolvedConnection {
            id: self.id,
            name: vault.decrypt_string_b64(&self.name)?,
            engine,
            host: decrypt_str_opt(vault, self.host.as_deref())?,
            port: self.port.map(|p| p as u16),
            database_name: decrypt_str_opt(vault, self.database_name.as_deref())?,
            sqlite_path: decrypt_str_opt(vault, self.sqlite_path.as_deref())?,
            username: decrypt_str_opt(vault, self.username.as_deref())?,
            password: decrypt_opt(vault, self.encrypted_password.as_deref())?,
            ssl_mode: self.ssl_mode,
            ssl_ca_pem: self.ssl_ca_pem,
            ssl_client_cert_pem: self.ssl_client_cert_pem,
            ssl_client_key_pem: decrypt_opt(vault, self.encrypted_ssl_client_key.as_deref())?,
            ssh_enabled: self.ssh_enabled,
            ssh_host: decrypt_str_opt(vault, self.ssh_host.as_deref())?,
            ssh_port: self.ssh_port.map(|p| p as u16),
            ssh_username: decrypt_str_opt(vault, self.ssh_username.as_deref())?,
            ssh_auth_kind: self.ssh_auth_kind,
            ssh_password: decrypt_opt(vault, self.encrypted_ssh_password.as_deref())?,
            ssh_private_key: decrypt_opt(vault, self.encrypted_ssh_private_key.as_deref())?,
            ssh_passphrase: decrypt_opt(vault, self.encrypted_ssh_passphrase.as_deref())?,
            ssh_host_key_sha256: self.ssh_host_key_sha256,
            is_read_only: self.is_read_only,
            timezone: self.timezone,
        })
    }
}

fn encrypt_str_opt(vault: &CredentialVault, val: Option<&str>) -> Result<Option<String>, AppError> {
    match val {
        Some(s) if !s.is_empty() => Ok(Some(vault.encrypt_string_b64(s)?)),
        Some(_) => Ok(Some(String::new())),
        None => Ok(None),
    }
}

fn decrypt_str_opt(vault: &CredentialVault, val: Option<&str>) -> Result<Option<String>, AppError> {
    match val {
        Some(s) if !s.is_empty() => Ok(Some(vault.decrypt_string_b64(s)?)),
        Some(_) => Ok(Some(String::new())),
        None => Ok(None),
    }
}

fn encrypt_opt(vault: &CredentialVault, val: Option<&str>) -> Result<Option<Vec<u8>>, AppError> {
    match val {
        Some(s) if !s.is_empty() => Ok(Some(vault.encrypt(s.as_bytes())?)),
        _ => Ok(None),
    }
}

fn decrypt_opt(vault: &CredentialVault, blob: Option<&[u8]>) -> Result<Option<String>, AppError> {
    match blob {
        Some(b) => Ok(Some(vault.decrypt_utf8(b)?.to_string())),
        None => Ok(None),
    }
}

fn merge_secret(
    vault: &CredentialVault,
    existing: Option<Vec<u8>>,
    incoming: Option<&str>,
    clear: bool,
) -> Result<Option<Vec<u8>>, AppError> {
    if clear {
        return Ok(None);
    }
    match incoming {
        Some(s) if !s.is_empty() => Ok(Some(vault.encrypt(s.as_bytes())?)),
        _ => Ok(existing),
    }
}

#[derive(Clone)]
pub struct ConnectionRepo {
    pool: SqlitePool,
    vault: CredentialVault,
    sqlite_policy: SqlitePathPolicy,
}

impl ConnectionRepo {
    pub fn new(pool: SqlitePool, vault: CredentialVault, sqlite_policy: SqlitePathPolicy) -> Self {
        Self {
            pool,
            vault,
            sqlite_policy,
        }
    }

    pub fn with_vault(&self, vault: CredentialVault) -> Self {
        Self {
            pool: self.pool.clone(),
            vault,
            sqlite_policy: self.sqlite_policy.clone(),
        }
    }

    pub async fn list_for_profile(
        &self,
        profile_id: &str,
    ) -> Result<Vec<ConnectionPublic>, AppError> {
        let rows: Vec<ConnectionRow> = sqlx::query_as(
            "SELECT * FROM connections WHERE profile_id = ?1 ORDER BY sort_order ASC, updated_at DESC, name ASC",
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;

        let mut items: Vec<ConnectionPublic> = rows
            .into_iter()
            .map(|r| r.into_public(&self.vault))
            .collect::<Result<Vec<_>, _>>()?;
        items.sort_by_key(|c| !is_localhost_host(c.host.as_deref()));
        Ok(items)
    }

    pub async fn list_resolved_for_profile(
        &self,
        profile_id: &str,
    ) -> Result<Vec<ResolvedConnection>, AppError> {
        let rows: Vec<ConnectionRow> = sqlx::query_as(
            "SELECT * FROM connections WHERE profile_id = ?1 ORDER BY sort_order ASC, updated_at DESC, name ASC",
        )
        .bind(profile_id)
        .fetch_all(&self.pool)
        .await?;

        let mut items: Vec<ResolvedConnection> = rows
            .into_iter()
            .map(|r| r.decrypt_into_resolved(&self.vault))
            .collect::<Result<Vec<_>, _>>()?;
        items.sort_by_key(|c| !is_localhost_host(c.host.as_deref()));
        Ok(items)
    }

    pub async fn reorder_for_profile(
        &self,
        profile_id: &str,
        ordered_ids: &[String],
    ) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await?;
        for (idx, id) in ordered_ids.iter().enumerate() {
            sqlx::query("UPDATE connections SET sort_order = ?1 WHERE id = ?2 AND profile_id = ?3")
                .bind(idx as i64)
                .bind(id)
                .bind(profile_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_public_for_profile(
        &self,
        profile_id: &str,
        id: &str,
    ) -> Result<ConnectionPublic, AppError> {
        let row: Option<ConnectionRow> =
            sqlx::query_as("SELECT * FROM connections WHERE id = ?1 AND profile_id = ?2")
                .bind(id)
                .bind(profile_id)
                .fetch_optional(&self.pool)
                .await?;

        row.ok_or_else(|| AppError::NotFound(format!("connection '{id}'")))?
            .into_public(&self.vault)
    }

    pub async fn get_resolved_for_profile(
        &self,
        profile_id: &str,
        id: &str,
    ) -> Result<ResolvedConnection, AppError> {
        let row: Option<ConnectionRow> =
            sqlx::query_as("SELECT * FROM connections WHERE id = ?1 AND profile_id = ?2")
                .bind(id)
                .bind(profile_id)
                .fetch_optional(&self.pool)
                .await?;

        row.ok_or_else(|| AppError::NotFound(format!("connection '{id}'")))?
            .decrypt_into_resolved(&self.vault)
    }

    pub async fn get_resolved(&self, id: &str) -> Result<ResolvedConnection, AppError> {
        let row: Option<ConnectionRow> = sqlx::query_as("SELECT * FROM connections WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        row.ok_or_else(|| AppError::NotFound(format!("connection '{id}'")))?
            .decrypt_into_resolved(&self.vault)
    }

    pub async fn create_for_profile(
        &self,
        profile_id: &str,
        input: CreateConnectionInput,
    ) -> Result<ConnectionPublic, AppError> {
        validate_connection_fields(
            input.engine,
            input.host.as_deref(),
            input.sqlite_path.as_deref(),
            &self.sqlite_policy,
        )?;
        let timezone = normalize_and_validate_timezone(input.timezone.as_deref())?;

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let enc_name = self.vault.encrypt_string_b64(input.name.trim())?;
        let enc_host = encrypt_str_opt(&self.vault, input.host.as_deref())?;
        let enc_db = encrypt_str_opt(&self.vault, input.database_name.as_deref())?;
        let enc_sqlite = encrypt_str_opt(&self.vault, input.sqlite_path.as_deref())?;
        let enc_user = encrypt_str_opt(&self.vault, input.username.as_deref())?;
        let enc_ssh_host = encrypt_str_opt(&self.vault, input.ssh_host.as_deref())?;
        let enc_ssh_user = encrypt_str_opt(&self.vault, input.ssh_username.as_deref())?;

        let enc_pw = encrypt_opt(&self.vault, input.password.as_deref())?;
        let enc_ssl_key = encrypt_opt(&self.vault, input.ssl_client_key_pem.as_deref())?;
        let enc_ssh_pw = encrypt_opt(&self.vault, input.ssh_password.as_deref())?;
        let enc_ssh_key = encrypt_opt(&self.vault, input.ssh_private_key.as_deref())?;
        let enc_ssh_pass = encrypt_opt(&self.vault, input.ssh_passphrase.as_deref())?;

        sqlx::query(
            "INSERT INTO connections (
                id, profile_id, name, engine, host, port, database_name, sqlite_path, username,
                encrypted_password, ssl_mode, ssl_ca_pem, ssl_client_cert_pem, encrypted_ssl_client_key,
                ssh_enabled, ssh_host, ssh_port, ssh_username, ssh_auth_kind,
                encrypted_ssh_password, encrypted_ssh_private_key, encrypted_ssh_passphrase,
                is_read_only, color_tag, timezone, created_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                ?10, ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18, ?19,
                ?20, ?21, ?22,
                ?23, ?24, ?25, ?26, ?27
             )",
        )
        .bind(&id)
        .bind(profile_id)
        .bind(&enc_name)
        .bind(input.engine.as_str())
        .bind(&enc_host)
        .bind(input.port.map(|p| p as i64))
        .bind(&enc_db)
        .bind(&enc_sqlite)
        .bind(&enc_user)
        .bind(enc_pw)
        .bind(&input.ssl_mode)
        .bind(&input.ssl_ca_pem)
        .bind(&input.ssl_client_cert_pem)
        .bind(enc_ssl_key)
        .bind(input.ssh_enabled)
        .bind(&enc_ssh_host)
        .bind(input.ssh_port.map(|p| p as i64))
        .bind(&enc_ssh_user)
        .bind(&input.ssh_auth_kind)
        .bind(enc_ssh_pw)
        .bind(enc_ssh_key)
        .bind(enc_ssh_pass)
        .bind(input.is_read_only)
        .bind(&input.color_tag)
        .bind(&timezone)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        self.get_public_for_profile(profile_id, &id).await
    }

    pub async fn update_for_profile(
        &self,
        profile_id: &str,
        id: &str,
        input: UpdateConnectionInput,
    ) -> Result<ConnectionPublic, AppError> {
        validate_connection_fields(
            input.engine,
            input.host.as_deref(),
            input.sqlite_path.as_deref(),
            &self.sqlite_policy,
        )?;
        let timezone = normalize_and_validate_timezone(input.timezone.as_deref())?;

        let existing: ConnectionRow =
            sqlx::query_as("SELECT * FROM connections WHERE id = ?1 AND profile_id = ?2")
                .bind(id)
                .bind(profile_id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or_else(|| AppError::NotFound(format!("connection '{id}'")))?;

        let enc_name = self.vault.encrypt_string_b64(input.name.trim())?;
        let enc_host = encrypt_str_opt(&self.vault, input.host.as_deref())?;
        let enc_db = encrypt_str_opt(&self.vault, input.database_name.as_deref())?;
        let enc_sqlite = encrypt_str_opt(&self.vault, input.sqlite_path.as_deref())?;
        let enc_user = encrypt_str_opt(&self.vault, input.username.as_deref())?;
        let enc_ssh_host = encrypt_str_opt(&self.vault, input.ssh_host.as_deref())?;
        let enc_ssh_user = encrypt_str_opt(&self.vault, input.ssh_username.as_deref())?;

        let enc_pw = merge_secret(
            &self.vault,
            existing.encrypted_password,
            input.password.as_deref(),
            input.clear_password,
        )?;
        let enc_ssl_key = merge_secret(
            &self.vault,
            existing.encrypted_ssl_client_key,
            input.ssl_client_key_pem.as_deref(),
            input.clear_ssl_client_key,
        )?;
        let enc_ssh_pw = merge_secret(
            &self.vault,
            existing.encrypted_ssh_password,
            input.ssh_password.as_deref(),
            input.clear_ssh_password,
        )?;
        let enc_ssh_key = merge_secret(
            &self.vault,
            existing.encrypted_ssh_private_key,
            input.ssh_private_key.as_deref(),
            input.clear_ssh_private_key,
        )?;
        let enc_ssh_pass = merge_secret(
            &self.vault,
            existing.encrypted_ssh_passphrase,
            input.ssh_passphrase.as_deref(),
            input.clear_ssh_passphrase,
        )?;

        let existing_ssh_host = decrypt_str_opt(&self.vault, existing.ssh_host.as_deref())?;
        let ssh_endpoint_changed = existing_ssh_host != input.ssh_host
            || existing.ssh_port != input.ssh_port.map(|p| p as i64);
        let next_ssh_host_key =
            if input.clear_ssh_host_key || !input.ssh_enabled || ssh_endpoint_changed {
                None
            } else {
                existing.ssh_host_key_sha256
            };

        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE connections SET
                name = ?1, engine = ?2, host = ?3, port = ?4, database_name = ?5,
                sqlite_path = ?6, username = ?7, encrypted_password = ?8,
                ssl_mode = ?9, ssl_ca_pem = ?10, ssl_client_cert_pem = ?11, encrypted_ssl_client_key = ?12,
                ssh_enabled = ?13, ssh_host = ?14, ssh_port = ?15, ssh_username = ?16, ssh_auth_kind = ?17,
                encrypted_ssh_password = ?18, encrypted_ssh_private_key = ?19, encrypted_ssh_passphrase = ?20,
                ssh_host_key_sha256 = ?21,
                is_read_only = ?22, color_tag = ?23, timezone = ?24, updated_at = ?25
             WHERE id = ?26 AND profile_id = ?27",
        )
        .bind(&enc_name)
        .bind(input.engine.as_str())
        .bind(&enc_host)
        .bind(input.port.map(|p| p as i64))
        .bind(&enc_db)
        .bind(&enc_sqlite)
        .bind(&enc_user)
        .bind(enc_pw)
        .bind(&input.ssl_mode)
        .bind(&input.ssl_ca_pem)
        .bind(&input.ssl_client_cert_pem)
        .bind(enc_ssl_key)
        .bind(input.ssh_enabled)
        .bind(&enc_ssh_host)
        .bind(input.ssh_port.map(|p| p as i64))
        .bind(&enc_ssh_user)
        .bind(&input.ssh_auth_kind)
        .bind(enc_ssh_pw)
        .bind(enc_ssh_key)
        .bind(enc_ssh_pass)
        .bind(&next_ssh_host_key)
        .bind(input.is_read_only)
        .bind(&input.color_tag)
        .bind(&timezone)
        .bind(&now)
        .bind(id)
        .bind(profile_id)
        .execute(&self.pool)
        .await?;

        self.get_public_for_profile(profile_id, id).await
    }

    pub async fn delete_for_profile(&self, profile_id: &str, id: &str) -> Result<(), AppError> {
        let res = sqlx::query("DELETE FROM connections WHERE id = ?1 AND profile_id = ?2")
            .bind(id)
            .bind(profile_id)
            .execute(&self.pool)
            .await?;

        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!("connection '{id}'")));
        }
        Ok(())
    }
}

fn validate_connection_fields(
    engine: EngineKind,
    host: Option<&str>,
    sqlite_path: Option<&str>,
    sqlite_policy: &SqlitePathPolicy,
) -> Result<(), AppError> {
    match engine {
        EngineKind::Sqlite => {
            let path = sqlite_path.ok_or_else(|| {
                AppError::Validation("SQLite connections require 'sqlite_path'".into())
            })?;
            sqlite_policy.validate(path)?;
        }
        EngineKind::Postgres | EngineKind::Mysql | EngineKind::Mariadb => {
            if host.map(|s| s.trim().is_empty()).unwrap_or(true) {
                return Err(AppError::Validation(format!(
                    "{} connections require 'host'",
                    engine.as_str()
                )));
            }
        }
    }
    Ok(())
}

/// Normalizes and validates an optional session timezone string (e.g. `UTC`, `Asia/Jakarta`, `+07:00`).
pub fn normalize_and_validate_timezone(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.len() > 64 {
        return Err(AppError::Validation(
            "Timezone must be at most 64 characters".into(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '/' | '+' | '-' | ':'))
    {
        return Err(AppError::Validation(
            "Timezone contains invalid characters; use IANA names (e.g. Asia/Jakarta) or UTC offsets (e.g. +07:00)".into(),
        ));
    }
    Ok(Some(trimmed.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localhost_detection_matches_localhost_and_loopback_ipv4() {
        assert!(is_localhost_host(Some("localhost")));
        assert!(is_localhost_host(Some("  LocalHost ")));
        assert!(is_localhost_host(Some("127.0.0.1")));
        assert!(is_localhost_host(Some(" 127.0.0.1 ")));
        assert!(!is_localhost_host(Some("192.168.1.10")));
        assert!(!is_localhost_host(Some("db.example.com")));
        assert!(!is_localhost_host(None));
    }

    #[test]
    fn localhost_sort_keeps_local_connections_first_stably() {
        let mut hosts = vec![
            Some("prod.example.com"),
            Some("127.0.0.1"),
            Some("staging.example.com"),
            Some("localhost"),
            None,
        ];
        hosts.sort_by_key(|h| !is_localhost_host(*h));
        assert_eq!(
            hosts,
            vec![
                Some("127.0.0.1"),
                Some("localhost"),
                Some("prod.example.com"),
                Some("staging.example.com"),
                None,
            ]
        );
    }
}
