use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::Utc;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use tokio::sync::{RwLock, Semaphore};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    db::meta::wipe_profile_data,
    error::AppError,
    security::crypto::{
        compute_pin_verifier, derive_kek_pbkdf2, generate_dek, generate_salt, unwrap_dek,
        verify_pin_tag, wrap_dek, CredentialVault, PBKDF2_ITERATIONS,
    },
};

pub const SESSION_COOKIE_NAME: &str = "otdb_session";
const MIN_PIN_LEN: usize = 6;
const MIN_MAX_ATTEMPTS: i64 = 3;
const MAX_MAX_ATTEMPTS: i64 = 20;

#[derive(Clone)]
pub struct UnlockedSession {
    pub profile_id: String,
    pub username: String,
    pub vault: CredentialVault,
    pub is_enabled: bool,
    pub backend_timeout_secs: i64,
    pub pause_on_active_jobs: bool,
    pub last_activity_at: Instant,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ProfileSummary {
    pub id: String,
    pub username: String,
    pub is_enabled: bool,
    pub frontend_timeout_secs: i64,
    pub backend_timeout_secs: i64,
    pub max_attempts: i64,
    pub failed_attempts: i64,
    pub pause_on_active_jobs: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, FromRow)]
struct ProfileSecretRow {
    id: String,
    username: String,
    is_enabled: bool,
    pbkdf2_salt: Vec<u8>,
    wrapped_dek: Vec<u8>,
    pin_verifier: Vec<u8>,
    frontend_timeout_secs: i64,
    backend_timeout_secs: i64,
    max_attempts: i64,
    failed_attempts: i64,
    pause_on_active_jobs: bool,
    created_at: String,
    updated_at: String,
}

