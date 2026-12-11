# OTDB Milestone 3 — Implementation Summary

> **Plan Reference:** `docs/plans/20261210_otdb_milestone3_plan.md`  
> **Scope Delivered:** Cross-Engine Migration Planner, Resumable Batched Worker, SSE Job Monitor, Same-Engine Clone & Schema Diff, and Split **Migrate** (`/migrate`) / **Copy** (`/copy`) Navigation.

---

## 1. Change Matrix Table

| File Path | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/Cargo.toml` | Modified | Added `regex = "1.11"` for bounded `RegexCapture` column splitting |
| `backend/src/main.rs` | Modified | Registered `copy`, `jobs`, and `migration` modules |
| `backend/src/state.rs` | Modified | Wired `PresetRepo` and `JobManager` into `AppState` |
| `backend/src/db/mod.rs` | Modified | Exported `repo_jobs` and `repo_presets` |
| `backend/src/db/meta.rs` | Modified | Seeded built-in cross-engine `mapping_presets` on startup |
| `backend/src/db/repo_jobs.rs` | Added | Implemented `JobRepo` for `jobs`, `job_checkpoints`, and `job_logs` |
| `backend/src/db/repo_presets.rs` | Added | Implemented `PresetRepo` CRUD for `mapping_presets` |
| `backend/src/drivers/mod.rs` | Modified | Extended `DatabaseDriver` with `execute_ddl`, `count_rows`, `read_table_batch`, `bulk_insert_batch`, `sync_sequences` |
| `backend/src/drivers/postgres.rs` | Modified | Implemented PostgreSQL keyset batch reader, parameterized bulk insert (`ON CONFLICT DO NOTHING`), DDL execution, `setval` sequence sync |
| `backend/src/drivers/mysql.rs` | Modified | Implemented MySQL/MariaDB keyset batch reader, chunked `INSERT` / `INSERT IGNORE`, DDL execution, `AUTO_INCREMENT` sync |
| `backend/src/drivers/sqlite.rs` | Modified | Implemented SQLite keyset batch reader, transactional bulk `INSERT` / `INSERT OR IGNORE`, DDL execution, `sqlite_sequence` sync |
| `backend/src/migration/mod.rs` | Added | Exported migration submodules |
| `backend/src/migration/type_mapper.rs` | Added | Implemented 3-tier `TypeMappingEngine` (`Builtin` → `MappingPreset` → `ColumnOverride`) |
| `backend/src/migration/transforms.rs` | Added | Implemented `RowProjector`, `ValueTransform`s, and `Delimiter` / `CharSlice` / `RegexCapture` splits |
| `backend/src/migration/charset.rs` | Added | Implemented `CharsetAnalyzer` narrowing data-loss warning detector |
| `backend/src/migration/topo.rs` | Added | Implemented Kahn topological sort and Tarjan SCC cycle detection |
| `backend/src/migration/ddl_gen.rs` | Added | Implemented `DdlGenerator` for `PreDataDdl` and `PostDataDdl` |
| `backend/src/migration/planner.rs` | Added | Implemented `MigrationPlanner::build_plan` with `sqlparser` `WHERE` validation |
| `backend/src/migration/worker.rs` | Added | Implemented resumable `MigrationWorker` with `job_checkpoints` and keyless table safety |
| `backend/src/copy/mod.rs` | Added | Exported `cloner` and `schema_diff` |
| `backend/src/copy/cloner.rs` | Added | Implemented `SameEngineCloner` (`SCHEMA_AND_DATA`, `SCHEMA_ONLY`, `DATA_ONLY` × conflict policies) |
| `backend/src/copy/schema_diff.rs` | Added | Implemented `SchemaDiffEngine::compare` generating `CREATE`/`ALTER` sync DDL |
| `backend/src/jobs/mod.rs` | Added | Exported `manager` |
| `backend/src/jobs/manager.rs` | Added | Implemented `JobManager` (`CancellationToken`, `broadcast` SSE hub, `rows/sec`, ETA) |
| `backend/src/api/mod.rs` | Modified | Mounted `/migrations/plan`, `/presets`, `/schema/diff`, and `/jobs/*` routes |
| `backend/src/api/migrations.rs` | Added | API handlers for migration planning, presets, and schema diff |
| `backend/src/api/jobs.rs` | Added | API handlers for job lifecycle, resume/cancel, and SSE event streaming |
| `frontend/src/types/api.ts` | Modified | Added TypeScript contracts for migration plans, presets, copy, schema diff, and SSE jobs |
| `frontend/src/lib/apiClient.ts` | Modified | Added typed API client methods for migration, copy, diff, and jobs |
| `frontend/src/hooks/useJobEvents.ts` | Added | Added `EventSource` hook for `/api/jobs/{id}/events` |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Split `Migrate & Copy` into **Migrate** (`/migrate`) and **Copy** (`/copy`) |
| `frontend/src/main.tsx` | Modified | Wired `/migrate`, `/copy`, and `/jobs` routes |
| `frontend/src/features/migrate/MigratePage.tsx` | Added | 3-step Cross-Engine Migration Wizard container |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Added | Source/target picker (blocking read-only targets), table/column/WHERE selector |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | Added | 3-tier type mapping, transforms, optional `RegexCapture` checkbox split builder with live preview |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Added | Pre-flight DDL preview, topological order, and job launcher |
| `frontend/src/features/copy/CopyPage.tsx` | Added | Dedicated Copy workspace switching between Same-Engine Clone and Schema Diff |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Added | Same-engine clone wizard |
| `frontend/src/features/copy/SchemaDiffPanel.tsx` | Added | Side-by-side schema diff viewer and `.sql` sync script exporter |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Added | Live SSE job monitor, per-table checkpoint progress, and Resume/Cancel controls |

---

## 2. Technical Breakdown

1. **Split Navigation Architecture:** `AppShell.tsx` now separates **Migrate** (`/migrate` → `MigratePage`) from **Copy** (`/copy` → `CopyPage`), allowing users to jump directly to cross-engine migration or same-engine cloning/diffing.
2. **Optional `RegexCapture` Splitting:** `MappingAndSplitStep.tsx` includes an `"Enable RegexCapture splitting"` checkbox that unlocks the `RegexCapture` option alongside `Delimiter` and `CharSlice` modes, backed by `regex = "1.11"` with a 1 MiB NFA size limit in `transforms.rs`.
3. **Resumable Keyset Checkpoints:** `MigrationWorker` and `SameEngineCloner` persist `last_pk_json` and `rows_processed` per committed batch in `job_checkpoints`, using idempotent conflict-ignore writes (`ON CONFLICT DO NOTHING` / `INSERT IGNORE` / `INSERT OR IGNORE`) on the first resumed batch and atomic truncate+reload for keyless tables.
4. **Live SSE Telemetry:** `GET /api/jobs/{id}/events` replays persisted `job_logs` and streams live `Status`, `Progress` (`rows/sec` + ETA), and `Log` events via `tokio::sync::broadcast`.

---

## 3. Verification & Quality Checks

- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check` — **Passed**
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings` — **Passed (0 warnings)**
- `cargo test --manifest-path backend/Cargo.toml` — **Passed (`10 passed; 0 failed`)**
- `npm --prefix frontend run typecheck` — **Passed**
- `npm --prefix frontend run lint` — **Passed**
- `npm --prefix frontend run build` — **Passed**
