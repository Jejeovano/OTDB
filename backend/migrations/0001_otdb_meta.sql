-- OTDB (One Tool DB) Internal SQLite Metadata Schema (otdb_meta.db)
-- Preserves all PRD baseline tables & columns with SSH, SSL/TLS, presets, logs, snippets, history, backups, and audit extensions.

PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS connections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    engine TEXT NOT NULL CHECK (engine IN ('postgres', 'mysql', 'mariadb', 'sqlite')),
    host TEXT,
    port INTEGER,
    database_name TEXT,
    sqlite_path TEXT,
    username TEXT,
    encrypted_password BLOB,
    ssl_mode TEXT NOT NULL DEFAULT 'prefer',
    ssl_ca_pem TEXT,
    ssl_client_cert_pem TEXT,
    encrypted_ssl_client_key BLOB,
    ssh_enabled BOOLEAN NOT NULL DEFAULT 0,
    ssh_host TEXT,
    ssh_port INTEGER DEFAULT 22,
    ssh_username TEXT,
    ssh_auth_kind TEXT CHECK (ssh_auth_kind IN ('password', 'private_key') OR ssh_auth_kind IS NULL),
    encrypted_ssh_password BLOB,
    encrypted_ssh_private_key BLOB,
    encrypted_ssh_passphrase BLOB,
    is_read_only BOOLEAN NOT NULL DEFAULT 0,
    color_tag TEXT,
    timezone TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS mapping_presets (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    source_engine TEXT NOT NULL,
    target_engine TEXT NOT NULL,
    is_builtin BOOLEAN NOT NULL DEFAULT 0,
    rules_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    job_type TEXT NOT NULL CHECK (job_type IN ('migration', 'copy', 'backup', 'restore', 'recheck')),
    status TEXT NOT NULL CHECK (status IN ('queued', 'running', 'paused_error', 'completed', 'failed', 'cancelled')),
    source_connection_id TEXT REFERENCES connections(id) ON DELETE SET NULL,
    target_connection_id TEXT REFERENCES connections(id) ON DELETE SET NULL,
    config_json TEXT NOT NULL,
    summary_json TEXT,
    started_at TEXT,
    finished_at TEXT,
    error_message TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS job_checkpoints (
    job_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('pending', 'copying', 'verifying', 'completed', 'failed')),
    last_pk_json TEXT,
    rows_processed INTEGER NOT NULL DEFAULT 0,
    rows_total_estimate INTEGER,
    verification_json TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (job_id, table_name),
    FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS job_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    level TEXT NOT NULL,
    phase TEXT NOT NULL,
    table_name TEXT,
    message TEXT NOT NULL,
    meta_json TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_job_logs_job_id ON job_logs(job_id, id);

CREATE TABLE IF NOT EXISTS backup_schedules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    connection_id TEXT NOT NULL,
    database_name TEXT NOT NULL,
    cron_expr TEXT NOT NULL,
    retention_count INTEGER NOT NULL DEFAULT 7,
    config_json TEXT NOT NULL,
    webhook_url TEXT,
    encrypted_webhook_secret BLOB,
    enabled BOOLEAN NOT NULL DEFAULT 1,
    last_run_at TEXT,
    next_run_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    FOREIGN KEY (connection_id) REFERENCES connections(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS backup_archives (
    id TEXT PRIMARY KEY,
    schedule_id TEXT REFERENCES backup_schedules(id) ON DELETE SET NULL,
    job_id TEXT REFERENCES jobs(id) ON DELETE SET NULL,
    connection_id TEXT REFERENCES connections(id) ON DELETE SET NULL,
    engine TEXT NOT NULL,
    database_name TEXT NOT NULL,
    format TEXT NOT NULL CHECK (format IN ('sql_gz', 'otdb_tar_gz')),
    mode TEXT NOT NULL CHECK (mode IN ('full', 'schema_only', 'data_only')),
    file_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    sha256_hex TEXT NOT NULL,
    manifest_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS saved_snippets (
    id TEXT PRIMARY KEY,
    connection_id TEXT REFERENCES connections(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    sql_text TEXT NOT NULL,
    tags_json TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS query_history (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    database_name TEXT,
    sql_text TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    row_count INTEGER,
    status TEXT NOT NULL,
    error_message TEXT,
    executed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_events (
    id TEXT PRIMARY KEY,
    event_type TEXT NOT NULL,
    actor TEXT NOT NULL DEFAULT 'local_operator',
    resource_type TEXT NOT NULL,
    resource_id TEXT,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