impl From<&ProfileSecretRow> for ProfileSummary {
    fn from(r: &ProfileSecretRow) -> Self {
        Self {
            id: r.id.clone(),
            username: r.username.clone(),
            is_enabled: r.is_enabled,
            frontend_timeout_secs: r.frontend_timeout_secs,
            backend_timeout_secs: r.backend_timeout_secs,
            max_attempts: r.max_attempts,
            failed_attempts: r.failed_attempts,
            pause_on_active_jobs: r.pause_on_active_jobs,
            created_at: r.created_at.clone(),
            updated_at: r.updated_at.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateProfileInput {
    pub username: String,
    pub pin: String,
    pub is_enabled: Option<bool>,
    pub frontend_timeout_secs: Option<i64>,
    pub backend_timeout_secs: Option<i64>,
    pub max_attempts: Option<i64>,
    pub pause_on_active_jobs: Option<bool>,
    pub recovery_code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LockSettingsInput {
    pub current_pin: Option<String>,
    pub is_enabled: bool,
    pub frontend_timeout_secs: i64,
    pub backend_timeout_secs: i64,
    pub max_attempts: i64,
    pub pause_on_active_jobs: bool,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum UnlockOutcome {
    Unlocked {
        profile: ProfileSummary,
    },
    WrongPin {
        remaining_attempts: i64,
        cooldown_ms: u64,
    },
    Wiped {
        profile_id: String,
        username: String,
    },
}

const MAX_CONCURRENT_PBKDF2: usize = 2;

#[derive(Debug, Clone, Serialize)]
pub struct ConnectionDisconnectAlert {
    pub id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub engine: String,
    pub host: Option<String>,
    pub error: String,
    pub detected_at: String,
}

#[derive(Clone)]
pub struct LockManager {
    pool: SqlitePool,
    sessions: Arc<RwLock<HashMap<String, UnlockedSession>>>,
    tested_connections: Arc<RwLock<HashMap<String, HashSet<String>>>>,
    profile_vaults: Arc<RwLock<HashMap<String, CredentialVault>>>,
    disconnect_alerts: Arc<RwLock<HashMap<String, Vec<ConnectionDisconnectAlert>>>>,
    pbkdf2_semaphore: Arc<Semaphore>,
}

impl LockManager {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            tested_connections: Arc::new(RwLock::new(HashMap::new())),
            profile_vaults: Arc::new(RwLock::new(HashMap::new())),
            disconnect_alerts: Arc::new(RwLock::new(HashMap::new())),
            pbkdf2_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_PBKDF2)),
        }
    }

    pub async fn mark_connection_tested(
        &self,
        profile_id: &str,
        connection_id: &str,
        vault: CredentialVault,
    ) {
        self.profile_vaults
            .write()
            .await
            .insert(profile_id.to_string(), vault);
        self.tested_connections
            .write()
            .await
            .entry(profile_id.to_string())
            .or_default()
            .insert(connection_id.to_string());
        self.clear_disconnect_alerts_for_connection(profile_id, connection_id)
            .await;
    }

    pub async fn unmark_connection_tested(&self, profile_id: &str, connection_id: &str) {
        let mut guard = self.tested_connections.write().await;
        if let Some(set) = guard.get_mut(profile_id) {
            set.remove(connection_id);
            if set.is_empty() {
                guard.remove(profile_id);
            }
        }
    }

    pub async fn tested_connection_ids(&self, profile_id: &str) -> HashSet<String> {
        self.tested_connections
            .read()
            .await
            .get(profile_id)
            .cloned()
            .unwrap_or_default()
    }

    pub async fn active_tested_targets(&self) -> Vec<(String, CredentialVault, Vec<String>)> {
        let tested = self.tested_connections.read().await;
        if tested.is_empty() {
            return Vec::new();
        }
        let vaults = self.profile_vaults.read().await;
        let mut targets = Vec::new();
        for (profile_id, ids) in tested.iter() {
            if ids.is_empty() {
                continue;
            }
            if let Some(vault) = vaults.get(profile_id) {
                targets.push((
                    profile_id.clone(),
                    vault.clone(),
                    ids.iter().cloned().collect(),
                ));
            }
        }
        targets
    }

    pub async fn record_disconnect_alert(
        &self,
        profile_id: &str,
        alert: ConnectionDisconnectAlert,
    ) {
        let mut guard = self.disconnect_alerts.write().await;
        let list = guard.entry(profile_id.to_string()).or_default();
        list.retain(|existing| existing.connection_id != alert.connection_id);
        list.push(alert);
    }

    pub async fn list_disconnect_alerts(&self, profile_id: &str) -> Vec<ConnectionDisconnectAlert> {
        self.disconnect_alerts
            .read()
            .await
            .get(profile_id)
            .cloned()
            .unwrap_or_default()
    }

    pub async fn dismiss_disconnect_alert(&self, profile_id: &str, alert_id: &str) {
        let mut guard = self.disconnect_alerts.write().await;
        if let Some(list) = guard.get_mut(profile_id) {
            list.retain(|a| a.id != alert_id);
            if list.is_empty() {
                guard.remove(profile_id);
            }
        }
    }

    pub async fn dismiss_all_disconnect_alerts(&self, profile_id: &str) {
        self.disconnect_alerts.write().await.remove(profile_id);
    }

    pub async fn clear_disconnect_alerts_for_connection(
        &self,
        profile_id: &str,
        connection_id: &str,
    ) {
        let mut guard = self.disconnect_alerts.write().await;
        if let Some(list) = guard.get_mut(profile_id) {
            list.retain(|a| a.connection_id != connection_id);
            if list.is_empty() {
                guard.remove(profile_id);
            }
        }
    }

    pub async fn clear_tested_connections(&self, profile_id: &str) {
        self.tested_connections.write().await.remove(profile_id);
        self.profile_vaults.write().await.remove(profile_id);
        self.disconnect_alerts.write().await.remove(profile_id);
    }

    async fn clear_tested_if_no_active_sessions(&self, profile_id: &str) {
        let has_active = self
            .sessions
            .read()
            .await
            .values()
            .any(|s| s.profile_id == profile_id);
        if !has_active {
            self.clear_tested_connections(profile_id).await;
        }
    }

    async fn derive_kek_bounded(
        &self,
        pin: &str,
        salt: &[u8],
    ) -> Result<Zeroizing<[u8; 32]>, AppError> {
        let _permit = self
            .pbkdf2_semaphore
            .acquire()
            .await
            .map_err(|_| AppError::Internal("PBKDF2 concurrency semaphore closed".into()))?;
        let pin_owned = Zeroizing::new(pin.to_string());
        let salt_owned = salt.to_vec();
        tokio::task::spawn_blocking(move || {
            derive_kek_pbkdf2(&pin_owned, &salt_owned, PBKDF2_ITERATIONS)
        })
        .await
        .map_err(|e| AppError::Internal(format!("KDF task failed: {e}")))
    }

    pub async fn list_profiles(&self) -> Result<Vec<ProfileSummary>, AppError> {
        let rows = sqlx::query_as::<_, ProfileSummary>(
            "SELECT id, username, is_enabled, frontend_timeout_secs, backend_timeout_secs,
                    max_attempts, failed_attempts, pause_on_active_jobs, created_at, updated_at
             FROM vault_profiles
             ORDER BY created_at ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn get_profile(&self, profile_id: &str) -> Result<ProfileSummary, AppError> {
        sqlx::query_as::<_, ProfileSummary>(
            "SELECT id, username, is_enabled, frontend_timeout_secs, backend_timeout_secs,
                    max_attempts, failed_attempts, pause_on_active_jobs, created_at, updated_at
             FROM vault_profiles
             WHERE id = ?1",
        )
        .bind(profile_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("profile '{profile_id}' not found")))
    }

    /// Creates a new profile with a unique 256-bit DEK wrapped by a PBKDF2-derived KEK.
    /// If this is the first profile, any legacy unowned rows are claimed and encrypted.
    pub async fn create_profile(
        &self,
        input: CreateProfileInput,
        legacy_vault: &CredentialVault,
    ) -> Result<(String, ProfileSummary), AppError> {
        let username = input.username.trim().to_string();
        if username.is_empty() || username.len() > 48 {
            return Err(AppError::Validation(
                "Username must be between 1 and 48 characters".into(),
            ));
        }
        validate_pin_strength(&input.pin)?;

        let is_enabled = input.is_enabled.unwrap_or(true);
        let frontend_timeout_secs = validate_timeout(input.frontend_timeout_secs.unwrap_or(900))?;
        let backend_timeout_secs = validate_timeout(input.backend_timeout_secs.unwrap_or(1800))?;
        let max_attempts = clamp_max_attempts(input.max_attempts.unwrap_or(10))?;
        let pause_on_active_jobs = input.pause_on_active_jobs.unwrap_or(false);

        let existing_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM vault_profiles")
            .fetch_one(&self.pool)
            .await?;

        let salt = generate_salt();
        let dek = generate_dek();
        let kek = self.derive_kek_bounded(&input.pin, &salt).await?;
        let verifier = compute_pin_verifier(&kek);
        let wrapped_dek = wrap_dek(&kek, &dek)?;
        let profile_vault = CredentialVault::from_raw_bytes(&dek);

        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();

        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "INSERT INTO vault_profiles (
                id, username, is_enabled, pbkdf2_salt, wrapped_dek, pin_verifier,
                frontend_timeout_secs, backend_timeout_secs, max_attempts, failed_attempts,
                pause_on_active_jobs, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12)",
        )
        .bind(&id)
        .bind(&username)
        .bind(is_enabled)
        .bind(salt.as_slice())
        .bind(&wrapped_dek)
        .bind(verifier.as_slice())
        .bind(frontend_timeout_secs)
        .bind(backend_timeout_secs)
        .bind(max_attempts)
        .bind(pause_on_active_jobs)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                AppError::Validation(format!("Profile '{username}' already exists"))
            } else {
                AppError::MetadataDb(e)
            }
        })?;

        if existing_count == 0 {
            claim_and_encrypt_legacy_rows(&mut tx, &id, legacy_vault, &profile_vault).await?;
        }

        tx.commit().await?;

        let summary = self.get_profile(&id).await?;
        let token = self
            .insert_session(
                id,
                username,
                profile_vault,
                is_enabled,
                backend_timeout_secs,
                pause_on_active_jobs,
            )
            .await;

        Ok((token, summary))
    }

    pub async fn unlock_profile(
        &self,
        profile_id: &str,
        pin: &str,
    ) -> Result<(Option<String>, UnlockOutcome), AppError> {
        let row = self.fetch_secret_row(profile_id).await?;

        if row.failed_attempts >= 3 {
            let delay_ms = ((row.failed_attempts - 2) as u64 * 500).min(2_000);
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }

        let kek = self.derive_kek_bounded(pin, &row.pbkdf2_salt).await?;
        let actual_verifier = compute_pin_verifier(&kek);

        if !verify_pin_tag(&row.pin_verifier, &actual_verifier) {
            let new_failed = row.failed_attempts + 1;
            let now = Utc::now().to_rfc3339();

            if new_failed >= row.max_attempts {
                self.evict_profile_sessions(&row.id).await;
                wipe_profile_data(&self.pool, &row.id).await?;
                return Ok((
                    None,
                    UnlockOutcome::Wiped {
                        profile_id: row.id,
                        username: row.username,
                    },
                ));
            }

            sqlx::query(
                "UPDATE vault_profiles SET failed_attempts = ?1, updated_at = ?2 WHERE id = ?3",
            )
            .bind(new_failed)
            .bind(&now)
            .bind(&row.id)
            .execute(&self.pool)
            .await?;

            let remaining = (row.max_attempts - new_failed).max(0);
            let cooldown_ms = if new_failed >= 3 {
                ((new_failed - 2) as u64 * 500).min(2_000)
            } else {
                0
            };
            return Ok((
                None,
                UnlockOutcome::WrongPin {
                    remaining_attempts: remaining,
                    cooldown_ms,
                },
            ));
        }

        let dek = unwrap_dek(&kek, &row.wrapped_dek)?;
        let vault = CredentialVault::from_raw_bytes(&dek);
        let now = Utc::now().to_rfc3339();
        sqlx::query("UPDATE vault_profiles SET failed_attempts = 0, updated_at = ?1 WHERE id = ?2")
            .bind(&now)
            .bind(&row.id)
            .execute(&self.pool)
            .await?;

        let summary = ProfileSummary {
            id: row.id.clone(),
            username: row.username.clone(),
            is_enabled: row.is_enabled,
            frontend_timeout_secs: row.frontend_timeout_secs,
            backend_timeout_secs: row.backend_timeout_secs,
            max_attempts: row.max_attempts,
            failed_attempts: 0,
            pause_on_active_jobs: row.pause_on_active_jobs,
            created_at: row.created_at,
            updated_at: now,
        };

        let token = self
            .insert_session(
                row.id,
                row.username,
                vault,
                row.is_enabled,
                row.backend_timeout_secs,
                row.pause_on_active_jobs,
            )
            .await;

        Ok((Some(token), UnlockOutcome::Unlocked { profile: summary }))
    }

    pub async fn validate_and_touch(&self, token: &str) -> Result<UnlockedSession, AppError> {
        let expired_check = {
            let mut guard = self.sessions.write().await;
            let Some(session) = guard.get_mut(token) else {
                return Err(AppError::Locked(
                    "Session is locked or expired; please unlock with your PIN/passphrase".into(),
                ));
            };

            if session.is_enabled && session.backend_timeout_secs > 0 {
                let idle_secs = session.last_activity_at.elapsed().as_secs() as i64;
                if idle_secs >= session.backend_timeout_secs {
                    if session.pause_on_active_jobs {
                        Some((session.profile_id.clone(), session.backend_timeout_secs))
                    } else {
                        let expired_profile = session.profile_id.clone();
                        guard.remove(token);
                        drop(guard);
                        self.clear_tested_if_no_active_sessions(&expired_profile)
                            .await;
                        return Err(AppError::Locked(
                            "Backend session locked due to inactivity".into(),
                        ));
                    }
                } else {
                    session.last_activity_at = Instant::now();
                    return Ok(session.clone());
                }
            } else {
                session.last_activity_at = Instant::now();
                return Ok(session.clone());
            }
        };

        if let Some((profile_id, timeout_secs)) = expired_check {
            if self
                .has_active_or_recent_job(&profile_id, timeout_secs)
                .await
            {
                let mut guard = self.sessions.write().await;
                if let Some(session) = guard.get_mut(token) {
                    session.last_activity_at = Instant::now();
                    return Ok(session.clone());
                }
            } else {
                self.sessions.write().await.remove(token);
                self.clear_tested_if_no_active_sessions(&profile_id).await;
                return Err(AppError::Locked(
                    "Backend session locked due to inactivity".into(),
                ));
            }
        }

        Err(AppError::Locked(
            "Session is locked or expired; please unlock with your PIN/passphrase".into(),
        ))
    }

    async fn has_active_or_recent_job(&self, profile_id: &str, timeout_secs: i64) -> bool {
        let cutoff = (Utc::now() - chrono::Duration::seconds(timeout_secs.max(1))).to_rfc3339();
        let row: Result<Option<(i64,)>, _> = sqlx::query_as(
            "SELECT 1 FROM jobs WHERE profile_id = ?1 AND (status IN ('queued', 'running') OR (finished_at IS NOT NULL AND finished_at >= ?2)) LIMIT 1",
        )
        .bind(profile_id)
        .bind(&cutoff)
        .fetch_optional(&self.pool)
        .await;
        matches!(row, Ok(Some(_)))
    }

    pub async fn peek_session(&self, token: &str) -> Option<UnlockedSession> {
        let guard = self.sessions.read().await;
        let session = guard.get(token)?;
        if session.is_enabled && session.backend_timeout_secs > 0 {
            let idle_secs = session.last_activity_at.elapsed().as_secs() as i64;
            if idle_secs >= session.backend_timeout_secs {
                return None;
            }
        }
        Some(session.clone())
    }

    pub async fn lock_session(&self, token: &str) {
        let removed = self.sessions.write().await.remove(token);
        if let Some(session) = removed {
            self.clear_tested_if_no_active_sessions(&session.profile_id)
                .await;
        }
    }

    pub async fn evict_profile_sessions(&self, profile_id: &str) {
        self.sessions
            .write()
            .await
            .retain(|_, s| s.profile_id != profile_id);
        self.clear_tested_connections(profile_id).await;
    }

    /// Verifies the active profile's PIN/passphrase and returns its unwrapped DEK.
    pub async fn verify_pin_for_profile(
        &self,
        profile_id: &str,
        pin: &str,
    ) -> Result<Zeroizing<[u8; 32]>, AppError> {
        let row = self.fetch_secret_row(profile_id).await?;
        let kek = self.derive_kek_bounded(pin, &row.pbkdf2_salt).await?;
        let actual = compute_pin_verifier(&kek);
        if !verify_pin_tag(&row.pin_verifier, &actual) {
            return Err(AppError::Unauthorized(
                "Current PIN or passphrase is incorrect".into(),
            ));
        }
        unwrap_dek(&kek, &row.wrapped_dek)
    }

    pub async fn change_pin(
        &self,
        profile_id: &str,
        current_pin: &str,
        new_pin: &str,
    ) -> Result<(), AppError> {
        validate_pin_strength(new_pin)?;
        let dek = self.verify_pin_for_profile(profile_id, current_pin).await?;

        let new_salt = generate_salt();
        let new_kek = self.derive_kek_bounded(new_pin, &new_salt).await?;
        let new_verifier = compute_pin_verifier(&new_kek);
        let new_wrapped = wrap_dek(&new_kek, &dek)?;
        let now = Utc::now().to_rfc3339();

        sqlx::query(
            "UPDATE vault_profiles
             SET pbkdf2_salt = ?1, wrapped_dek = ?2, pin_verifier = ?3, updated_at = ?4
             WHERE id = ?5",
        )
        .bind(new_salt.as_slice())
        .bind(&new_wrapped)
        .bind(new_verifier.as_slice())
        .bind(&now)
        .bind(profile_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn update_settings(
        &self,
        token: &str,
        profile_id: &str,
        input: LockSettingsInput,
    ) -> Result<ProfileSummary, AppError> {
        let current = self.get_profile(profile_id).await?;
        let frontend_timeout_secs = validate_timeout(input.frontend_timeout_secs)?;
        let backend_timeout_secs = validate_timeout(input.backend_timeout_secs)?;
        let max_attempts = clamp_max_attempts(input.max_attempts)?;

        let weakening = (!input.is_enabled && current.is_enabled)
            || max_attempts > current.max_attempts
            || frontend_timeout_secs > current.frontend_timeout_secs
            || (frontend_timeout_secs == 0 && current.frontend_timeout_secs > 0)
            || backend_timeout_secs > current.backend_timeout_secs
            || (backend_timeout_secs == 0 && current.backend_timeout_secs > 0)
            || (input.pause_on_active_jobs && !current.pause_on_active_jobs);

        if weakening {
            let pin = input.current_pin.as_deref().ok_or_else(|| {
                AppError::Unauthorized(
                    "Current PIN/passphrase is required to weaken security settings".into(),
                )
            })?;
            self.verify_pin_for_profile(profile_id, pin).await?;
        }

        let now = Utc::now().to_rfc3339();
        sqlx::query(
            "UPDATE vault_profiles
             SET is_enabled = ?1, frontend_timeout_secs = ?2, backend_timeout_secs = ?3,
                 max_attempts = ?4, pause_on_active_jobs = ?5, updated_at = ?6
             WHERE id = ?7",
        )
        .bind(input.is_enabled)
        .bind(frontend_timeout_secs)
        .bind(backend_timeout_secs)
        .bind(max_attempts)
        .bind(input.pause_on_active_jobs)
        .bind(&now)
        .bind(profile_id)
        .execute(&self.pool)
        .await?;

        if let Some(session) = self.sessions.write().await.get_mut(token) {
            session.is_enabled = input.is_enabled;
            session.backend_timeout_secs = backend_timeout_secs;
            session.pause_on_active_jobs = input.pause_on_active_jobs;
            session.last_activity_at = Instant::now();
        }

        self.get_profile(profile_id).await
    }

    pub async fn wipe_profile(&self, profile_id: &str) -> Result<ProfileSummary, AppError> {
        let profile = self.get_profile(profile_id).await?;
        self.evict_profile_sessions(profile_id).await;
        wipe_profile_data(&self.pool, profile_id).await?;
        Ok(profile)
    }

    /// Builds an unlocked local session when `OTDB_BYPASS_STARTER_LOCK=true` is configured.
    pub fn bypass_session(&self, fallback_vault: &CredentialVault) -> UnlockedSession {
        UnlockedSession {
            profile_id: "bypass-local".to_string(),
            username: "local".to_string(),
            vault: fallback_vault.clone(),
            is_enabled: false,
            backend_timeout_secs: 0,
            pause_on_active_jobs: true,
            last_activity_at: Instant::now(),
        }
    }

    /// Assigns any legacy unowned rows (`profile_id IS NULL`) to `bypass-local`
    /// so pre-existing connections and history remain visible in bypass mode.
    pub async fn claim_legacy_for_bypass(&self) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await?;
        let tables = [
            "connections",
            "jobs",
            "backup_schedules",
            "backup_archives",
            "saved_snippets",
            "query_history",
            "audit_events",
        ];
        for table in tables {
            sqlx::query(&format!(
                "UPDATE {table} SET profile_id = 'bypass-local' WHERE profile_id IS NULL"
            ))
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE mapping_presets SET profile_id = 'bypass-local' WHERE profile_id IS NULL AND is_builtin = 0",
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn fetch_secret_row(&self, profile_id: &str) -> Result<ProfileSecretRow, AppError> {
        sqlx::query_as::<_, ProfileSecretRow>(
            "SELECT id, username, is_enabled, pbkdf2_salt, wrapped_dek, pin_verifier,
                    frontend_timeout_secs, backend_timeout_secs, max_attempts, failed_attempts,
                    pause_on_active_jobs, created_at, updated_at
             FROM vault_profiles
             WHERE id = ?1",
        )
        .bind(profile_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("profile '{profile_id}' not found")))
    }

    async fn insert_session(
        &self,
        profile_id: String,
        username: String,
        vault: CredentialVault,
        is_enabled: bool,
        backend_timeout_secs: i64,
        pause_on_active_jobs: bool,
    ) -> String {
        let mut raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw);
        let token = hex::encode(raw);
        self.sessions.write().await.insert(
            token.clone(),
            UnlockedSession {
                profile_id,
                username,
                vault,
                is_enabled,
                backend_timeout_secs,
                pause_on_active_jobs,
                last_activity_at: Instant::now(),
            },
        );
        token
    }
}

