# Summary: Auto-Retry (3x), Skip on Failure, and Post-Completion Raw Query Display

## 1. Change Matrix
| File | Type of Change | Impact Analysis |
| --- | --- | --- |
| `backend/src/jobs/manager.rs` | Modified | Added `MAX_AUTO_RETRIES` (`3`), `FailedJobItem` struct, cancellation-aware `retry_with_backoff` helper, and `format_insert_preview` / `format_select_preview` helpers for readable raw SQL capture. |
| `backend/src/migration/worker.rs` | Modified | Wrapped pre-data DDL, per-table data copy (truncate, delta pass, batch read/insert), post-data DDL, and sequence sync in 3x retry + skip-on-failure handling; marks failed checkpoints as `Failed`, skips downstream phases for failed tables, and emits `failed_count` + `failed_items` in `summary`. |
| `backend/src/copy/cloner.rs` | Modified | Wrapped `drop_table`, `create_table`, `truncate_table`, `copy_single_table` (both concurrent and sequential paths), post-data DDL, sequence sync, procedures/functions, views, triggers, and events in 3x retry + skip-on-failure handling; records `failed_count` and `failed_items` in `summary`. |
| `frontend/src/types/api.ts` | Modified | Added `FailedJobItem` interface. |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modified | Added **Failed & Skipped Items** panel shown after job completion when `summary.failed_items` is non-empty, displaying each item's target, phase, attempt count, error, formatted raw SQL, and a **Copy Query** button. |

## 2. Technical Breakdown
- **Retry & Skip Semantics:** Every failed operation retries up to 3 times (`250ms`, `500ms`, `1000ms` exponential backoff) while checking `cancel.is_cancelled()` so Pause/Cancel remains immediate. Each retry logs a `warn` entry to `job_logs` and SSE.
- **Persistent Failure Handling:** When all retries fail, table checkpoints are updated to `CheckpointStatus::Failed` (and emitted via SSE `Progress`), the item is appended to `failed_items` with its exact DDL SQL or `INSERT`/`SELECT` preview, and the worker continues with the remaining tables/objects so the job completes instead of aborting.
- **Post-Completion UI:** Once a job reaches a terminal state (`completed`, `failed`, or `cancelled`) and `summary.failed_items` is non-empty, `JobsHistoryPage.tsx` renders the **Failed & Skipped Items** section with a scrollable `<pre>` block and one-click clipboard copy.

## 3. Verification & Quality Checks
- **Backend:** `cargo test` in `backend/` — **16 passed, 0 failed** (including `jobs::manager::tests::test_format_insert_preview_truncates_batch`).
- **Frontend:** `npx tsc --noEmit` and `npm run build` in `frontend/` — **passed** (`vite build` succeeded).
