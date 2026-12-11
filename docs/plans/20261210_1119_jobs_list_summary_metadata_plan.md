# Implementation Plan: Enrich Recent Jobs List with Source, Target, Database, and Table Count

## 1. Goal & Acceptance Criteria (DoD)
**Goal:** Replace the UUID-only primary identifier in the `/jobs` **Recent Jobs** sidebar with clear operational context—showing the source connection & database, target connection & database, and table count—while keeping the shortened UUID accessible (and the full UUID in the detail pane/tooltip).

**Acceptance Criteria:**
- Each job card in the **Recent Jobs** list (`JobsHistoryPage`) displays:
  - Job type & status badge (existing).
  - Source → Target route with database names:
    - `migration`, `copy`, `recheck`: `<source_name> (<source_db>) → <target_name> (<target_db>)` (omitting `(db)` gracefully if `None`).
    - `backup`: `<source_name> (<source_db>) → Backup Archive`.
    - `restore`: `Backup Archive → <target_name> (<target_db>)`.
    - Deleted connections fall back gracefully (e.g., `Unknown` or truncated connection ID).
  - Table count (e.g., `12 tables` / `1 table`), derived accurately from `job_checkpoints` count, falling back to `summary.tables_migrated` / `summary.tables_copied` or `config.tables.length` when checkpoints are not yet populated.
  - Shortened UUID (e.g., first 8 chars + `…`, with `title={j.id}` for full UUID on hover), plus existing timestamp & duration.
- Existing `GET /api/jobs` response remains backward-compatible (additive optional fields on `JobRecord`).
- **Out of Scope:** Filtering/searching the jobs list, changing the right-hand job detail pane layout, or altering SSE event payloads.

## 2. File & Component Matrix
| File | Action | Target Symbols / Changes |
| --- | --- | --- |
| `backend/src/db/repo_jobs.rs` | Modify | Add optional display metadata fields (`source_connection_name`, `source_database`, `target_connection_name`, `target_database`, `table_count`) to `JobRecord`; update `list_jobs_for_profile` (and `JobRow`) to `LEFT JOIN connections` and count `job_checkpoints`, resolving `config` database overrides and `table_count` fallbacks. |
| `frontend/src/types/api.ts` | Modify | Add optional `source_connection_name`, `source_database`, `target_connection_name`, `target_database`, and `table_count` fields to `JobRecord`. |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modify | Add helper(s) to format the job route (`source (db) → target (db)` across all `JobType` variants) and table count; update the Recent Jobs card UI in `JobsHistoryPage`. |

## 3. Step-by-Step Execution Phases
- **Phase 1 — Backend Metadata Enrichment (`backend/src/db/repo_jobs.rs`)**
  1. Add `#[serde(default)]` optional fields to `JobRecord`: `source_connection_name: Option<String>`, `source_database: Option<String>`, `target_connection_name: Option<String>`, `target_database: Option<String>`, and `table_count: Option<i64>`.
  2. Update `list_jobs_for_profile` SQL query to `LEFT JOIN connections` for `source_connection_id` and `target_connection_id` (fetching `name` and `database_name`) and include `(SELECT COUNT(*) FROM job_checkpoints jc WHERE jc.job_id = j.id) AS checkpoint_count`.
  3. In `JobRow::into_record`, resolve `source_database` and `target_database` by preferring `config["source_database"]` / `config["target_database"]` (and `config["target_schema"]` if `target_database` is absent) over the connection's default `database_name`.
  4. Resolve `table_count` by preferring `checkpoint_count` (when `> 0`), then `summary["tables_migrated"]` / `summary["tables_copied"]`, then `config["tables"].as_array().map(|a| a.len())`.

- **Phase 2 — Frontend Types & Card UI (`frontend/src/types/api.ts`, `frontend/src/features/jobs/JobsHistoryPage.tsx`)**
  1. Update `JobRecord` interface in `frontend/src/types/api.ts` with the 5 optional fields.
  2. In `JobsHistoryPage.tsx`, add small formatting helpers for:
     - Endpoint label (`name` + optional `(database)`), handling `backup` (`Backup Archive` target) and `restore` (`Backup Archive` source) cleanly.
     - Table count label (`1 table` / `N tables` using `formatInteger`).
  3. Update the Recent Jobs list item card to render the route line, table count + shortened UUID line, and existing timestamp/duration footer within the `320px` sidebar without overflow.

- **Phase 3 — Verification**
  1. Run backend compilation and unit tests.
  2. Run frontend TypeScript type-check and production build.

## 4. Risk & Compatibility Analysis
- **Backward Compatibility:** All new fields on `JobRecord` are optional (`Option<...>` with `#[serde(default)]`), so any existing callers of `JobRecord` (e.g., `create_job_for_profile`, `get_job_for_profile`, `get_job`) continue to compile and serialize cleanly with `None` defaults.
- **Deleted Connections:** Using `LEFT JOIN connections` ensures jobs whose source or target connection was later deleted still appear in the list without failing the query; the UI will fall back to `Unknown` or the truncated ID.
- **Backup / Restore / Queued Jobs:** `backup` and `restore` jobs have only one connection ID; the UI will explicitly label the archive side instead of showing an empty arrow. Queued jobs without checkpoints yet will fall back to `config.tables.length` when present.
- **Sidebar Width (`320px`):** Long connection or database names could overflow; `truncate` and `min-w-0` classes will keep cards aligned and readable.

## 5. Verification Checklist
- `cargo check` (in `backend/`)
- `cargo test` (in `backend/`)
- `npm run build` / `npx tsc --noEmit` (in `frontend/`)
