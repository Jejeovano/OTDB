# OTDB Milestone 3 — Implementation Plan (Cross-Engine Migration, Split Migrate/Copy Menu, Resumable Worker & Schema Diff)

> **Parent Plan:** `docs/plans/20261209_otdb_full_platform_plan.md` (Phases 4–5)  
> **Scope Adjustment:** Split the navigation menu into two dedicated top-level entries: **Migrate** (`/migrate`) for Cross-Engine Migration and **Copy** (`/copy`) for Same-Engine Clone & Schema Diff, plus **Jobs & History** (`/jobs`).

---

## 1. Goal & Acceptance Criteria (Definition of Done)

### Functional Outcomes
1. **Cross-Engine Migration Planner (`POST /api/migrations/plan`, `/api/presets`):**
   - Selective table picker, per-column inclusion toggles, and AST-validated per-table `WHERE` filters (`sqlparser`).
   - 3-tier type mapping resolution (`Built-in Default` → `Saved Mapping Preset` → `Per-Column Override`) across PostgreSQL, MySQL, MariaDB, and SQLite.
   - Multi-target column splitting (`Delimiter`, UTF-8 `CharSlice`, bounded `RegexCapture`) and chained value transforms (`Trim`, `Lower`, `Upper`, `ZeroDateToNull`, `StripNulBytes`, `EmptyToNull`).
   - Target charset/collation selection with automated narrowing data-loss warnings (e.g., `utf8mb4` / `UTF8` → `latin1` / `ASCII`).
   - Kahn topological sort + Tarjan strongly-connected component cycle detection splitting DDL into `PreDataDdl` (tables + PKs) and `PostDataDdl` (indexes, FKs, sequence / `AUTO_INCREMENT` sync).
2. **Resumable Batched Migration Worker & Job Manager (`/api/jobs/*`):**
   - `JobManager` managing `CancellationToken` registry, `tokio::sync::broadcast` SSE hub (`GET /api/jobs/{id}/events`) with `job_logs` replay, `rows/sec` EWMA throughput, and ETA calculation.
   - `MigrationWorker` streaming source batches (`10,000` rows default) using composite-PK lexicographical keyset predicates (`last_pk_json`) and keyless table atomic single-transaction fallback.
   - `POST /api/jobs/{id}/resume` resuming from the last committed `job_checkpoints` row with idempotent conflict-safe first-batch replay (`ON CONFLICT DO NOTHING` / `INSERT IGNORE` / `INSERT OR IGNORE`).
   - `POST /api/jobs/{id}/cancel` cleanly aborting active transfers and marking checkpoints/job status.
   - Strict `is_read_only` target enforcement (`HTTP 403`) before any migration or copy job is queued or executed.
3. **Same-Engine Clone & Schema Diff (`POST /api/schema/diff`, `POST /api/jobs` with `job_type: "copy"`):**
   - `SameEngineCloner` supporting `MySQL ↔ MySQL/MariaDB`, `PostgreSQL ↔ PostgreSQL`, and `SQLite ↔ SQLite` across `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, and `DATA_ONLY` modes with `FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, and `TRUNCATE_AND_LOAD` policies, recreating PKs, indexes, FKs, and sequence / `AUTO_INCREMENT` high-water marks.
   - `SchemaDiffEngine` comparing source and target `NormalizedSchema` into a structured `SchemaDiffReport` with reviewable/downloadable `CREATE` and `ALTER` synchronization DDL.
4. **Split Navigation & Frontend Workspaces:**
   - Update `AppShell.tsx` navigation rail to split **Migrate & Copy** into:
     - **Migrate** (`/migrate`) → `MigratePage` (Cross-Engine Migration Wizard: `TableFilterStep`, `MappingAndSplitStep`, `PlanReviewStep`, plus Preset manager).
     - **Copy** (`/copy`) → `CopyPage` (Same-Engine Clone Wizard + Schema Diff & Sync tab).
   - Implement **Jobs & History** (`/jobs`) → `JobsHistoryPage` with live SSE console (`useJobEvents` hook), per-table checkpoint progress bars, `rows/sec` & ETA metrics, and `Resume` / `Cancel` controls.

### Explicit Out-of-Scope (Deferred to Milestone 4)
- Level-1 (`COUNT(*)`) and Level-2 (BLAKE3 checksum) post-migration Recheck (`RecheckVerifier`).
- `.sql.gz` / `.otdb.tar.gz` backup, restore, and `tokio-cron-scheduler` retention (`BackupRestorePage`).
- `Dockerfile` and `docker-compose.yml` packaging.

---

## 2. Proposed External Dependencies (Dependency Gate)

| Crate / Package | Target | Version | Purpose |
| :--- | :--- | :--- | :--- |
| `regex` | `backend/Cargo.toml` | `1.11` | Bounded regex engine for `RegexCapture` column splitting in `RowProjector` |

