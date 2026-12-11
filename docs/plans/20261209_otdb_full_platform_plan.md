# OTDB (One Tool DB) — Comprehensive Architecture & Implementation Plan

> **Source Specification:** `otdb_one_tool_db_feature_list_prd.md`  
> **License Target:** Apache 2.0 Open-Core  
> **Execution Status:** Milestone 2 Complete & Verified — Ready for Milestone 3 in Next Session

## Milestone Status Tracker

| Milestone | Scope | Status | Verification & Handoff Notes |
| :--- | :--- | :--- | :--- |
| **Milestone 1** (Phases 0–2) | Monorepo, `.gitignore`, `otdb_meta.db`, AES-256-GCM vault, `russh` SSH tunnels, `is_read_only` guard, Postgres/MySQL/MariaDB/SQLite drivers & schema introspector, Axum API, React Connections & Object Explorer UI | **DONE** | `cargo test` (`1/1`), `cargo clippy --all-targets -- -D warnings`, `tsc --noEmit`, `eslint src`, `vite build` all passed. See `docs/plans/20261209_otdb_milestone1_summary.md`. |
| **Milestone 2** (Phase 3) | Multi-tab CodeMirror 6 SQL Editor, `sqlparser` AST Read-Only & `409` Destructive Guardrails, TanStack Data Grid with inline DML SQL preview, saved snippets, query history, streaming CSV/JSON export | **DONE** | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (`3/3`), `tsc --noEmit`, `eslint src`, `vite build` all passed. See `docs/plans/20261209_otdb_milestone2_summary.md`. |
| **Milestone 3** (Phases 4–5) | Cross-engine migration planner (3-tier type overrides, column split/transforms, charset warnings, Kahn/Tarjan FK order), resumable `job_checkpoints` worker, SSE telemetry, Same-Engine Clone & Schema Diff, split Migrate/Copy menu | **DONE** | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (`10/10`), `tsc --noEmit`, `eslint src`, `vite build` all passed. See `docs/plans/20261210_otdb_milestone3_summary.md`. |
| **Milestone 4** (Phases 6–7) | Level-1 (`COUNT(*)`) & Level-2 (BLAKE3 checksum) Recheck, `.sql.gz`/`.otdb.tar.gz` backup & restore, `tokio-cron-scheduler` retention & webhooks, Open-Core traits, `Dockerfile` + `docker-compose.yml`, Playwright E2E | **DONE** | See `docs/plans/20261211_1522_otdb_milestone4_summary.md`. |
| **Milestone 5** (Phase 8) | Database Analysis, Optimization & Redundancy Check: duplicate/prefix/unused index & missing FK detector, schema redundancy & bloat diagnostics, `EXPLAIN` plan analyzer, safe DDL/maintenance recommendations (`VACUUM`/`ANALYZE`/`OPTIMIZE`), health scorecard | **PENDING** | Depends on Milestone 4. |

### Host Toolchain Paths (Windows)
- `RUSTUP_HOME=D:\Language\rustup` (`rustc 1.100.1`)
- `CARGO_HOME=D:\Dependency\cargo` (`cargo 1.100.1`, `D:\Dependency\cargo\bin` on User `PATH`)
- `node v26.14.0`, `npm 12.2.3`

---

## 0. PRD Deep-Dive Analysis & Gap Resolution

A line-by-line engineering audit of `otdb_one_tool_db_feature_list_prd.md` identified seven architectural gaps between the high-level feature list (Part 1) and the baseline SQLite schema / endpoint summary (Part 2, Sections 4–5). This plan resolves all seven cleanly while keeping 100% compatibility with every table, column, and endpoint specified in the PRD:

1. **SSH Tunneling, SSL/TLS & SQLite Path Storage (`FR-1.1`, `FR-1.2` vs Section 4 `connections`):**
   - *Gap:* Part 1.1 and `FR-1.2` mandate SSL/TLS certificates, SSH tunneling with encrypted SSH credentials, and SQLite local database connections, whereas the baseline `connections` DDL only lists `host`, `port`, `database_name`, `username`, `encrypted_password`, and `ssl_mode`.
   - *Resolution:* Extend `connections` with nullable `sqlite_path`, SSL fields (`ssl_ca_pem`, `ssl_client_cert_pem`, `encrypted_ssl_client_key`), and SSH tunnel fields (`ssh_enabled`, `ssh_host`, `ssh_port`, `ssh_username`, `ssh_auth_kind`, `encrypted_ssh_password`, `encrypted_ssh_private_key`, `encrypted_ssh_passphrase`). All encrypted `BLOB` fields store a versioned envelope `[version: 1B || nonce: 12B || ciphertext || gcm_tag: 16B]` encrypted via AES-256-GCM derived from `OTDB_SECRET_KEY=***`.
2. **Auxiliary Metadata Tables (`FR-2.2`, `Part 1.4`, `FR-5.1`, `Part 1.6`):**
   - *Gap:* Global/Job Type Mapping Presets, Saved SQL Snippets, Query History, Persistent Job Audit Logs (for SSE replay on browser refresh), and Backup Archive Inventory require persistent metadata storage in `otdb_meta.db`.
   - *Resolution:* Add `mapping_presets`, `job_logs`, `saved_snippets`, `query_history`, `backup_archives`, and `audit_events` tables alongside the four core PRD tables (`connections`, `jobs`, `job_checkpoints`, `backup_schedules`).
3. **Lossless Cross-Engine Data Pipeline (`CanonicalValue` Intermediate Representation):**
   - *Gap:* `sqlx::Any` lacks support for rich cross-engine types (`DECIMAL`, `JSONB`, `UUID`, `BYTEA`, `UNSIGNED BIGINT`, `ENUM`, timezone-aware vs naive timestamps, and PostgreSQL `COPY FROM STDIN`).
   - *Resolution:* Introduce an engine-neutral `CanonicalValue` enum in `backend/src/core/value.rs`. Source drivers decode native wire frames into `CanonicalValue`; the transformation layer executes column splits, NUL-byte sanitization, zero-date conversion, and optional `RowInterceptor` open-core hooks; target drivers bind `CanonicalValue` natively into `tokio-postgres` binary/CSV `COPY` streams or parameterized multi-row `INSERT` batches.
4. **Non-Superuser Foreign Key & Secondary Index Strategy (`Part 1.2`, `FR-3.3`):**
   - *Gap:* Managed cloud databases (RDS, Cloud SQL, Supabase, Neon) block `SET session_replication_role = 'replica'` for non-superusers, causing cyclic or out-of-order foreign keys to fail during migration or clone.
   - *Resolution:* Split target DDL execution into **Pre-Data DDL** (`CREATE TABLE` with primary keys only) $\rightarrow$ **Batched Data Transfer** $\rightarrow$ **Post-Data DDL** (`CREATE INDEX`, `ALTER TABLE ADD CONSTRAINT ... FOREIGN KEY`, and sequence / `AUTO_INCREMENT` synchronization), paired with topological Kahn/Tarjan ordering for `DATA_ONLY` or `TRUNCATE_AND_LOAD` modes where constraints already exist.
5. **Composite Primary Keys & Keyless Table Checkpoints (`FR-2.5`):**
   - *Gap:* `last_pk_json` must handle single-column PKs, multi-column composite PKs with mixed types/directions, and tables lacking any primary key.
   - *Resolution:* Serialize `last_pk_json` as an ordered tuple array `[{"column":"tenant_id","value":...},{"column":"id","value":...}]` and generate lexicographical keyset predicates `(col1, col2) > ($1, $2)` (expanded to explicit boolean `OR` form `(col1 > $1) OR (col1 = $1 AND col2 > $2)` where engine query planners optimize poorly on row constructors). Keyless tables emit an explicit pre-flight planner warning and run in an atomic single-table transaction; if interrupted mid-table, resume safely truncates and reloads only that incomplete keyless table while preserving all completed tables.
