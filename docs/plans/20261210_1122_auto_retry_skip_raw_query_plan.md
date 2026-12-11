# Implementation Plan: Auto-Retry (3x), Skip on Failure, and Post-Completion Raw Query Display

## 1. Goal & Acceptance Criteria (DoD)
**Goal:** Make migration and copy job workers resilient to per-table or per-object failures by automatically retrying failed operations up to 3 times, skipping persistently failing items and recording them as failed instead of aborting the entire job, and displaying the failed items along with their raw SQL queries in `/jobs` once the job finishes.

**Acceptance Criteria:**
- **Auto-Retry (3x):** Transient or failing per-table / per-object operations (pre-data DDL, truncate, batch read/insert, post-data DDL, views, routines, triggers, events) are automatically retried up to **3 times** (with a short backoff, respecting job cancellation) and logged to job logs.
- **Skip & Record Failed:** If an item still fails after 3 retries:
  - It is marked as `CheckpointStatus::Failed` (for table checkpoints) and recorded in `summary.failed_items` (with `phase`, `target`, `attempts`, `error`, and `raw_query`).
  - Processing continues for the remaining tables/objects instead of pausing/aborting the entire job.
  - Tables that failed during pre-data DDL are skipped in subsequent data-copy and post-data DDL phases.
- **Raw Query Capture & Display:**
  - DDL phases (`pre_data_ddl`, `drop_table`, `create_table`, `truncate_table`, `post_data_ddl`, routines, views, triggers, events) record the exact SQL statement executed.
  - Data batch failures (`insert_batch` / `read_batch`) construct and record a readable raw SQL preview (e.g., `INSERT INTO ... (...) VALUES (...)` for the failing batch or `SELECT ... FROM ...` query).
  - In `/jobs` (`JobsHistoryPage`), once a job completes (or has `failed_items` in `summary`), a **Failed & Skipped Items** panel renders each failed item's target, phase, retry count, error message, and formatted **Raw Query** with a **Copy SQL** button.
- **Out of Scope:** Changing manual Pause/Cancel/Resume controls, modifying backup/restore workers, or changing live SSE event schemas.

## 2. File & Component Matrix
| File | Action | Target Symbols / Changes |
| --- | --- | --- |
| `backend/src/jobs/manager.rs` | Modify | Add shared `FailedJobItem` struct and `retry_with_backoff` helper (3 retries, cancellation-aware, logging each retry attempt). |
| `backend/src/migration/worker.rs` | Modify | Wrap per-table `pre_data_ddl`, data-copy (`truncate` + `read_batch`/`insert_batch`), and `post_data_ddl` in 3x retry + skip-on-failure logic; mark failed checkpoints (`CheckpointStatus::Failed` with `verification_json` error/query); include `failed_count` and `failed_items` in job `summary`. |
| `backend/src/copy/cloner.rs` | Modify | Wrap `drop_table`, `create_table`, `truncate_table`, per-table data-copy, `post_data_ddl`, and routine/view/trigger/event DDL in 3x retry + skip-on-failure logic; mark failed checkpoints and include `failed_count` and `failed_items` in job `summary`. |
| `frontend/src/types/api.ts` | Modify | Add `FailedJobItem` interface (`phase`, `target`, `attempts`, `error`, `raw_query`). |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modify | Render the **Failed & Skipped Items** section after job completion when `summary.failed_items` is non-empty (and show failed checkpoint error/query details), including a formatted SQL block and **Copy** button. |

## 3. Step-by-Step Execution Phases
- **Phase 1 — Shared Retry Helper & Failure Record (`backend/src/jobs/manager.rs`)**
  1. Define `FailedJobItem` (`Serialize`, `Deserialize`, `Clone`) with `phase`, `target`, `attempts`, `error`, and `raw_query`.
  2. Add an async `retry_with_backoff` helper that runs an operation up to 3 retry attempts (4 total tries, or configurable `max_retries = 3`), checks `cancel.is_cancelled()` between attempts, logs warnings via `mgr.log_and_emit`, and returns the final error if all retries fail.
  3. Add a small helper to format a readable raw `INSERT` / `SELECT` SQL preview from table name, columns, and sample row values when a data-copy batch fails.

- **Phase 2 — Worker Integration (`backend/src/migration/worker.rs`, `backend/src/copy/cloner.rs`)**
  1. Track `failed_tables: HashSet<String>` and `failed_items: Vec<FailedJobItem>` across phases.
  2. In Pre-Data DDL: retry per-table DDL 3 times; on persistent failure, mark checkpoint `Failed` (storing `{ error, raw_query }` in `verification_json`), add to `failed_tables` & `failed_items`, emit progress/log, and continue.
  3. In Data Copy: skip tables in `failed_tables`; wrap per-table copy (truncate + batch loop) in retry/skip handling. On persistent failure, mark checkpoint `Failed`, record `FailedJobItem` with the failing SQL (`truncate` or `INSERT`/`SELECT` preview), and continue to the next table.
  4. In Post-Data DDL (and Copy routines/views/triggers/events): skip tables in `failed_tables`; retry each statement 3 times (still ignoring duplicate DDL errors); on persistent failure, record `FailedJobItem` with the exact DDL SQL and continue.
  5. Include `failed_count` and `failed_items` in the returned `summary` JSON.

- **Phase 3 — Frontend Display (`frontend/src/types/api.ts`, `frontend/src/features/jobs/JobsHistoryPage.tsx`)**
  1. Add `FailedJobItem` type to `frontend/src/types/api.ts`.
  2. In `JobsHistoryPage.tsx`, when the active job is completed (or terminal with `failed_items.length > 0`), render a **Failed & Skipped Items** card listing each item's `target`, `phase`, `attempts`, `error`, and a scrollable `<pre>` block with the `raw_query` plus a **Copy** button.

- **Phase 4 — Verification**
  1. Run `cargo test` in `backend/` (including unit tests for the retry helper and raw query formatting).
  2. Run `npx tsc --noEmit` and `npm run build` in `frontend/`.

## 4. Risk & Compatibility Analysis
- **Cancellation Responsiveness:** Retries must check `cancel.is_cancelled()` before sleeping and before each retry attempt so Pause/Cancel remains immediate.
- **Duplicate Side Effects on Retry:** When a `read_batch` or `insert_batch` fails mid-table, retrying the batch or table respects the existing conflict policy (`Ignore` / `Upsert` / `Replace`) or keyset `last_pk`, avoiding duplicate-key crashes on retry.
- **Large Raw Queries:** For batch `INSERT` failures, limit the raw query preview to the first few rows (e.g., up to 3–5 rows) with a comment indicating total batch size so `otdb_meta.db` `summary_json` stays compact.
- **Connection-Level Failures:** If the connection itself is dropped, retrying 3 times with backoff gives transient network blips a chance to recover before skipping.

## 5. Verification Checklist
- `cargo test` (in `backend/`)
- `npx tsc --noEmit` (in `frontend/`)
- `npm run build` (in `frontend/`)
