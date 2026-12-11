-- OTDB Multi-Profile App Lock & Encrypted Vault Metadata Schema

CREATE TABLE IF NOT EXISTS vault_profiles (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE COLLATE NOCASE,
    is_enabled BOOLEAN NOT NULL DEFAULT 1,
    pbkdf2_salt BLOB NOT NULL,
    wrapped_dek BLOB NOT NULL,
    pin_verifier BLOB NOT NULL,
    frontend_timeout_secs INTEGER NOT NULL DEFAULT 900,
    backend_timeout_secs INTEGER NOT NULL DEFAULT 1800,
    max_attempts INTEGER NOT NULL DEFAULT 10,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    pause_on_active_jobs BOOLEAN NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