6. **Deterministic Cross-Engine Level-2 Checksum (`FR-2.6`):**
   - *Gap:* Raw string concatenation hashing across MySQL and PostgreSQL produces false mismatches due to `TINYINT(1)` (`1` vs `true`), `DECIMAL` trailing zeros (`10.50` vs `10.5`), `JSON` key ordering (`JSON` vs `JSONB`), and timestamp formatting.
   - *Resolution:* Normalize every cell into a canonical binary encoding via `CanonicalValue::write_canonical_hash_bytes(&mut blake3::Hasher)`—applying configured source splits/transforms virtually on the source stream so split and transformed columns are verified end-to-end—and bisect any mismatched chunk (`10,000` rows) down to exact mismatched primary keys.
7. **AST-Driven Read-Only & Destructive SQL Guardrails (`FR-1.3`, `FR-4.3`):**
   - *Gap:* Regex SQL filtering is trivially bypassed by comments, multi-statement batches, or writable CTEs (`WITH del AS (DELETE FROM ...)`).
   - *Resolution:* Parse every query with `sqlparser` using engine-specific dialects (`PostgreSqlDialect`, `MySqlDialect`, `SQLiteDialect`) AND wrap `is_read_only` sessions in engine-enforced read-only modes (`SET TRANSACTION READ ONLY` / SQLite `SQLITE_OPEN_READ_ONLY`).

---

## 1. Goal & Acceptance Criteria (Definition of Done)

### Functional Outcomes (DoD)
- **DoD-1 (Connections, Security & Introspection — `FR-1.1`..`FR-1.4`):**
  - Full CRUD + live connectivity test for PostgreSQL, MySQL, MariaDB, and SQLite connections, including SSL/TLS (`disable`, `prefer`, `require`, `verify-ca`, `verify-full`) and optional SSH tunnel port forwarding.
  - All passwords, SSH keys, and passphrases stored in `otdb_meta.db` encrypted with AES-256-GCM using `OTDB_SECRET_KEY=***`; zero plaintext secrets ever returned in API responses or written to logs.
  - Connections flagged `is_read_only = true` deterministically reject write DML, DDL, target migration/copy jobs, and restore targets at both Axum middleware/service and database transaction levels (`HTTP 403`).
  - `GET /api/connections/{id}/schema` returns a complete `NormalizedSchema` covering databases/schemas, tables, columns, data types, charsets, collations, nullability, defaults, PKs, FKs, indexes, and sequences, rendered in the Object Explorer tree.
- **DoD-2 (Cross-Engine Migration Service — `FR-2.1`..`FR-2.6`):**
  - Selective table picker, column inclusion toggles, and validated per-table `WHERE` predicates.
  - 3-tier type mapping resolution (`Built-in Default` $\rightarrow$ `Global/Job Preset` $\rightarrow$ `Per-Column Override`) across all 4 engines with live target DDL preview.
  - Multi-target column splitting (`Delimiter`, UTF-8 character `Slice`, `Regex` capture groups) and chained transforms (`Trim`, `Lower`, `Upper`, `ZeroDateToNull`, `StripNulBytes`, `EmptyToNull`).
  - Target database/table/column charset & collation selection with automated data-loss narrowing warnings (e.g., `utf8mb4`/`UTF8` $\rightarrow$ `latin1`/`ASCII`).
  - Resumable batched worker (`10,000` rows default) updating `job_checkpoints` per committed batch and seamlessly resuming via `POST /api/jobs/{id}/resume` without duplicate or skipped rows.
  - Optional Post-Migration Data Recheck supporting **Level 1** (`COUNT(*)`) and **Level 2** (chunked canonical BLAKE3 row checksums reporting mismatched PKs and column diffs).
- **DoD-3 (Same / Similar-Engine Database Copy & Diff — `FR-3.1`..`FR-3.3`):**
  - One-click clone wizard for `MySQL <-> MySQL/MariaDB`, `PostgreSQL <-> PostgreSQL`, and `SQLite <-> SQLite` across `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, and `DATA_ONLY` modes with `FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, and `TRUNCATE_AND_LOAD` policies.
  - Accurate recreation of PKs, unique constraints, indexes, FKs, and sequence / `AUTO_INCREMENT` high-water marks.
  - Side-by-side Schema Diff viewer generating downloadable/executable `CREATE` and `ALTER` synchronization DDL scripts.
- **DoD-4 (SQL Querying & Data Browser — `FR-4.1`..`FR-4.4`):**
  - Multi-tab CodeMirror 6 SQL workspace with schema-aware autocomplete, Run All / Run Selection, configurable row limit (default `1,000`), execution time, and affected-row metrics.
  - Paginated TanStack Table data browser with column sorting, quick filters, and inline row insert/edit/delete generating parameterized SQL preview modals prior to commit.
  - AST guardrail returning `HTTP 409 ConfirmationRequired` for `DROP`, `TRUNCATE`, `ALTER ... DROP`, or `UPDATE`/`DELETE` lacking a `WHERE` clause until explicitly confirmed by the user.
  - Saved SQL snippets, persistent query history, and streaming `.csv` / `.json` exports.
- **DoD-5 (Backup, Scheduled Retention & Restore — `FR-5.1`..`FR-5.3`):**
  - Logical `.sql.gz` and structured `.otdb.tar.gz` (`manifest.json`, `schema.sql`, `post_data.sql`, compressed table data chunks + SHA-256 checksums) exports supporting `FULL`, `SCHEMA_ONLY`, and `DATA_ONLY`.
  - Embedded `tokio-cron-scheduler` managing recurring schedules, enforcing `keep_last_n` retention pruning after successful runs, and firing webhook + UI notifications.
  - Pre-flight archive manifest inspection (`manifest.json`), archive upload (`POST /api/backups/upload`), optional new database/schema creation, checksum validation, and live SSE-streamed restore.
- **DoD-6 (Observability, Open-Core & Docker Compose Packaging):**
  - Live SSE stream (`GET /api/jobs/{id}/events`) broadcasting status transitions, per-table progress, `rows/sec` throughput, ETA, and structured log lines with historical replay from `job_logs`.
  - Clean Apache 2.0 trait boundaries (`RowInterceptor`, `AuthProvider`, `PolicyHook`, `AuditSink`) ready for out-of-tree proprietary Pro crates.
  - Multi-stage `Dockerfile` and `docker-compose.yml` serving API + static frontend on port `8080` with persistent `/data` volume and `extra_hosts: ["host.docker.internal:host-gateway"]` verified on Windows, macOS, and Linux Docker runtimes.
- **DoD-7 (Database Analysis, Optimization & Redundancy Check):**
  - **Index & Redundancy Diagnostics:** Automated detection of exact duplicate indexes, redundant prefix indexes (e.g., `(a)` covered by `(a, b)`), unused/never-scanned indexes (`pg_stat_user_indexes` / `performance_schema`), and unindexed foreign key columns.
  - **Schema & Data Redundancy Checks:** Detection of keyless tables, wide/always-null or duplicate-structure tables, stale statistics, and optional sampled duplicate-row / candidate-key uniqueness checks.
  - **Storage, Bloat & Fragmentation Telemetry:** Per-table data vs. index size breakdown, dead-tuple/bloat estimates (`pg_stat_user_tables`, MySQL `DATA_FREE`, SQLite `freelist_count`), and table-level health scoring.
  - **Execution Plan (`EXPLAIN`) & Slow-Query Analyzer:** Multi-dialect `EXPLAIN` / `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` / `EXPLAIN QUERY PLAN` visual breakdown highlighting full table scans, high-cost sorts, and slow-query hotspots.
  - **Safe Remediation & Maintenance:** One-click generation of dialect-specific optimization SQL (`CREATE INDEX CONCURRENTLY`, `DROP INDEX`, `ANALYZE`, `VACUUM`, `OPTIMIZE TABLE`, SQLite `PRAGMA optimize`) gated by `is_read_only` (`403`) and `409 ConfirmationRequired` lock-impact warnings, with historical snapshots stored in `analysis_reports`.

