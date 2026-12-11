# OTDB Milestone 3 — Backend Transactions, Transfer Options & Transaction Check Summary

> **Plan Reference:** `docs/plans/20261210_otdb_milestone3_tx_options_plan.md`

---

## 1. Change Matrix Table

| File Path | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/src/drivers/mod.rs` | Modified | Added `TransferOptions`, `InsertMode` (`Insert`, `IgnoreConflicts`, `Upsert`), `WriteSession` trait, `begin_write_session`, and `read_updated_batch` |
| `backend/src/drivers/postgres.rs` | Modified | Implemented `PgWriteSession` (`BEGIN`/`COMMIT`/`ROLLBACK`, `SET CONSTRAINTS ALL DEFERRED`, best-effort `SET session_replication_role = 'replica'`, `ON CONFLICT DO UPDATE`) and `read_updated_batch` |
| `backend/src/drivers/mysql.rs` | Modified | Implemented `MysqlWriteSession` (`START TRANSACTION`/`COMMIT`/`ROLLBACK`, `SET FOREIGN_KEY_CHECKS = 0/1`, `ON DUPLICATE KEY UPDATE`) and `read_updated_batch` |
| `backend/src/drivers/sqlite.rs` | Modified | Implemented `SqliteWriteSession` (`BEGIN IMMEDIATE`/`COMMIT`/`ROLLBACK`, `PRAGMA foreign_keys = OFF/ON`, `ON CONFLICT DO UPDATE`) and `read_updated_batch` |
| `backend/src/migration/planner.rs` | Modified | Added `transfer_options` to `MigrationPlanRequest` and `updated_at_column` to `TableMigrationSpec` |
| `backend/src/jobs/manager.rs` | Modified | Serialized full `MigrationPlanRequest` (including `transfer_options` and `updated_at_column`) into `jobs.config_json` |
| `backend/src/migration/worker.rs` | Modified | Switched to `WriteSession` with `commit_every_rows` checkpointing, `rollback` on cancel/error, and `transaction_check` delta upsert pass before forward keyset resume |
| `backend/src/copy/cloner.rs` | Modified | Added `transfer_options` to `CopyJobConfig` and integrated `WriteSession` + `commit_every_rows` + `transaction_check` |
| `frontend/src/types/api.ts` | Modified | Added `TransferOptions` and `updated_at_column` |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modified | Added optional `Updated-At Column` input per table |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Modified | Added controls for `use_transaction`, `commit_every_rows`, `disable_foreign_keys`, `defer_constraints`, and `transaction_check` |
| `frontend/src/features/migrate/MigratePage.tsx` | Modified | Wired `transfer_options` state into migration plan & job launch |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Added controls for `use_transaction`, `commit_every_rows`, `disable_foreign_keys`, and `transaction_check` |

---

## 2. Technical Breakdown

1. **Pinned-Connection `WriteSession`:** Each migration or copy job acquires a single `PoolConnection` via `begin_write_session(&options)` so session-level settings (`SET FOREIGN_KEY_CHECKS = 0`, `PRAGMA foreign_keys = OFF`, `SET session_replication_role = 'replica'`) apply deterministically to every transaction and are restored in `finish()`.
2. **Configurable Commit Interval (`commit_every_rows`):** Workers accumulate rows in the active transaction and execute `commit()` + `upsert_checkpoint()` every `N` rows (or once per table when `0` / `None`), rolling back cleanly on cancellation or failure.
3. **Transaction Check (`transaction_check`):** On resume (or re-run), tables with primary keys first run `read_updated_batch` over `pk <= last_pk` (filtered by `updated_at_column >= checkpoint.updated_at` when configured) and upsert changes via `InsertMode::Upsert` before continuing forward keyset migration (`pk > last_pk`).

---

## 3. Verification & Quality Checks

- `cargo fmt --manifest-path backend/Cargo.toml --all` — **Passed**
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings` — **Passed (0 warnings)**
- `cargo test --manifest-path backend/Cargo.toml` — **Passed (`10 passed; 0 failed`)**
- `npm --prefix frontend run typecheck` — **Passed**
- `npm --prefix frontend run lint` — **Passed**
- `npm --prefix frontend run build` — **Passed**
