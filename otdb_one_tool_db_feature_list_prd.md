# OTDB (One Tool DB) — Complete Feature List & Product Requirements Document (PRD)

> **Instructions for Antigravity:** Use this document as the authoritative specification for system architecture, SQLite metadata schema, API contracts, and milestone-by-milestone implementation. Build modularly, keep the core clean and extensible, prioritize data safety, and ensure cross-OS compatibility via Docker Compose.

---

## Part 1: Complete Master Feature List

### 1. Connections & Workspace Management
* **Multi-Engine Drivers:** PostgreSQL, MySQL, MariaDB, and SQLite (extensible trait architecture for additional engines later).
* **Security & Connectivity:** SSL/TLS support, SSH tunneling, and local SQLite metadata storage with AES-256-GCM encrypted credentials.
* **Safety Modes:** "Read-Only" tag/lock on connections to block accidental writes, DDL changes, restores, or target migration writes.
* **Object Explorer:** Tree view of databases, schemas, tables, columns, primary keys, foreign keys, indexes, and sequences.

### 2. Cross-Engine Migration Service (e.g., MySQL $\leftrightarrow$ PostgreSQL)
* **Selective Data Filtering:** Choose specific tables, toggle individual columns, and attach an optional SQL `WHERE` clause per table (e.g., `created_at >= '2026-01-01'`) to migrate subsets of rows.
* **Data Type Mapping & Overrides:** Automatic cross-engine type conversion (e.g., `TINYINT(1)` $\rightarrow$ `BOOLEAN`, `DATETIME` $\rightarrow$ `TIMESTAMP`, `INT UNSIGNED` $\rightarrow$ `BIGINT`) with a 3-tier override system:
  1. Built-in Default Rule
  2. Global / Job Preset Rule
  3. Explicit Per-Column Override
* **Column Splitting & Transformations:** Split one source column into multiple target columns (e.g., `full_name` $\rightarrow$ `first_name` + `last_name` via delimiter, position, or regex) and apply value transforms (trim, case normalization, zero-date to `NULL`, NUL-byte sanitization).
* **Charset & Collation Control:** Configure character encoding (e.g., `utf8mb4` $\rightarrow$ `UTF8`) and collations at the target database/table/column level, with warnings when narrowing character sets risks data loss.
* **Dependency & Sequence Ordering:** Topological table ordering for foreign keys (or deferred constraints during load) and automatic post-load sequence / `AUTO_INCREMENT` resets.
* **Resumable Checkpoint Engine:** Persist cursor/keyset checkpoints (`last_pk_json`, `rows_processed`, status) per table in SQLite so dropped connections or restarts resume from the last committed batch without duplicating rows.
* **Post-Migration Data Recheck (Verification):** Optional post-transfer verification pass:
  * **Level 1 (Fast):** Exact `COUNT(*)` comparison per table.
  * **Level 2 (Deep):** Chunked deterministic hash/checksum comparison over ordered primary keys and normalized column values to detect silent truncation, encoding shifts, or missing rows, reporting mismatched keys.

### 3. Same / Similar-Engine Database Copy (SQLyog-Style)
* **One-Click Clone Wizard:** Copy entire databases or selected tables between servers or into a new database/schema on the same server (e.g., `prod_db` $\rightarrow$ `staging_db`).
* **Copy Modes & Conflict Policies:** `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, or `DATA_ONLY`, paired with target handling options (`FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, `TRUNCATE_AND_LOAD`).
* **Constraints & Sequences:** Recreate primary keys, indexes, unique constraints, and foreign keys, and sync sequences/`AUTO_INCREMENT` counters.
* **Schema Diff & Sync:** Side-by-side schema comparison generating reviewable `CREATE` / `ALTER` DDL scripts.

### 4. SQL Querying & Data Browser
* **Multi-Tab SQL Editor:** Syntax highlighting, auto-complete, run-all or run-selected SQL, and execution time / affected-row metrics.
* **Table Data Grid:** Paginated row viewer with sorting, filtering, and safe inline row editing (previewing generated `UPDATE` / `DELETE` SQL before committing).
* **Guardrails, History & Export:** Confirmation prompts for destructive statements (`DROP`, `TRUNCATE`, or `UPDATE`/`DELETE` without `WHERE`), saved snippets, query history, and `.csv` / `.json` export.

### 5. Backup & Restore
* **Backup Export:** Create logical SQL dumps or structured archive bundles (`.sql.gz` or `.otdb.tar.gz` with `manifest.json`, `schema.sql`, and per-table data files) with full, schema-only, or data-only modes.
* **Scheduled Backups & Retention:** Built-in cron scheduler for recurring backups with retention rules (e.g., keep last $N$ backups) and webhook/UI notifications.
* **Safe Restore Engine:** Inspect archive metadata (`manifest.json`), restore into an existing or newly created database/schema, and stream live progress and logs.