fn validate_pin_strength(pin: &str) -> Result<(), AppError> {
    if pin.chars().count() < MIN_PIN_LEN {
        return Err(AppError::Validation(format!(
            "PIN or passphrase must be at least {MIN_PIN_LEN} characters"
        )));
    }
    Ok(())
}

fn validate_timeout(secs: i64) -> Result<i64, AppError> {
    if !(0..=86_400).contains(&secs) {
        return Err(AppError::Validation(
            "Timeout must be between 0 (disabled) and 86400 seconds".into(),
        ));
    }
    Ok(secs)
}

fn clamp_max_attempts(attempts: i64) -> Result<i64, AppError> {
    if !(MIN_MAX_ATTEMPTS..=MAX_MAX_ATTEMPTS).contains(&attempts) {
        return Err(AppError::Validation(format!(
            "Max failed attempts must be between {MIN_MAX_ATTEMPTS} and {MAX_MAX_ATTEMPTS}"
        )));
    }
    Ok(attempts)
}

/// Claims any pre-existing unowned rows from before multi-profile setup and encrypts
/// their sensitive fields using the newly created profile's DEK.
async fn claim_and_encrypt_legacy_rows(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    profile_id: &str,
    legacy_vault: &CredentialVault,
    new_vault: &CredentialVault,
) -> Result<(), AppError> {
    let tables = [
        "connections",
        "jobs",
        "backup_schedules",
        "backup_archives",
        "saved_snippets",
        "query_history",
        "audit_events",
    ];
    for table in tables {
        sqlx::query(&format!(
            "UPDATE {table} SET profile_id = ?1 WHERE profile_id IS NULL OR profile_id = 'bypass-local'"
        ))
        .bind(profile_id)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query(
        "UPDATE mapping_presets SET profile_id = ?1 WHERE (profile_id IS NULL OR profile_id = 'bypass-local') AND is_builtin = 0",
    )
    .bind(profile_id)
    .execute(&mut **tx)
    .await?;

    // Re-encrypt legacy connection metadata & credential blobs
    #[derive(FromRow)]
    struct LegacyConn {
        id: String,
        name: String,
        host: Option<String>,
        database_name: Option<String>,
        sqlite_path: Option<String>,
        username: Option<String>,
        encrypted_password: Option<Vec<u8>>,
        encrypted_ssl_client_key: Option<Vec<u8>>,
        ssh_host: Option<String>,
        ssh_username: Option<String>,
        encrypted_ssh_password: Option<Vec<u8>>,
        encrypted_ssh_private_key: Option<Vec<u8>>,
        encrypted_ssh_passphrase: Option<Vec<u8>>,
    }

    let conns = sqlx::query_as::<_, LegacyConn>(
        "SELECT id, name, host, database_name, sqlite_path, username,
                encrypted_password, encrypted_ssl_client_key, ssh_host, ssh_username,
                encrypted_ssh_password, encrypted_ssh_private_key, encrypted_ssh_passphrase
         FROM connections WHERE profile_id = ?1",
    )
    .bind(profile_id)
    .fetch_all(&mut **tx)
    .await?;

    let reencrypt_str = |s: &str| -> Result<String, AppError> {
        let plain = legacy_vault.decrypt_string_b64(s)?;
        new_vault.encrypt_string_b64(&plain)
    };
    let reencrypt_opt = |s: Option<String>| -> Result<Option<String>, AppError> {
        s.map(|v| {
            if v.is_empty() {
                Ok(String::new())
            } else {
                reencrypt_str(&v)
            }
        })
        .transpose()
    };

    for c in conns {
        let rewrap_blob = |b: Option<Vec<u8>>| -> Result<Option<Vec<u8>>, AppError> {
            match b {
                Some(blob) => {
                    let pt = legacy_vault.decrypt(&blob)?;
                    Ok(Some(new_vault.encrypt(&pt)?))
                }
                None => Ok(None),
            }
        };

        sqlx::query(
            "UPDATE connections
             SET name = ?1, host = ?2, database_name = ?3, sqlite_path = ?4, username = ?5,
                 encrypted_password = ?6, encrypted_ssl_client_key = ?7,
                 ssh_host = ?8, ssh_username = ?9,
                 encrypted_ssh_password = ?10, encrypted_ssh_private_key = ?11, encrypted_ssh_passphrase = ?12
             WHERE id = ?13",
        )
        .bind(reencrypt_str(&c.name)?)
        .bind(reencrypt_opt(c.host)?)
        .bind(reencrypt_opt(c.database_name)?)
        .bind(reencrypt_opt(c.sqlite_path)?)
        .bind(reencrypt_opt(c.username)?)
        .bind(rewrap_blob(c.encrypted_password)?)
        .bind(rewrap_blob(c.encrypted_ssl_client_key)?)
        .bind(reencrypt_opt(c.ssh_host)?)
        .bind(reencrypt_opt(c.ssh_username)?)
        .bind(rewrap_blob(c.encrypted_ssh_password)?)
        .bind(rewrap_blob(c.encrypted_ssh_private_key)?)
        .bind(rewrap_blob(c.encrypted_ssh_passphrase)?)
        .bind(&c.id)
        .execute(&mut **tx)
        .await?;
    }

    // Re-encrypt legacy query_history sensitive columns
    #[derive(FromRow)]
    struct LegacyHistory {
        id: i64,
        database_name: Option<String>,
        sql_text: String,
        error_message: Option<String>,
    }

    let history_rows = sqlx::query_as::<_, LegacyHistory>(
        "SELECT id, database_name, sql_text, error_message
         FROM query_history WHERE profile_id = ?1",
    )
    .bind(profile_id)
    .fetch_all(&mut **tx)
    .await?;

    for h in history_rows {
        sqlx::query(
            "UPDATE query_history
             SET database_name = ?1, sql_text = ?2, error_message = ?3
             WHERE id = ?4",
        )
        .bind(reencrypt_opt(h.database_name)?)
        .bind(reencrypt_str(&h.sql_text)?)
        .bind(reencrypt_opt(h.error_message)?)
        .bind(h.id)
        .execute(&mut **tx)
        .await?;
    }

    // Re-encrypt legacy saved_snippets sensitive columns
    #[derive(FromRow)]
    struct LegacySnippet {
        id: String,
        title: String,
        sql_text: String,
        tags_json: Option<String>,
    }

    let snippet_rows = sqlx::query_as::<_, LegacySnippet>(
        "SELECT id, title, sql_text, tags_json
         FROM saved_snippets WHERE profile_id = ?1",
    )
    .bind(profile_id)
    .fetch_all(&mut **tx)
    .await?;

    for s in snippet_rows {
        sqlx::query(
            "UPDATE saved_snippets
             SET title = ?1, sql_text = ?2, tags_json = ?3
             WHERE id = ?4",
        )
        .bind(reencrypt_str(&s.title)?)
        .bind(reencrypt_str(&s.sql_text)?)
        .bind(reencrypt_opt(s.tags_json)?)
        .bind(&s.id)
        .execute(&mut **tx)
        .await?;
    }

    // Re-encrypt legacy jobs sensitive columns
    #[derive(FromRow)]
    struct LegacyJob {
        id: String,
        config_json: String,
        error_message: Option<String>,
    }

    let job_rows = sqlx::query_as::<_, LegacyJob>(
        "SELECT id, config_json, error_message
         FROM jobs WHERE profile_id = ?1",
    )
    .bind(profile_id)
    .fetch_all(&mut **tx)
    .await?;

    for j in job_rows {
        sqlx::query(
            "UPDATE jobs
             SET config_json = ?1, error_message = ?2
             WHERE id = ?3",
        )
        .bind(reencrypt_str(&j.config_json)?)
        .bind(reencrypt_opt(j.error_message)?)
        .bind(&j.id)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tested_connections_are_scoped_to_profile_and_cleared_on_eviction() {
        let pool = SqlitePool::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");
        let manager = LockManager::new(pool);

        let vault = CredentialVault::from_raw_bytes(b"test-secret-key-32-bytes-long-!!");

        manager
            .mark_connection_tested("p1", "c1", vault.clone())
            .await;
        manager
            .mark_connection_tested("p1", "c2", vault.clone())
            .await;
        manager.mark_connection_tested("p2", "c3", vault).await;

        let p1_ids = manager.tested_connection_ids("p1").await;
        assert!(p1_ids.contains("c1"));
        assert!(p1_ids.contains("c2"));
        assert!(!p1_ids.contains("c3"));

        manager.unmark_connection_tested("p1", "c1").await;
        let p1_ids = manager.tested_connection_ids("p1").await;
        assert!(!p1_ids.contains("c1"));
        assert!(p1_ids.contains("c2"));

        manager.evict_profile_sessions("p1").await;
        assert!(manager.tested_connection_ids("p1").await.is_empty());
        assert!(manager.tested_connection_ids("p2").await.contains("c3"));
    }
}