### Explicit Out-of-Scope Items (v1.0)
- Continuous Change Data Capture (CDC / binlog / logical replication slot streaming); v1.0 performs consistent point-in-time / keyset batch snapshots.
- Stored procedure, trigger, function, and view PL/pgSQL $\leftrightarrow$ MySQL routine transpilation across heterogeneous engines (views/triggers are surfaced as informational metadata warnings in cross-engine plans; supported in same-engine `.sql.gz` logical dumps where applicable).
- Proprietary Pro plugin implementations (live PII masking rule sets, SAML/OIDC SSO, multi-user RBAC, and team dual-approval workflows—only their clean trait extension hooks are built in v1.0).
- Non-relational / NoSQL engines (MongoDB, Redis, ClickHouse, MSSQL, Oracle—deferred to future `DatabaseDriver` implementations).

---

## 2. Proposed External Dependencies (Dependency Gate)

> **Approval Required:** No packages or crates will be installed until this dependency manifest is approved by the user.

### Backend Crates (`backend/Cargo.toml` — Rust 2021 Edition)
| Crate | Version | Purpose |
| :--- | :--- | :--- |
| `axum` | `0.8` | HTTP REST router, extractors, multipart upload, and SSE streaming |
| `tokio` | `1.43` | Async multi-threaded runtime, `sync::broadcast`, timers, filesystem/process IO |
| `tower` / `tower-http` | `0.5` / `0.6` | Static SPA asset serving, CORS, request tracing, payload limits, compression |
| `sqlx` | `0.8` | Async connection pools & queries for PostgreSQL, MySQL/MariaDB, and SQLite (`otdb_meta.db`) |
| `tokio-postgres` + `postgres-types` + `rustls` | `0.7` / `0.2` / `0.23` | High-throughput native PostgreSQL `COPY ... FROM STDIN` / `COPY ... TO STDOUT` streaming with TLS |
| `russh` + `russh-keys` | `0.49` | Pure-Rust async SSH2 client & local TCP port-forwarding tunnel manager |
| `aes-gcm` + `rand` + `sha2` + `hmac` + `hex` + `base64` | `0.10` / `0.8` / `0.10` / `0.12` | AES-256-GCM credential encryption, HKDF/SHA-256 key derivation, and HMAC webhook signing |
| `blake3` | `1.5` | High-speed deterministic Level-2 row/chunk checksum verification |
| `sqlparser` | `0.53` | Multi-dialect SQL AST parsing for `is_read_only` enforcement and destructive query detection |
| `tokio-cron-scheduler` | `0.13` | Embedded async cron scheduler for automated backups and retention pruning |
| `serde` + `serde_json` | `1.0` | JSON serialization for API contracts, `NormalizedSchema`, `config_json`, and `manifest.json` |
| `chrono` + `rust_decimal` + `uuid` | `0.4` / `1.36` / `1.12` | Lossless temporal, arbitrary-precision decimal, and UUID representations in `CanonicalValue` |
| `regex` | `1.11` | Bounded regex engine for regex-capture column splitting |
| `flate2` + `tar` + `csv` | `1.0` / `0.4` / `1.3` | Streaming `.sql.gz`, `.otdb.tar.gz` archive packaging/extraction, and CSV export |
| `reqwest` | `0.12` | Outbound webhook notifications (`rustls-tls`, no OpenSSL system dependency) |
| `thiserror` + `anyhow` + `tracing` + `tracing-subscriber` | `2.0` / `1.0` / `0.1` / `0.3` | Structured error taxonomy and JSON/console observability logging |
| `async-trait` + `futures` + `bytes` + `tokio-util` | `0.1` / `0.3` / `1.9` / `0.7` | Async `DatabaseDriver` trait dispatch, stream adapters, and `CancellationToken` job control |

### Frontend Packages (`frontend/package.json` — Node 22 LTS / Vite 6)
| Package | Version | Purpose |
| :--- | :--- | :--- |
| `react` + `react-dom` + `react-router` | `^19.0.0` / `^7.1.0` | Core SPA UI framework and client-side workspace routing |
| `@tanstack/react-query` | `^5.64.0` | Server-state caching, optimistic mutations, and connection/schema invalidation |
| `@tanstack/react-table` + `@tanstack/react-virtual` | `^8.20.6` / `^3.11.3` | Virtualized high-density data grid, column mapping table, and schema diff viewer |
| `@codemirror/view` + `@codemirror/state` + `@codemirror/lang-sql` + `@uiw/react-codemirror` | `^6.x` / `^4.23.0` | Multi-tab SQL editor with dialect syntax highlighting, selection ranges, and schema autocomplete |
| `tailwindcss` + `@tailwindcss/vite` + `lucide-react` + `clsx` + `tailwind-merge` + `class-variance-authority` | `^4.0.0` / `^0.474.0` | Styling engine and `shadcn/ui` component primitives |
| `@radix-ui/react-*` (dialog, tabs, select, tree/accordion, dropdown-menu, tooltip, checkbox, switch, toast, popover) | `^1.x` / `^2.x` | Accessible headless `shadcn/ui` dialogs, confirmation modals, wizards, and menus |
| `zod` + `react-hook-form` + `@hookform/resolvers` | `^3.24.0` / `^7.54.0` | Strict client-side form validation for connections, split rules, and cron schedules |

### E2E Verification Tooling (`/.agents/playwright/package.json`)
| Package | Version | Purpose |
| :--- | :--- | :--- |
| `@playwright/test` | `^1.50.0` | Browser-driven E2E verification across all 5 primary navigation workflows |

---

## 3. Target System Architecture & Extended Metadata Schema

### High-Level Component Architecture
```
+-----------------------------------------------------------------------------------+
|                        Browser SPA (React + TypeScript + Vite)                    |
|  [Connections & Explorer] [SQL Editor & Grid] [Migrate & Copy] [Backups] [Jobs]   |
+-------------------------+-----------------------------------+---------------------+
                          | REST JSON (/api/*)                | SSE (/api/jobs/{id}/events)
                          v                                   v
+-----------------------------------------------------------------------------------+
|                       OTDB Rust Backend (Axum + Tokio Runtime)                    |
|                                                                                   |
|  +--------------------+  +-----------------------+  +--------------------------+  |
|  | Security & Vault   |  | SQL Guardrail Engine  |  | Open-Core Extension Host |  |
|  | - AES-256-GCM      |  | - sqlparser AST check |  | - RowInterceptor         |  |
|  | - ReadOnly Guard   |  | - Destructive 409 Gate|  | - AuthProvider / Policy  |  |
|  | - russh Tunnel Mgr |  | - Limit & DML Preview |  | - AuditSink              |  |
|  +--------------------+  +-----------------------+  +--------------------------+  |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  |                    Job Orchestrator & Cron Retention Runner                 |  |
|  |  - MigrationWorker (Keyset Batch + Split/Transform + Checkpoint Resume)     |  |
|  |  - CopyWorker & SchemaDiffEngine      - RecheckVerifier (COUNT + BLAKE3)    |  |
|  |  - BackupArchiveWriter & SafeRestorer - SSE Broadcast + job_logs Persistence|  |
|  +-----------------------------------------------------------------------------+  |
|                                                                                   |
|  +-----------------------------------------------------------------------------+  |
|  |             Unified DatabaseDriver Trait & CanonicalValue Pipeline          |  |
|  |   [PostgresDriver (sqlx + COPY)]  [MySqlMariaDriver]  [SqliteDriver]        |  |
|  +-----------------------------------------------------------------------------+  |
+-------------------+-----------------------------------------+---------------------+
                    |                                         |
                    v                                         v
     +-----------------------------+           +-----------------------------+
     | Embedded SQLite Metadata DB |           | Target / Source Databases   |
     | /data/otdb_meta.db (WAL)    |           | Postgres | MySQL | MariaDB  |
     | + /data/backups/*.tar.gz    |           | SQLite | host.docker.intern |
     +-----------------------------+           +-----------------------------+
```