### 6. Observability & Open-Core Architecture
* **Live Job Monitor:** Real-time progress, throughput (`rows/sec`), ETA, and streaming logs via Server-Sent Events (SSE).
* **Job History & Audit Log:** Persistent record of migrations, clones, backups, and restores.
* **Open-Core Boundaries:** Apache 2.0 core with clean trait/service hooks for future proprietary Pro/team features (e.g., PII data masking/anonymization, SSO/RBAC, team approvals).

---

## Part 2: Product Requirements Document (PRD)

### 1. Product Overview
* **Name:** OTDB (One Tool DB)
* **Tagline:** Visual cross-engine database migration, cloning, querying, and backup/restore in your browser.
* **Users:** Developers, backend engineers, DBAs, and technical teams across Windows, macOS, and Linux.
* **Licensing & Packaging:** Open-core model with an **Apache 2.0** self-hosted core packaged via **Docker Compose**.

### 2. System Architecture & Tech Stack
* **Backend (Rust):**
  * `axum`, `tokio`, `tower-http` (HTTP API + SSE streaming)
  * `sqlx` (PostgreSQL, MySQL/MariaDB, SQLite) + native bulk/copy helpers (`tokio-postgres` `COPY`)
  * `tokio-cron-scheduler`, `aes-gcm`, `serde`, `serde_json`, `tracing`
* **Frontend (React + TypeScript + Vite):**
  * Tailwind CSS, shadcn/ui, TanStack Table, Monaco Editor or CodeMirror 6
  * TanStack Query + `EventSource` (SSE) for live job progress and logs
* **Metadata Store:** Embedded SQLite database (`otdb_meta.db`) for encrypted connection profiles, mapping presets, migration checkpoints, job history, and backup schedules.
* **Deployment:** Multi-stage `Dockerfile` + `docker-compose.yml` exposing port `8080` with `extra_hosts: ["host.docker.internal:host-gateway"]` so containerized OTDB can reach host-machine databases across Windows, macOS, and Linux.

### 3. Functional Requirements

#### FR-1: Connections & Schema Introspection
* **FR-1.1:** Create, edit, test, and delete connection profiles for MySQL, MariaDB, PostgreSQL, and SQLite.
* **FR-1.2:** Encrypt database passwords and SSH credentials at rest with AES-256-GCM using `OTDB_SECRET_KEY`.
* **FR-1.3:** Enforce `is_read_only = true` in backend middleware so read-only connections block writes, DDL, restores, and target migration writes.
* **FR-1.4:** Introspect catalogs (`INFORMATION_SCHEMA`, `pg_catalog`) into a normalized `NormalizedSchema` JSON model (tables, columns, types, charsets, collations, nullability, primary keys, foreign keys, indexes, sequences).

#### FR-2: Cross-Engine Migration Engine
* **FR-2.1 (Selective Scope):** Select tables, toggle columns, and apply per-table `WHERE` filters.
* **FR-2.2 (Type Mapping & Overrides):** Apply default cross-engine type mappings, global/job presets, and per-column overrides with live DDL preview and compatibility warnings.
* **FR-2.3 (Column Splitting & Transforms):** Split a source column into multiple target columns (delimiter, index/slice, or regex capture groups) and apply transforms (`trim`, `lower`, `upper`, zero-date to `NULL`, NUL-byte cleanup).
* **FR-2.4 (Charset & Collation):** Apply target character sets and collations during DDL generation and warn when narrowing encodings may lose data.
* **FR-2.5 (Resumable Checkpoints):**
  * Transfer rows in configurable batches (default: `10,000` rows), committing each batch and updating `job_checkpoints` (`last_pk_json`, `rows_processed`, `status`) in SQLite.
  * Support `POST /api/jobs/:id/resume` after connection drops or restarts using keyset/cursor progression (`pk > last_pk`) where a primary key exists, with clear fallback/warning for keyless tables.
* **FR-2.6 (Post-Migration Data Recheck):**
  * Optional verification step after transfer:
    1. Row-count (`COUNT(*)`) check per table.
    2. Optional chunked row-hash/checksum verification to detect silent truncation, encoding mismatches, or missing/extra rows, returning mismatched keys.

#### FR-3: Same / Similar-Engine Database Copy
* **FR-3.1:** Copy databases or selected tables within the same engine family (MySQL $\leftrightarrow$ MySQL/MariaDB, PostgreSQL $\leftrightarrow$ PostgreSQL).
* **FR-3.2:** Support `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, and `DATA_ONLY` modes, plus `FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, and `TRUNCATE_AND_LOAD` policies.
* **FR-3.3:** Recreate keys, indexes, constraints, and reset sequences / `AUTO_INCREMENT` values.

