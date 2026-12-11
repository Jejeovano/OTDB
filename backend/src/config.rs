use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{error::AppError, security::request_guard::is_loopback_ip};

/// Runtime configuration loaded from environment variables.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub bind_addr: String,
    pub data_dir: PathBuf,
    pub static_dir: PathBuf,
    pub secret_key: SecretMasterKey,
    pub secret_key_configured: bool,
    pub bypass_starter_lock: bool,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub sqlite_root: Option<PathBuf>,
    pub recovery_code: RecoveryCode,
}

/// Process-scoped recovery code printed to the server console at startup for remote
/// profile creation / forgot-PIN wipe authorization.
#[derive(Clone)]
pub struct RecoveryCode(Zeroizing<String>);

impl std::fmt::Debug for RecoveryCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryCode(***)")
    }
}

impl RecoveryCode {
    pub fn generate() -> Self {
        let mut raw = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut raw);
        Self(Zeroizing::new(hex::encode(raw)))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// Validated 32-byte AES-256-GCM master key derived from `OTDB_SECRET_KEY`.
#[derive(Clone)]
pub struct SecretMasterKey(Zeroizing<[u8; 32]>);

impl std::fmt::Debug for SecretMasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretMasterKey(***)")
    }
}

impl SecretMasterKey {
    /// Parses a 32-byte key from base64, 64-char hex, or hashes a passphrase in dev mode.
    pub fn from_raw(raw: &str) -> Result<Self, AppError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "***" {
            return Err(AppError::Config(
                "OTDB_SECRET_KEY must be set to a 32-byte base64 or 64-char hex key".into(),
            ));
        }

        if trimmed.len() == 64 {
            if let Ok(bytes) = hex::decode(trimmed) {
                if bytes.len() == 32 {
                    let mut arr = [0u8; 32];
                    arr.copy_from_slice(&bytes);
                    return Ok(Self(Zeroizing::new(arr)));
                }
            }
        }

        if let Ok(bytes) = BASE64_STANDARD.decode(trimmed) {
            if bytes.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                return Ok(Self(Zeroizing::new(arr)));
            }
        }

        // Fallback: derive deterministic 256-bit key from explicit user-supplied passphrase >= 16 chars
        if trimmed.len() >= 16 {
            let digest = Sha256::digest(trimmed.as_bytes());
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&digest);
            return Ok(Self(Zeroizing::new(arr)));
        }

        Err(AppError::Config(
            "OTDB_SECRET_KEY must be 32-byte base64, 64-char hex, or >=16-char passphrase".into(),
        ))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl AppConfig {
    pub fn from_env() -> Result<Self, AppError> {
        let dotenv = load_dotenv_map();
        let get_var = |key: &str| -> Option<String> {
            std::env::var(key)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| dotenv.get(key).cloned())
        };

        let bind_addr = get_var("OTDB_BIND_ADDR").unwrap_or_else(|| "127.0.0.1:8080".to_string());
        let data_dir = PathBuf::from(get_var("OTDB_DATA_DIR").unwrap_or_else(|| "./data".into()));
        let static_dir =
            PathBuf::from(get_var("OTDB_STATIC_DIR").unwrap_or_else(|| "../frontend/dist".into()));

        let loopback_bind = is_loopback_bind_addr(&bind_addr);

        let (secret_key, secret_key_configured) = match get_var("OTDB_SECRET_KEY") {
            Some(val) => (SecretMasterKey::from_raw(&val)?, true),
            None => {
                if !loopback_bind {
                    return Err(AppError::Config(
                        "OTDB_SECRET_KEY must be configured when OTDB_BIND_ADDR is not a loopback address"
                            .into(),
                    ));
                }
                tracing::warn!(
                    "OTDB_SECRET_KEY is not set; using ephemeral development key (set OTDB_SECRET_KEY in production!)"
                );
                let mut dev_key = [0u8; 32];
                let digest = Sha256::digest(b"otdb-local-dev-ephemeral-key-do-not-use-in-prod");
                dev_key.copy_from_slice(&digest);
                (SecretMasterKey(Zeroizing::new(dev_key)), false)
            }
        };

        let bypass_starter_lock = get_var("OTDB_BYPASS_STARTER_LOCK")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        if bypass_starter_lock && !loopback_bind {
            return Err(AppError::Config(
                "OTDB_BYPASS_STARTER_LOCK=true is only permitted when OTDB_BIND_ADDR is a loopback address (e.g. 127.0.0.1:8080)"
                    .into(),
            ));
        }

        if bypass_starter_lock {
            tracing::warn!(
                "OTDB_BYPASS_STARTER_LOCK=true is active; starter App Lock form will be bypassed for loopback peers when no profiles exist"
            );
        }

        let mut allowed_hosts = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        if let Ok(sock) = bind_addr.parse::<SocketAddr>() {
            let ip = sock.ip();
            if !ip.is_unspecified() {
                let s = ip.to_string();
                if !allowed_hosts.contains(&s) {
                    allowed_hosts.push(s);
                }
            }
        }
        if let Some(extra) = get_var("OTDB_ALLOWED_HOSTS") {
            for item in extra.split(',') {
                let norm = item
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_ascii_lowercase();
                if !norm.is_empty() && !allowed_hosts.contains(&norm) {
                    allowed_hosts.push(norm);
                }
            }
        }

        let mut allowed_origins = vec![
            "http://localhost:5173".to_string(),
            "http://127.0.0.1:5173".to_string(),
        ];
        if let Some(extra) = get_var("OTDB_ALLOWED_ORIGINS") {
            for item in extra.split(',') {
                let norm = item.trim().trim_end_matches('/').to_ascii_lowercase();
                if !norm.is_empty() && !allowed_origins.contains(&norm) {
                    allowed_origins.push(norm);
                }
            }
        }

        let sqlite_root = get_var("OTDB_SQLITE_ROOT").map(PathBuf::from);
        let recovery_code = RecoveryCode::generate();

        Ok(Self {
            bind_addr,
            data_dir,
            static_dir,
            secret_key,
            secret_key_configured,
            bypass_starter_lock,
            allowed_hosts,
            allowed_origins,
            sqlite_root,
            recovery_code,
        })
    }

    pub fn meta_db_path(&self) -> PathBuf {
        self.data_dir.join("otdb_meta.db")
    }
}

pub fn is_loopback_bind_addr(bind_addr: &str) -> bool {
    let trimmed = bind_addr.trim();
    if let Ok(sock) = trimmed.parse::<SocketAddr>() {
        return is_loopback_ip(sock.ip());
    }
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        trimmed.rsplit_once(':').map(|(h, _)| h).unwrap_or(trimmed)
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>().map(is_loopback_ip).unwrap_or(false)
}

fn load_dotenv_map() -> HashMap<String, String> {
    let mut map = HashMap::new();
    // Check ../.env first (when running inside backend/), then ./.env (repo root overrides)
    for path in ["../.env", ".env"] {
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("export ").unwrap_or(line).trim();
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            if key.is_empty() {
                continue;
            }
            let mut val = v.trim();
            if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
                || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
            {
                val = &val[1..val.len() - 1];
            }
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}