*(Note: Frontend `package.json` already contains all required packages (`@tanstack/react-table`, `@tanstack/react-query`, `lucide-react`, `react-router`, `tailwindcss`). Backend `sqlx`, `sqlparser`, `tokio-util`, `futures`, `chrono`, `rust_decimal`, `uuid` are already in `backend/Cargo.toml`; bulk inserts and `COPY` streaming can use `sqlx` / `PgPool` or `tokio-postgres` if desired—keeping `sqlx` avoids duplicate TLS stacks unless `tokio-postgres` binary `COPY` is specifically required.)*

---

## 3. File & Component Matrix (Excluding Test Files)

### 3.1 Rust Backend (`backend/`)
| File Path | Action | Targeted Structs, Traits & Functions |
| :--- | :--- | :--- |
| `backend/Cargo.toml` | Modify | Add `regex = "1.11"` |
| `backend/src/state.rs` | Modify | Wire `PresetRepo`, `JobRepo`, and `JobManager` into `AppState` |
| `backend/src/drivers/mod.rs` | Modify | Extend `DatabaseDriver` with `count_rows`, `stream_table_batch`, `apply_ddl`, `bulk_insert_batch`, `sync_sequences`, and `truncate_or_drop_table` |
| `backend/src/drivers/postgres.rs` | Modify | Implement batch keyset reader, `UNNEST` / multi-row bulk writer, DDL executor, and `setval` sequence sync |
| `backend/src/drivers/mysql.rs` | Modify | Implement batch keyset reader, multi-row chunked `INSERT` / `INSERT IGNORE`, DDL executor, and `AUTO_INCREMENT` sync |
| `backend/src/drivers/sqlite.rs` | Modify | Implement batch keyset reader, transactional bulk `INSERT` / `INSERT OR IGNORE`, DDL executor, and `sqlite_sequence` sync |
| `backend/src/db/mod.rs` | Modify | Export `repo_jobs` and `repo_presets` |
| `backend/src/db/meta.rs` | Modify | Seed built-in cross-engine `mapping_presets` on startup |
| `backend/src/db/repo_jobs.rs` | Add | `JobRepo`: `create_job`, `get_job`, `list_jobs`, `update_status`, `upsert_checkpoint`, `list_checkpoints`, `append_log`, `list_logs_since` |
| `backend/src/db/repo_presets.rs` | Add | `PresetRepo`: CRUD for `mapping_presets` |
| `backend/src/migration/mod.rs` | Add | Module exports for migration planner, transforms, topology, DDL, and worker |
| `backend/src/migration/type_mapper.rs` | Add | `TypeMappingEngine`: 3-tier resolver (`BuiltinRuleMatrix` → `MappingPreset` → `ColumnOverride`) |
| `backend/src/migration/transforms.rs` | Add | `ColumnSplitRule` (`Delimiter`, `CharSlice`, `RegexCapture`), `ValueTransform`, `RowProjector` |
| `backend/src/migration/charset.rs` | Add | `CharsetAnalyzer`: encoding/collation mapping & narrowing data-loss warning detector |
| `backend/src/migration/topo.rs` | Add | `DependencyGraph`: Kahn topological sort + Tarjan SCC cycle detector, splitting `PreDataDdl` vs `PostDataDdl` |
| `backend/src/migration/ddl_gen.rs` | Add | `DdlGenerator`: target-dialect `CREATE TABLE`, `CREATE INDEX`, `ALTER TABLE ADD CONSTRAINT`, `DROP`, `TRUNCATE` |
| `backend/src/migration/planner.rs` | Add | `MigrationPlanner::build_plan()`: AST `WHERE` validation, type/split/charset/FK resolution, `MigrationPlanResponse` |
| `backend/src/migration/worker.rs` | Add | `MigrationWorker`: `PreDataDdl` → composite-PK keyset batch loop + `job_checkpoints` → `PostDataDdl` → sequence sync |
| `backend/src/copy/mod.rs` | Add | Module exports for `cloner` and `schema_diff` |
| `backend/src/copy/cloner.rs` | Add | `SameEngineCloner`: `SCHEMA_AND_DATA`, `SCHEMA_ONLY`, `DATA_ONLY` × `FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, `TRUNCATE_AND_LOAD` |
| `backend/src/copy/schema_diff.rs` | Add | `SchemaDiffEngine::compare()`: side-by-side table/column/index/FK delta + `CREATE`/`ALTER` sync DDL |
| `backend/src/jobs/mod.rs` | Add | Module exports for `manager` |
| `backend/src/jobs/manager.rs` | Add | `JobManager`: async worker dispatch, `CancellationToken` registry, `broadcast` SSE hub, `rows/sec` EWMA & ETA |
| `backend/src/api/mod.rs` | Modify | Mount `/migrations/plan`, `/presets`, `/schema/diff`, `/jobs`, `/jobs/{id}`, `/jobs/{id}/resume`, `/jobs/{id}/cancel`, `/jobs/{id}/events` |
| `backend/src/api/migrations.rs` | Add | Handlers for `POST /api/migrations/plan`, `GET/POST/PUT/DELETE /api/presets`, `POST /api/schema/diff` |
| `backend/src/api/jobs.rs` | Add | Handlers for `GET/POST /api/jobs`, `GET /api/jobs/{id}`, `POST /api/jobs/{id}/resume`, `POST /api/jobs/{id}/cancel`, `GET /api/jobs/{id}/events` (SSE) |

### 3.2 React + TypeScript Frontend (`frontend/`)
| File Path | Action | Targeted Components, Hooks & Modules |
| :--- | :--- | :--- |
| `frontend/src/types/api.ts` | Modify | Add `MigrationPlanRequest/Response`, `MappingPreset`, `ColumnSplitRule`, `ValueTransform`, `SchemaDiffReport`, `CopyJobConfig`, `JobRecord`, `JobCheckpoint`, `JobSseEvent` |
| `frontend/src/lib/apiClient.ts` | Modify | Add typed API methods for `/migrations/plan`, `/presets`, `/schema/diff`, `/jobs/*` |
| `frontend/src/hooks/useJobEvents.ts` | Add | Managed `EventSource` hook for `/api/jobs/{id}/events` with log ring buffer, throughput, and ETA |
| `frontend/src/components/layout/AppShell.tsx` | Modify | Split `Migrate & Copy` nav item into **Migrate** (`/migrate`) and **Copy** (`/copy`) |
| `frontend/src/main.tsx` | Modify | Wire `/migrate` (`MigratePage`), `/copy` (`CopyPage`), and `/jobs` (`JobsHistoryPage`) |
| `frontend/src/features/migrate/MigratePage.tsx` | Add | Cross-Engine Migration Wizard container + Preset selector |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Add | Source/Target selector (blocking Read-Only targets), table/column picker, per-table `WHERE` filter editor |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | Add | 3-tier type mapping editor, Column Split builder with live sample preview, transform toggles, Charset warning banner |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Add | `Pre-Data` / `Post-Data` DDL preview, FK topological order view, batch size config, and "Start Migration" trigger |
| `frontend/src/features/copy/CopyPage.tsx` | Add | Dedicated Copy workspace switching between **Same-Engine Clone** and **Schema Diff & Sync** |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Add | Same-engine clone wizard (`SCHEMA_AND_DATA` / `SCHEMA_ONLY` / `DATA_ONLY` × `FAIL_IF_EXISTS` / `DROP_AND_RECREATE` / `TRUNCATE_AND_LOAD`) |
| `frontend/src/features/copy/SchemaDiffPanel.tsx` | Add | Side-by-side source vs target schema diff viewer + downloadable/copyable `CREATE`/`ALTER` sync script |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Add | Live Job Monitor (`rows/sec`, ETA, per-table checkpoint progress bars, SSE log console, `Resume` / `Cancel` controls) |

---

## 4. Step-by-Step Execution Phases

1. **Phase 3A (Backend Foundation & Planner):** Add `regex` to `backend/Cargo.toml`, implement `repo_jobs.rs`, `repo_presets.rs`, `type_mapper.rs`, `transforms.rs`, `charset.rs`, `topo.rs`, `ddl_gen.rs`, `planner.rs`, and `schema_diff.rs`.
2. **Phase 3B (Drivers, Workers & SSE Hub):** Extend `DatabaseDriver` implementations (`postgres.rs`, `mysql.rs`, `sqlite.rs`) for batch keyset streaming, bulk inserts, DDL execution, and sequence sync; implement `JobManager`, `MigrationWorker`, `SameEngineCloner`, and API routes (`migrations.rs`, `jobs.rs`).
3. **Phase 3C (Frontend Split Menu & Workspaces):** Split `AppShell.tsx` into **Migrate** (`/migrate`) and **Copy** (`/copy`), implement `MigratePage` (3-step wizard), `CopyPage` (`SameEngineCloneWizard` + `SchemaDiffPanel`), `useJobEvents.ts`, and `JobsHistoryPage`.
4. **Phase 3D (Verification & Sync):** Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run typecheck`, `npm run lint`, and `npm run build`, then update `.agents/` and save summary.

---

## 5. Risk & Compatibility Analysis

- **PostgreSQL NUL-Byte (`0x00`) & MySQL Zero-Dates:** Auto-enable `StripNulBytes` when targeting PostgreSQL text/JSON columns and `ZeroDateToNull` when reading MySQL/MariaDB temporal columns.
- **Mid-Batch Crash & Resume Idempotency:** First resumed batch on a `'copying'` table uses `ON CONFLICT DO NOTHING` / `INSERT IGNORE` / `INSERT OR IGNORE` before continuing keyset pagination.
- **Keyless Tables:** Flagged upfront by `MigrationPlanner`; streamed inside a single transaction and safely truncated + restarted if interrupted mid-table.
- **Cyclic FKs without Superuser:** `PreDataDdl` creates tables + PKs only; `PostDataDdl` applies indexes, FKs, and sequence syncs after data load.
- **Read-Only Target Guard:** Both `MigrationPlanner`, `SameEngineCloner`, and `POST /api/jobs` reject any target connection with `is_read_only = true` (`HTTP 403`).

---

## 6. Verification Checklist

- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path backend/Cargo.toml -- --nocapture`
- `npm --prefix frontend run typecheck`
- `npm --prefix frontend run lint`
- `npm --prefix frontend run build`