### Complete SQLite Metadata Schema (`backend/migrations/0001_otdb_meta.sql`)
Preserves every column of the PRD's 4 core tables while adding production SSH/SSL, preset, audit log, query workspace, and backup inventory extensions:

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE connections (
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
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE mapping_presets (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    source_engine TEXT NOT NULL,
    target_engine TEXT NOT NULL,
    is_builtin BOOLEAN NOT NULL DEFAULT 0,
    rules_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE jobs (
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

CREATE TABLE job_checkpoints (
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

CREATE TABLE job_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    level TEXT NOT NULL,
    phase TEXT NOT NULL,
    table_name TEXT,
    message TEXT NOT NULL,
    meta_json TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_job_logs_job_id ON job_logs(job_id, id);

CREATE TABLE backup_schedules (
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

CREATE TABLE backup_archives (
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

CREATE TABLE saved_snippets (
    id TEXT PRIMARY KEY,
    connection_id TEXT REFERENCES connections(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    sql_text TEXT NOT NULL,
    tags_json TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE query_history (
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

CREATE TABLE audit_events (
    id TEXT PRIMARY KEY,
    event_type TEXT NOT NULL,
    actor TEXT NOT NULL DEFAULT 'local_operator',
    resource_type TEXT NOT NULL,
    resource_id TEXT,
    details_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
```

### Phase 8 Metadata Extension (`backend/migrations/0002_analysis_reports.sql`)
```sql
CREATE TABLE analysis_reports (
    id TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    database_name TEXT,
    health_score INTEGER NOT NULL,
    summary_json TEXT NOT NULL,
    findings_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_analysis_reports_conn ON analysis_reports(connection_id, created_at DESC);
```

---

## 4. File & Component Matrix (Excluding Test Files)

> Per engineering standards, test files and test scripts are strictly excluded from this matrix and documented exclusively in Section 7 (Verification Checklist).

### 4.1 Root Infrastructure & Container Packaging
| File Path | Action | Responsibility & Key Symbols |
| :--- | :--- | :--- |
| `.gitignore` | Add | Safeguards `/.agents`, `test`, `/.codegraph`, `/.github`, `target/`, `node_modules/`, `dist/`, `.env`, `*.db*`, `backups/` |
| `.env.example` | Add | Masked environment template (`OTDB_SECRET_KEY=***`, `OTDB_DATA_DIR=./data`, `OTDB_BIND_ADDR=0.0.0.0:8080`, `RUST_LOG=info`) |
| `LICENSE` | Add | Standard Apache License 2.0 text for open-core distribution |
| `Dockerfile` | Add | 3-stage build: Stage 1 `node:22-alpine` builds `frontend/dist`; Stage 2 `rust:1.85-bookworm` compiles `otdb-server` release binary; Stage 3 `debian:bookworm-slim` runtime with non-root `otdb` user |
| `docker-compose.yml` | Add | Production compose service exposing `8080:8080`, mounting `otdb_data:/data`, and configuring `extra_hosts: ["host.docker.internal:host-gateway"]` |

### 4.2 Rust Backend (`backend/`)
| File Path | Action | Targeted Structs, Traits & Functions |
| :--- | :--- | :--- |
| `backend/Cargo.toml` | Add | Crate manifest, feature flags, release LTO profile |
| `backend/migrations/0001_otdb_meta.sql` | Add | Embedded SQLite metadata DDL (`connections`, `mapping_presets`, `jobs`, `job_checkpoints`, `job_logs`, `backup_schedules`, `backup_archives`, `saved_snippets`, `query_history`, `audit_events`) |
| `backend/src/main.rs` | Add | `main()`, tracing setup, `AppConfig::from_env()`, SQLite bootstrap, cron scheduler spawn, graceful `SIGTERM` job pause handler |
| `backend/src/config.rs` | Add | `AppConfig`, `SecretMasterKey::from_env()` (validates 32-byte base64/hex `OTDB_SECRET_KEY` or fails fast with clear guidance) |
| `backend/src/error.rs` | Add | `AppError` enum (`ReadOnlyViolation`, `ConfirmationRequired`, `Validation`, `Driver`, `Crypto`, `NotFound`, `Conflict`), `IntoResponse` RFC-7807 JSON problem serializer |
| `backend/src/state.rs` | Add | `AppState` holding `SqlitePool`, `CredentialVault`, `TunnelManager`, `DriverRegistry`, `JobManager`, `CronService`, `ExtensionRegistry` |
| `backend/src/db/meta.rs` | Add | `init_meta_pool()`, migration runner, built-in type-mapping preset seeder |
| `backend/src/db/repo_connections.rs` | Add | `ConnectionRepo`: `list`, `get`, `create`, `update` (preserving existing encrypted blobs when secret fields are omitted!), `delete` |
| `backend/src/db/repo_jobs.rs` | Add | `JobRepo`: `create_job`, `update_status`, `upsert_checkpoint`, `list_checkpoints`, `append_log`, `list_logs_since`, `mark_interrupted_on_boot` |
| `backend/src/db/repo_presets.rs` | Add | `PresetRepo`: CRUD for `mapping_presets` |
| `backend/src/db/repo_queries.rs` | Add | `QueryWorkspaceRepo`: CRUD for `saved_snippets` and bounded retention for `query_history` |
| `backend/src/db/repo_backups.rs` | Add | `BackupRepo`: CRUD for `backup_schedules` and `backup_archives` |
| `backend/src/security/crypto.rs` | Add | `CredentialVault`: `encrypt_secret(&[u8]) -> Vec<u8>`, `decrypt_secret(&[u8]) -> Zeroizing<Vec<u8>>` using AES-256-GCM 96-bit CSPRNG nonces |
| `backend/src/security/ssh_tunnel.rs` | Add | `TunnelManager`, `SshTunnelHandle`: async `russh` local loopback forwarder (`127.0.0.1:ephemeral -> remote_host:remote_port`) with ref-counted lifecycle & keepalive |
| `backend/src/security/readonly.rs` | Add | `enforce_writable_connection(&ConnectionProfile)`, `ReadOnlyGuard` middleware/service helper |
| `backend/src/security/sql_guard.rs` | Add | `inspect_sql_statements(engine, sql)`: `sqlparser` AST analyzer returning `SqlClassification { is_mutating, is_destructive, destructive_reasons, statement_ranges }` |
| `backend/src/core/schema.rs` | Add | `NormalizedSchema`, `SchemaNamespace`, `NormalizedTable`, `NormalizedColumn`, `CanonicalDataType`, `PrimaryKeyDef`, `ForeignKeyDef`, `IndexDef`, `SequenceDef`, `CharsetCollation` |
| `backend/src/core/value.rs` | Add | `CanonicalValue` enum, `CanonicalRow`, lossless type coercions, `write_canonical_hash_bytes(&mut blake3::Hasher)` |
| `backend/src/core/identifiers.rs` | Add | `quote_ident(engine, &str)` (strict `"` / `` ` `` escaping preventing identifier SQL injection) |
| `backend/src/extensions/mod.rs` | Add | Apache 2.0 Open-Core traits: `RowInterceptor`, `AuthProvider`, `PolicyHook`, `AuditSink`, plus default `CommunityExtensionBundle` |
| `backend/src/drivers/mod.rs` | Add | `DatabaseDriver` async trait (`ping`, `introspect_schema`, `execute_query`, `stream_table_batch`, `apply_ddl`, `bulk_insert_batch`, `sync_sequences`, `count_rows`), `DriverRegistry::connect()` |
| `backend/src/drivers/postgres.rs` | Add | `PostgresDriver`: `pg_catalog` introspector, `SET TRANSACTION READ ONLY` wrapper, `tokio-postgres` `COPY ... FROM STDIN` bulk loader, `setval` sequence resetter |
| `backend/src/drivers/mysql.rs` | Add | `MySqlMariaDriver` (handles both MySQL 8+ and MariaDB 10.6+/11+ quirks): `INFORMATION_SCHEMA` introspector, zero-date resilient decoder, multi-row chunked `INSERT` loader, `AUTO_INCREMENT` sync |
| `backend/src/drivers/sqlite.rs` | Add | `SqliteDriver`: `sqlite_master` + `PRAGMA table_xinfo`/`index_list`/`foreign_key_list` introspector, `SQLITE_OPEN_READ_ONLY` enforcement, transactional batch writer |
| `backend/src/migration/type_mapper.rs` | Add | `TypeMappingEngine`: 3-tier resolver (`BuiltinRuleMatrix` $\rightarrow$ `MappingPreset` $\rightarrow$ `ColumnOverride`), precision/unsigned overflow rules, compatibility warning emitter |
| `backend/src/migration/transforms.rs` | Add | `ColumnSplitRule` (`Delimiter`, `CharSlice`, `RegexCapture`), `ValueTransform` (`Trim`, `Lower`, `Upper`, `ZeroDateToNull`, `StripNulBytes`, `EmptyToNull`), `RowProjector::apply()` |
| `backend/src/migration/charset.rs` | Add | `CharsetAnalyzer`: cross-engine encoding & collation mapping (`utf8mb4` $\leftrightarrow$ `UTF8`, `latin1`, ICU collations) and narrowing data-loss warning detector |
| `backend/src/migration/topo.rs` | Add | `DependencyGraph`: Kahn topological table sorter + Tarjan strongly-connected cycle detector, splitting `PreDataDdl` vs `PostDataDdl` |
| `backend/src/migration/ddl_gen.rs` | Add | `DdlGenerator`: target-dialect `CREATE TABLE`, `CREATE INDEX`, `ALTER TABLE ADD CONSTRAINT`, `DROP`, and `TRUNCATE` script builder |
| `backend/src/migration/planner.rs` | Add | `MigrationPlanner::build_plan()`: validates per-table `WHERE` AST, resolves types/splits/charsets/FK order, returns `MigrationPlanResponse` (DDL scripts, estimated counts, warnings) |
| `backend/src/migration/worker.rs` | Add | `MigrationWorker`: executes Pre-Data DDL, composite-PK keyset batch loop (`10,000` default), `job_checkpoints` atomic persistence, resume handler, Post-Data DDL, sequence sync |
| `backend/src/migration/recheck.rs` | Add | `RecheckVerifier`: Level-1 `COUNT(*)` comparator and Level-2 chunked canonical BLAKE3 comparator with binary-search chunk bisection to pinpoint mismatched PKs |
| `backend/src/copy/cloner.rs` | Add | `SameEngineCloner`: orchestrates `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, `DATA_ONLY` with `FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, `TRUNCATE_AND_LOAD` policies |
| `backend/src/copy/schema_diff.rs` | Add | `SchemaDiffEngine::compare(&NormalizedSchema, &NormalizedSchema) -> SchemaDiffReport`: side-by-side table/column/index/FK delta + reviewable `CREATE`/`ALTER` sync DDL |
| `backend/src/query/executor.rs` | Add | `QueryExecutor`: multi-statement/selected-range runner, AST limit wrapper (`1,000` default), inline grid parameterized `UPDATE`/`INSERT`/`DELETE` SQL preview generator |
| `backend/src/query/exporter.rs` | Add | `ResultExporter`: bounded-memory streaming `.csv` and `.json` HTTP response body writers |
| `backend/src/backup/archive.rs` | Add | `ArchiveWriter`: `.sql.gz` logical dump streamer & `.otdb.tar.gz` structured bundle writer (`manifest.json`, `schema.sql`, `post_data.sql`, compressed table data chunks, SHA-256) |
| `backend/src/backup/restore.rs` | Add | `SafeRestoreWorker`: archive path-traversal validator, `manifest.json` pre-flight reader, SHA-256 verifier, optional target DB/schema creator, streaming restore executor |
| `backend/src/backup/scheduler.rs` | Add | `CronBackupService`: `tokio-cron-scheduler` lifecycle, `keep_last_n` post-success retention pruner, HMAC-signed webhook notifier |
| `backend/src/jobs/manager.rs` | Add | `JobManager`: async job queue, `CancellationToken` registry, `tokio::sync::broadcast` SSE hub, throughput (`rows/sec` EWMA) & ETA calculator |
| `backend/src/api/mod.rs` | Add | Axum `/api` router assembly, SPA fallback handler, request body limiters |
| `backend/src/api/health.rs` | Add | `GET /api/health` |
| `backend/src/api/connections.rs` | Add | `GET/POST /api/connections`, `PUT/DELETE /api/connections/{id}`, `POST /api/connections/{id}/test`, `GET /api/connections/{id}/schema` |
| `backend/src/api/migrations.rs` | Add | `POST /api/migrations/plan`, `GET/POST/PUT/DELETE /api/presets`, `POST /api/schema/diff` |
| `backend/src/api/jobs.rs` | Add | `GET/POST /api/jobs`, `GET /api/jobs/{id}`, `POST /api/jobs/{id}/resume`, `POST /api/jobs/{id}/cancel`, `GET /api/jobs/{id}/events` (SSE) |
| `backend/src/api/query.rs` | Add | `POST /api/query/execute`, `POST /api/query/export`, `POST /api/grid/preview-dml`, `GET/POST/DELETE /api/snippets`, `GET /api/query/history` |
| `backend/src/api/backups.rs` | Add | `GET/POST /api/schedules`, `PUT/DELETE /api/schedules/{id}`, `GET /api/backups`, `POST /api/backups/upload`, `GET /api/backups/{id}/manifest`, `GET /api/backups/{id}/download`, `DELETE /api/backups/{id}` |
| `backend/migrations/0002_analysis_reports.sql` | Add | Phase 8 metadata migration adding `analysis_reports` table & index |
| `backend/src/db/repo_analysis.rs` | Add | `AnalysisRepo`: `save_report`, `list_reports`, `get_report`, `delete_report` |
| `backend/src/analysis/mod.rs` | Add | `DatabaseAnalysisService`: orchestrates schema, stats, redundancy, bloat, and optimization checks |
| `backend/src/analysis/redundancy.rs` | Add | `RedundancyAnalyzer`: exact duplicate index, prefix-covered index, unused index, missing FK index, keyless table, and sampled row-redundancy checks |
| `backend/src/analysis/bloat.rs` | Add | `StorageBloatAnalyzer`: table/index size breakdown, dead-tuple/fragmentation metrics (`pg_stat_user_tables`, `DATA_FREE`, `freelist_count`), stale stats detector |
| `backend/src/analysis/explain.rs` | Add | `ExplainAnalyzer`: dialect-aware `EXPLAIN` / `EXPLAIN ANALYZE` runner (rollback-safe for DML) & normalized plan-node tree with seq-scan/sort warnings |
| `backend/src/analysis/optimizer.rs` | Add | `OptimizationAdvisor`: generates reviewable dialect-specific SQL (`CREATE INDEX CONCURRENTLY`, `DROP INDEX`, `ANALYZE`, `VACUUM`, `OPTIMIZE TABLE`) with lock-risk classification |
| `backend/src/api/analysis.rs` | Add | `POST /api/connections/{id}/analyze`, `GET /api/connections/{id}/analysis-reports`, `POST /api/analysis/explain`, `POST /api/analysis/optimize` |

### 4.3 React + TypeScript Frontend (`frontend/`)
| File Path | Action | Targeted Components, Hooks & Modules |
| :--- | :--- | :--- |
| `frontend/package.json` | Add | Scripts (`dev`, `build`, `lint`, `typecheck`) and approved npm dependencies |
| `frontend/tsconfig.json` | Add | Strict TypeScript configuration (`strict: true`, `noUncheckedIndexedAccess: true`) |
| `frontend/vite.config.ts` | Add | Vite bundler config with `/api` dev proxy to `http://127.0.0.1:8080` |
| `frontend/index.html` | Add | SPA root entry document |
| `frontend/src/main.tsx` | Add | React root mount, `QueryClientProvider`, `RouterProvider`, global toast host |
| `frontend/src/index.css` | Add | Tailwind CSS theme tokens, dark/light DBA palette, monospace grid typography |
| `frontend/src/types/api.ts` | Add | Strict TypeScript mirrors of `ConnectionProfile`, `NormalizedSchema`, `MigrationPlan`, `SchemaDiffReport`, `JobRecord`, `JobSseEvent`, `QueryResult`, `BackupManifest` |
| `frontend/src/lib/apiClient.ts` | Add | Typed `fetch` wrapper decoding RFC-7807 errors and surfacing `409 ConfirmationRequired` challenges |
| `frontend/src/hooks/useJobEvents.ts` | Add | Managed `EventSource` hook subscribing to `/api/jobs/{id}/events` with auto-reconnect, log ring buffer, throughput, and ETA state |
| `frontend/src/components/layout/AppShell.tsx` | Add | Primary 5-section navigation rail (`Connections`, `SQL Query`, `Migrate & Copy`, `Backup & Restore`, `Jobs & History`), active connection badge, Read-Only lock indicator |
| `frontend/src/components/ui/*` | Add | Reusable `shadcn/ui` primitives (`Button`, `Dialog`, `Tabs`, `Select`, `Badge`, `Switch`, `Table`, `Tooltip`, `Alert`, `ScrollArea`) |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Add | Connection cards/list, quick status badges, Read-Only lock toggle, Object Explorer split pane |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Add | Engine selector (Postgres/MySQL/MariaDB/SQLite), SSL/TLS tab, SSH Tunnel tab, Read-Only safety switch, "Test Connection" button (preserves existing saved secrets when blank on edit) |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Add | Lazy/searchable tree view of databases, schemas, tables, columns, PKs, FKs, indexes, and sequences with quick actions ("Browse Data", "Generate SELECT", "Copy DDL") |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | Add | Multi-tab SQL workspace paired with Connection/Database switcher, Object Explorer sidebar, Saved Snippets drawer, and Query History drawer |
| `frontend/src/features/query/SqlCodeEditor.tsx` | Add | CodeMirror 6 SQL instance wired to `NormalizedSchema` completion source, `Ctrl/Cmd+Enter` Run All / Run Selection keybindings |
| `frontend/src/features/query/DataGridPanel.tsx` | Add | Virtualized TanStack Table with server-side pagination, column sort/filter, inline cell editing, row insertion/deletion staging, and CSV/JSON export triggers |
| `frontend/src/features/query/DmlPreviewModal.tsx` | Add | Displays exact parameterized `UPDATE` / `INSERT` / `DELETE` SQL generated from staged inline grid edits prior to user commit |
| `frontend/src/features/query/DestructiveConfirmModal.tsx` | Add | High-visibility warning dialog triggered on `409 ConfirmationRequired` (`DROP`, `TRUNCATE`, `UPDATE`/`DELETE` without `WHERE`) requiring explicit confirmation |
| `frontend/src/features/migrate/MigrateAndCopyPage.tsx` | Add | Mode hub switching between **Cross-Engine Migration Wizard**, **Same-Engine Clone Wizard**, and **Schema Diff & Sync** |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Add | Source/Target selector (blocking Read-Only targets), table selection matrix, column checkboxes, and per-table SQL `WHERE` filter editor |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | Add | 3-tier type mapping editor (Preset selector + Per-Column override), interactive Column Split builder (Delimiter / Slice / Regex live sample preview), value transform toggles, and Charset/Collation narrowing alert banner |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Add | Pre-flight DDL preview (`Pre-Data` & `Post-Data`), FK topological order visualization, batch size & Level-1/Level-2 Recheck configuration, and "Start Job" trigger |
| `frontend/src/features/migrate/SameEngineCloneWizard.tsx` | Add | One-click SQLyog-style copy wizard (`SCHEMA_AND_DATA` / `SCHEMA_ONLY` / `DATA_ONLY` $\times$ `FAIL_IF_EXISTS` / `DROP_AND_RECREATE` / `TRUNCATE_AND_LOAD`) |
| `frontend/src/features/migrate/SchemaDiffPanel.tsx` | Add | Side-by-side source vs target schema diff viewer with reviewable/downloadable `CREATE` / `ALTER` sync script |
| `frontend/src/features/backups/BackupPage.tsx` | Add | On-demand backup creator (`.sql.gz` / `.otdb.tar.gz`), Cron Schedule manager with `keep_last_n` retention & webhook config, and Archive inventory list |
| `frontend/src/features/backups/RestorePage.tsx` | Add | Archive upload dropzone, `manifest.json` pre-flight inspector, optional target DB/schema creator, and live SSE-streamed restore wizard |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Add | Live Job Monitor (`rows/sec`, ETA, per-table checkpoint progress bars, streaming SSE log console), `Resume` / `Cancel` / `Run Recheck` controls, Level-2 mismatched-PK report viewer, and historical Audit Log |
| `frontend/src/features/analysis/AnalyzePage.tsx` | Add | Connection/database health scorecard, storage & bloat breakdown table, stale statistics alerts, and historical `analysis_reports` trend list |
| `frontend/src/features/analysis/RedundancyPage.tsx` | Add | Duplicate/prefix/unused index findings, missing FK index alerts, keyless table & schema/data redundancy checks |
| `frontend/src/features/analysis/OptimizePage.tsx` | Add | Interactive query `EXPLAIN` / `EXPLAIN ANALYZE` plan tree (`ExplainPlanViewer`) & reviewable remediation SQL (`OptimizationActionsModal`) with lock-impact badges and `409 ConfirmationRequired` gate |

---

## 5. Step-by-Step Sequential Execution Phases

### Phase 0: Repository Initialization, Safeguards & Monorepo Scaffolding
1. Initialize Git repository (if still uninitialized), enforce `.gitignore` safeguards (`/.agents`, `test`, `/.codegraph`, `/.github`, build artifacts, secrets, local DBs), and run `codegraph init`.
2. Create `.env.example` (masked placeholders only), Apache 2.0 `LICENSE`, root `backend/` Cargo workspace, and `frontend/` Vite React TypeScript scaffold.
3. Verify zero-warning baseline build for both `cargo check` and `npm run typecheck`.

### Phase 1 (PRD Milestone 1A): Metadata Store, AES-256-GCM Vault & SSH/TLS Transport
1. Implement `backend/migrations/0001_otdb_meta.sql` and `init_meta_pool()` in SQLite WAL mode with automatic startup recovery marking orphaned `'running'` jobs from abrupt container kills as `'paused_error'`.
2. Build `CredentialVault` (`aes-gcm`) with 32-byte key validation from `OTDB_SECRET_KEY`, random 12-byte nonces, authenticated envelope versioning, and `Zeroizing` memory hygiene.
3. Build `TunnelManager` (`russh`) supporting password and PEM/OpenSSH private-key (+ passphrase) authentication, binding ephemeral `127.0.0.1` ports that database pools connect through transparently.
4. Implement `ConnectionRepo` ensuring `PUT /api/connections/{id}` preserves existing `encrypted_password` and `encrypted_ssh_*` columns whenever secret inputs are omitted (`null`) during profile metadata edits.

### Phase 2 (PRD Milestone 1B): Multi-Engine Drivers, Read-Only Guard & Schema Introspection + Explorer UI
1. Define `NormalizedSchema` and `DatabaseDriver` trait, then implement `PostgresDriver`, `MySqlMariaDriver`, and `SqliteDriver` catalog introspectors (`pg_catalog`, `INFORMATION_SCHEMA`, `sqlite_master` + `PRAGMA`).
2. Enforce `is_read_only` across `enforce_writable_connection()` and driver session opening (`SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY` / `SET SESSION transaction_read_only = 1` / `SQLITE_OPEN_READ_ONLY`).
3. Expose `GET /api/health`, `GET/POST/PUT/DELETE /api/connections`, `POST /api/connections/{id}/test`, and `GET /api/connections/{id}/schema`.
4. Build Frontend `AppShell`, `ConnectionsPage`, `ConnectionFormModal` (with SSL/SSH tabs & Read-Only lock badge), and `ObjectExplorerTree`.

### Phase 3 (PRD Milestone 2): Multi-Tab SQL Editor, AST Guardrails, Data Grid & Streaming Export
1. Implement `sql_guard.rs` using `sqlparser` to detect mutating queries on read-only connections (`403`) and destructive queries (`DROP`, `TRUNCATE`, `ALTER ... DROP`, `UPDATE`/`DELETE` without `WHERE`) returning `409 ConfirmationRequired` with affected AST statement summaries.
2. Implement `QueryExecutor` (selected SQL range execution, safe `1,000` default limit, timing metrics, `query_history` logging, `saved_snippets` CRUD, and parameterized DML preview generation for inline grid edits) plus streaming `.csv` / `.json` `ResultExporter`.
3. Build `SqlWorkspacePage`, multi-tab `SqlCodeEditor` (CodeMirror 6 with `NormalizedSchema` autocomplete), `DataGridPanel` (inline cell staging + `DmlPreviewModal`), and `DestructiveConfirmModal`.

### Phase 4 (PRD Milestone 3A): Cross-Engine Migration Planner, Split/Transform Pipeline & Same-Engine Diff
1. Implement `TypeMappingEngine` seeding built-in rules (`MySQL/MariaDB <-> Postgres <-> SQLite`) and supporting 3-tier resolution (`Builtin` $\rightarrow$ `Preset` $\rightarrow$ `ColumnOverride`).
2. Implement `RowProjector` for multi-column splitting (`Delimiter`, UTF-8 `CharSlice`, bounded `RegexCapture`) and value transforms (`Trim`, `Lower`, `Upper`, `ZeroDateToNull`, `StripNulBytes`, `EmptyToNull`), plus `CharsetAnalyzer` narrowing warnings.
3. Implement `DependencyGraph` (Kahn + Tarjan SCC) and `DdlGenerator` splitting `PreDataDdl` and `PostDataDdl`, plus `SchemaDiffEngine` generating side-by-side `CREATE` / `ALTER` sync scripts.
4. Expose `POST /api/migrations/plan`, `/api/presets`, and `POST /api/schema/diff`.

### Phase 5 (PRD Milestone 3B): Resumable Batch Worker, SSE Telemetry, Same-Engine Cloner & Wizard UI
1. Implement `JobManager` (`CancellationToken`, `tokio::sync::broadcast` SSE stream `GET /api/jobs/{id}/events` with `job_logs` replay, `rows/sec` EWMA, and ETA).
2. Implement `MigrationWorker` and `SameEngineCloner`:
   - Stream source batches (`10,000` rows default) ordered by primary key tuple (`WHERE pk_tuple > last_pk_json AND (user_where)`).
   - Pass rows through `ExtensionRegistry::row_interceptor`, `RowProjector` splits/transforms, and bulk load into target (`tokio-postgres` `COPY FROM STDIN` for Postgres; multi-row parameterized `INSERT` batches for MySQL/MariaDB/SQLite).
   - Commit target batch and atomically update `job_checkpoints` (`last_pk_json`, `rows_processed`, `status`).
   - Implement `POST /api/jobs/{id}/resume` and `POST /api/jobs/{id}/cancel`, plus post-load FK/index creation and sequence / `AUTO_INCREMENT` high-water synchronization.
3. Build Frontend `MigrateAndCopyPage` (`TableFilterStep`, `MappingAndSplitStep`, `PlanReviewStep`), `SameEngineCloneWizard`, `SchemaDiffPanel`, and `JobsHistoryPage` live SSE console.

### Phase 6 (PRD Milestone 4): Post-Migration Data Recheck, Backup/Restore, Cron Scheduler & Open-Core Hooks
1. Implement `RecheckVerifier`:
   - **Level 1:** Exact `COUNT(*)` comparison (honoring per-table `WHERE` filters).
   - **Level 2:** Streaming keyset chunks hashed via `CanonicalValue::write_canonical_hash_bytes` (`blake3`), bisecting mismatched chunks to report exact mismatched PKs and column diffs.
2. Implement `ArchiveWriter` (`.sql.gz` and `.otdb.tar.gz` with `manifest.json`, `schema.sql`, `post_data.sql`, data chunks, and SHA-256 digests) and `SafeRestoreWorker` (zip-slip/tar path validation, checksum check, optional target DB/schema creation, SSE restore progress).
3. Implement `CronBackupService` (`tokio-cron-scheduler`, post-success `keep_last_n` archive pruning, HMAC webhook dispatch) and finalize Apache 2.0 `extensions/mod.rs` trait hooks + `audit_events` sink.
4. Build `BackupPage` (on-demand backup modal, schedule/retention manager, archive inventory) and `RestorePage` (archive uploader, manifest inspector, restore wizard), plus Level-2 Recheck diff report UI.

### Phase 7: Docker Compose Packaging, Cross-Engine Verification & `.agents` Sync
1. Finalize multi-stage `Dockerfile` and `docker-compose.yml` (`8080:8080`, `/data` volume, `host.docker.internal:host-gateway`).
2. Execute full Pre-Testing Spec & Edge-Case Audit, run Rust/TypeScript linters, integration suites, and Playwright E2E checks, update `/.agents/*` documentation, and publish `docs/plans/YYYYMMDD_<slug>_summary.md`.

### Phase 8 (PRD Milestone 5): Database Analysis, Optimization, Redundancy Check & Maintenance
1. Add `backend/migrations/0002_analysis_reports.sql` (`analysis_reports` table) and `AnalysisRepo` (`repo_analysis.rs`).
2. Extend engine drivers (`PostgresDriver`, `MySqlMariaDriver`, `SqliteDriver`) with read-only telemetry queries for index usage stats, table/index sizes, dead-tuple/fragmentation metrics, and `last_analyze` timestamps, gracefully degrading when optional extensions (`pg_stat_statements`, `performance_schema`) are unavailable.
3. Implement `RedundancyAnalyzer` (duplicate, prefix-covered, and unused indexes; unindexed FKs; keyless tables; optional sampled duplicate-row check) and `StorageBloatAnalyzer` (size & fragmentation scoring).
4. Implement `ExplainAnalyzer` (multi-dialect `EXPLAIN` / `EXPLAIN ANALYZE` wrapped in `ROLLBACK` for DML, normalized node tree) and `OptimizationAdvisor` (non-blocking remediation DDL/maintenance generator with `is_read_only` `403` and `409 ConfirmationRequired` lock-impact gating).
5. Expose `/api/connections/{id}/analyze`, `/api/connections/{id}/analysis-reports`, `/api/analysis/explain`, and `/api/analysis/optimize` in `api/analysis.rs`.
6. Build Frontend `AnalyzePage`, `RedundancyPage`, and `OptimizePage` (with `ExplainPlanViewer` and `OptimizationActionsModal`), and wire the split `Backup` / `Restore` and `Analyze` / `Redundancy` / `Optimize` routes into `AppShell`.

---

## 6. Risk, Edge-Case & Compatibility Analysis

| Risk / Edge Case | Failure Mode if Unaddressed | Mitigation Engineered into Plan |
| :--- | :--- | :--- |
| **PostgreSQL NUL-Byte (`0x00`) Rejection** | MySQL `VARCHAR`/`TEXT` allows embedded `\0` bytes, which immediately abort PostgreSQL `COPY` / `INSERT` with `invalid byte sequence for encoding "UTF8": 0x00`. | Enable `StripNulBytes` transform automatically (with planner notice) whenever target engine is PostgreSQL text/json columns. |
| **MySQL Zero-Dates (`0000-00-00 00:00:00`) & Unsigned 64-Bit Overflow** | Crashes Rust `chrono::NaiveDateTime` decoding and overflows signed PostgreSQL `BIGINT` (`i64::MAX`). | Decode MySQL raw temporal zero-values cleanly via `ZeroDateToNull` transform; map `INT UNSIGNED` $\rightarrow$ `BIGINT` and `BIGINT UNSIGNED` $\rightarrow$ `NUMERIC(20,0)` in Tier-1 defaults. |
| **Mid-Batch Crash & Duplicate Rows on Resume** | Crash occurring after target DB `COMMIT` but before SQLite `job_checkpoints` write could re-send the last `10,000`-row batch upon `POST /api/jobs/{id}/resume`. | On the first resumed batch for a `'copying'` table, use idempotent conflict-safe upsert/ignore (`ON CONFLICT (pk) DO NOTHING` / `INSERT IGNORE`) before switching back to fast `COPY` / bulk `INSERT` for subsequent batches. |
| **Keyless Source Tables** | Cursor pagination (`pk > last_pk`) is impossible without a unique key; naive `LIMIT/OFFSET` drifts and slows quadratically ($O(N^2)$). | Planner flags keyless tables upfront; worker streams keyless tables in a single server-side cursor transaction without `OFFSET` and safely `TRUNCATE`s + restarts only that table if interrupted mid-stream. |
| **Cyclic Foreign Keys on Cloud DBs without Superuser** | `CREATE TABLE` or `INSERT` fails on mutual/self-referencing FKs when `session_replication_role = replica` is denied (RDS/Supabase). | Split DDL into `PreDataDdl` (tables + PKs only) $\rightarrow$ Data Load $\rightarrow$ `PostDataDdl` (indexes + FKs + sequence sync), requiring zero superuser privileges. |
| **False Positives in Level-2 Checksum Recheck** | `12.50` vs `12.5`, `JSON` whitespace/key order, or timezone offsets trigger bogus hash mismatches across MySQL $\leftrightarrow$ PostgreSQL. | `CanonicalValue::write_canonical_hash_bytes` normalizes decimals (`Decimal::normalize()`), parses & canonically sorts JSON keys, normalizes timestamps to UTC microseconds, and projects configured source splits/transforms before hashing. |
| **Partial Connection Update Overwriting Encrypted Secrets** | Editing a connection's name or `is_read_only` flag from the UI sends empty password fields, wiping `encrypted_password` with `NULL`/empty blob. | `UpdateConnectionRequest` uses tri-state secret semantics (`KeepExisting`, `SetNew(String)`, `Clear`); omitted secrets strictly preserve existing `encrypted_*` columns. |
| **Writable CTEs & Multi-Statement Guardrail Bypass** | `WITH d AS (DELETE FROM users RETURNING *) SELECT * FROM d` bypasses prefix string checks on `SELECT`. | Recursive `sqlparser` AST visitor walks CTE bodies, subqueries, and every statement in a multi-statement batch, coupled with DB-engine `READ ONLY` transaction enforcement. |
| **Archive Upload Tar/Gzip Path Traversal & Zip Bombs** | Malicious `.otdb.tar.gz` uploaded to `POST /api/backups/upload` writes `../../etc/cron.d` or exhausts disk. | Reject non-relative paths, `..` components, symlinks/hardlinks, and enforce bounded decompressed stream byte limits during tar extraction. |
| **Axum 0.8 Path Parameter Syntax Change** | Using legacy `/:id` routes panics at startup on Axum `0.8`. | Standardize all Axum `0.8` route definitions on brace syntax (`/api/connections/{id}`, `/api/jobs/{id}/resume`). |
| **Table Locking During Live Optimization (`OPTIMIZE` / `VACUUM FULL` / `CREATE INDEX`)** | Running blocking maintenance commands on busy production tables stalls application reads/writes. | `OptimizationAdvisor` defaults to online/non-blocking variants (`CREATE INDEX CONCURRENTLY`, `ANALYZE`, `VACUUM` without `FULL`, `ALGORITHM=INPLACE, LOCK=NONE`) and surfaces explicit lock-risk warnings behind `409 ConfirmationRequired`. |
| **Optional Telemetry Privilege / Extension Variance** | `pg_stat_statements` or `performance_schema` may be disabled or restricted for non-superuser DB accounts. | `DatabaseAnalysisService` probes capabilities upfront, gracefully degrades missing telemetry sections with clear capability notices, and still completes structural redundancy & schema checks. |
| **Side Effects from `EXPLAIN ANALYZE` on Mutating Queries** | Running `EXPLAIN ANALYZE DELETE/UPDATE ...` actually mutates rows if not rolled back. | `ExplainAnalyzer` enforces `is_read_only` (`403`) on mutating ASTs and wraps any explicitly confirmed DML `EXPLAIN ANALYZE` inside `BEGIN ... ROLLBACK`. |

---

## 7. Verification Checklist & Commit Categorization

### Automated Compiler, Linter & Test Suite Commands
1. **Rust Static Analysis & Compilation:**
   - `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
   - `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`
2. **Rust Unit & Multi-Engine Integration Tests:**
   - `cargo test --manifest-path backend/Cargo.toml -- --nocapture`
   - Covers: AES-256-GCM roundtrip & tamper rejection; `sqlparser` read-only & destructive AST classification; 3-tier type mapping & UTF-8/regex column splitting; topological FK cycle splitting; SQLite $\leftrightarrow$ MySQL $\leftrightarrow$ MariaDB $\leftrightarrow$ PostgreSQL migration, mid-transfer interrupt + `resume` zero-duplicate assertion, Level-1 & Level-2 BLAKE3 recheck (including intentional row corruption detection), `.otdb.tar.gz` backup/retention/restore roundtrip.
3. **Frontend Type-Check, Lint & Production Bundle:**
   - `npm --prefix frontend run typecheck`
   - `npm --prefix frontend run lint`
   - `npm --prefix frontend run build`
4. **Container & Cross-OS Host Reachability Check:**
   - `docker compose build`
   - `docker compose up -d`
   - Verify `GET http://localhost:8080/api/health` returns `200 OK` and containerized OTDB connects to host-bound PostgreSQL/MySQL via `host.docker.internal`.
5. **Playwright End-to-End Browser Suite (Housed in `/.agents/playwright/`):**
   - `npx --prefix .agents/playwright playwright test`
   - Verifies: creating normal & Read-Only connections, browsing Object Explorer tree, multi-tab SQL execution + destructive `DROP`/`DELETE`-without-`WHERE` confirmation modal + inline grid edit SQL preview + CSV/JSON export, cross-engine migration with column split + forced pause/resume + Level-2 recheck green badge, same-engine clone + schema diff DDL preview, `.otdb.tar.gz` backup + restore live SSE console, and running a Database Analysis & Redundancy scan with `EXPLAIN` plan inspection and confirmation-gated optimization SQL preview.

### Proposed Milestone Commit Categorization (Manual / User-Approved Commits Only)
- **Phase 0 (Workspace & Monorepo Scaffold):** `No category`
- **Phases 1–2 (Milestone 1 — Metadata DB, Vault, SSH/TLS, Drivers & Explorer):** `#minor`
- **Phase 3 (Milestone 2 — Multi-Tab SQL Editor, AST Guardrails & Data Grid):** `#minor`
- **Phases 4–5 (Milestone 3 — Cross-Engine Migration Planner, Resumable Worker, Clone & Diff):** `#minor`
- **Phases 6–7 (Milestone 4 — Level-2 Recheck, Backups/Cron/Restore, Open-Core & Docker Release):** `#major`
- **Phase 8 (Milestone 5 — Database Analysis, Optimization, Redundancy Check & Maintenance):** `#minor`