#### FR-4: SQL Querying & Data Browser
* **FR-4.1:** Multi-tab SQL editor with run-all / run-selected execution, row limits (default `1,000` rows), execution duration, and row counts.
* **FR-4.2:** Paginated data grid with sorting, filtering, and inline row editing with SQL preview before commit.
* **FR-4.3:** Require confirmation for destructive SQL (`DROP`, `TRUNCATE`, or `UPDATE`/`DELETE` without a `WHERE` clause).
* **FR-4.4:** Export query results to `.csv` and `.json`.

#### FR-5: Backup & Restore
* **FR-5.1:** Export backups as `.sql.gz` or `.otdb.tar.gz` (`manifest.json`, `schema.sql`, and data chunks) with full, schema-only, or data-only options.
* **FR-5.2:** Schedule recurring backups via cron expressions (`tokio-cron-scheduler`) with retention cleanup (`keep_last_n`) and webhook/UI alerts.
* **FR-5.3:** Restore from backup archives into existing or new target databases/schemas with pre-flight manifest inspection and live progress logs.

### 4. Internal SQLite Metadata Schema (`otdb_meta.db`)

```sql
CREATE TABLE connections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    engine TEXT NOT NULL, -- 'postgres' | 'mysql' | 'mariadb' | 'sqlite'
    host TEXT,
    port INTEGER,
    database_name TEXT,
    username TEXT,
    encrypted_password BLOB,
    ssl_mode TEXT DEFAULT 'prefer',
    is_read_only BOOLEAN NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    job_type TEXT NOT NULL, -- 'migration' | 'copy' | 'backup' | 'restore' | 'recheck'
    status TEXT NOT NULL,   -- 'queued' | 'running' | 'paused_error' | 'completed' | 'failed' | 'cancelled'
    source_connection_id TEXT,
    target_connection_id TEXT,
    config_json TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    error_message TEXT
);

CREATE TABLE job_checkpoints (
    job_id TEXT NOT NULL,
    table_name TEXT NOT NULL,
    status TEXT NOT NULL, -- 'pending' | 'copying' | 'verifying' | 'completed' | 'failed'
    last_pk_json TEXT,
    rows_processed INTEGER NOT NULL DEFAULT 0,
    rows_total_estimate INTEGER,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (job_id, table_name),
    FOREIGN KEY (job_id) REFERENCES jobs(id) ON DELETE CASCADE
);

CREATE TABLE backup_schedules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    connection_id TEXT NOT NULL,
    database_name TEXT NOT NULL,
    cron_expr TEXT NOT NULL,
    retention_count INTEGER NOT NULL DEFAULT 7,
    config_json TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT 1,
    last_run_at TEXT,
    next_run_at TEXT,
    FOREIGN KEY (connection_id) REFERENCES connections(id) ON DELETE CASCADE
);
```

### 5. Core API & SSE Endpoints
* `GET /api/health` — Service health and version check.
* `GET / POST / PUT / DELETE /api/connections` + `POST /api/connections/:id/test` — Connection management and connectivity tests.
* `GET /api/connections/:id/schema` — Normalized schema JSON for object explorer and migration planner.
* `POST /api/migrations/plan` — Resolve type mappings, column splits, and charset/collation rules; return DDL and warnings.
* `POST /api/jobs` — Create and enqueue `migration`, `copy`, `backup`, `restore`, or `recheck` jobs.
* `POST /api/jobs/:id/resume` — Resume an interrupted job from `job_checkpoints`.
* `POST /api/jobs/:id/cancel` — Cancel an active job cleanly.
* `GET /api/jobs/:id/events` — SSE stream of progress, throughput, and logs.
* `POST /api/query/execute` — Execute SQL queries and return columns, rows, and timing metadata.
* `GET / POST / PUT / DELETE /api/schedules` + `GET /api/backups` + `POST /api/backups/upload` — Scheduled backups, archive listing, and upload.

### 6. UI Navigation & Build Milestones for Antigravity
* **Primary Navigation:** `Connections` $\rightarrow$ `SQL Query` $\rightarrow$ `Migrate & Copy` $\rightarrow$ `Backup & Restore` $\rightarrow$ `Jobs & History`.
* **Milestone 1:** Monorepo layout (`/backend` Rust Axum, `/frontend` React Vite, `docker-compose.yml`), `otdb_meta.db` schema, encrypted connection CRUD, and MySQL/PostgreSQL schema introspector.
* **Milestone 2:** Multi-tab SQL editor, query execution API, destructive-query guardrails, data grid, and CSV/JSON export.
* **Milestone 3:** Mapping/split/charset planner, batched transfer worker, SSE log stream, and `job_checkpoints` resume support.
* **Milestone 4:** Post-migration recheck (`COUNT(*)` + row-hash check), backup export, `tokio-cron-scheduler` retention runner, and restore flow.