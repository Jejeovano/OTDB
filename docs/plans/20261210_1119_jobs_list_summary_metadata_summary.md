# Summary: Enrich Recent Jobs List with Source, Target, Database, and Table Count

## 1. Change Matrix
| File | Type of Change | Impact Analysis |
| --- | --- | --- |
| `backend/src/db/repo_jobs.rs` | Modified | Added optional display metadata fields (`source_connection_name`, `source_database`, `target_connection_name`, `target_database`, `table_count`) to `JobRecord` and `JobRow`; updated `list_jobs_for_profile` to `LEFT JOIN connections` and count `job_checkpoints`, resolving `config` database overrides and `table_count` fallbacks. |
| `frontend/src/types/api.ts` | Modified | Added optional `source_connection_name`, `source_database`, `target_connection_name`, `target_database`, and `table_count` fields to `JobRecord`. |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modified | Added `formatJobEndpoint`, `formatJobRoute`, and `formatTableCount` helpers; updated Recent Jobs cards to display `<source> (<db>) → <target> (<db>)`, table count, and shortened UUID (full UUID on hover and in the detail header). |

## 2. Technical Breakdown
- **Backend (`JobRepo::list_jobs_for_profile`)**:
  - Uses `LEFT JOIN connections sc` and `LEFT JOIN connections tc` so jobs with deleted connections still appear cleanly.
  - Resolves `source_database` from `config["source_database"]` with fallback to `sc.database_name`, and `target_database` from `config["target_database"]` with fallbacks to `tc.database_name` and `config["target_schema"]`.
  - Resolves `table_count` from `(SELECT COUNT(*) FROM job_checkpoints jc WHERE jc.job_id = j.id)` when `> 0`, falling back to `summary["tables_migrated"]` / `summary["tables_copied"]` or `config["tables"].len()`.
- **Frontend (`JobsHistoryPage.tsx`)**:
  - Displays `Backup Archive` as target for `backup` jobs and as source for `restore` jobs, and `<source> (<db>) → <target> (<db>)` for `migration`, `copy`, and `recheck` jobs.
  - Renders `1 table` / `N tables` (formatted with `formatInteger`) alongside the shortened `8`-char UUID (`title={j.id}` for full UUID inspection).

## 3. Verification & Quality Checks
- **Backend**: `cargo test` (`backend/`) — 15 passed, 0 failed (`otdb-server` compiled cleanly).
- **Frontend**: `npx tsc --noEmit` and `npm run build` (`frontend/`) — exited with code 0 (`vite build` succeeded).
