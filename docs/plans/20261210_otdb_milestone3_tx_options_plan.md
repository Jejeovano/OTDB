# OTDB Milestone 3 — Backend Transaction & Transfer Options Plan

> **Goal:** Upgrade `MigrationWorker`, `SameEngineCloner`, and `DatabaseDriver` to use pinned-connection explicit transactions with configurable commit intervals (`commit_every_rows`), foreign-key check disabling (`disable_foreign_keys`), and constraint deferral (`defer_constraints`).

---

## 1. Goal & Acceptance Criteria (DoD)
- **Pinned Write Session (`WriteSession`):** Every migration/copy worker acquires a dedicated `WriteSession` holding a single `PoolConnection` so session-level settings (`SET FOREIGN_KEY_CHECKS = 0`, `PRAGMA foreign_keys = OFF`, `SET session_replication_role = 'replica'`) apply deterministically to every transaction.
- **Explicit Transactions & Commit Interval:**
  - `use_transaction: bool` (default `true`): wraps inserts in `BEGIN` / `COMMIT` (and `ROLLBACK` on error or cancellation).
  - `commit_every_rows: Option<usize>` (default `Some(10_000)`): commits the active transaction and persists `job_checkpoints` every `N` rows (`0` = single transaction per table).
- **Foreign Key & Constraint Options:**
  - `disable_foreign_keys: bool`: disables FK checks on the write connection before loading and restores them in `finish()`.
  - `defer_constraints: bool`: executes `SET CONSTRAINTS ALL DEFERRED` inside PostgreSQL transactions.
- **Transaction Check (Live Delta / Updated-Row Sync):**
  - `transaction_check: bool` (default `false`): enables live transactional table synchronization when migrating or resuming active tables.
  - `updated_at_column: Option<String>` (per-table or global, e.g. `updated_at`): when `transaction_check` is enabled, before/during resume the worker queries already-migrated rows (`pk <= last_pk`) where `updated_at >= last_checkpoint_updated_at` (or re-checks existing PKs if no `updated_at_column` is given) and applies **idempotent UPSERT** (`ON CONFLICT (pk) DO UPDATE` / `ON DUPLICATE KEY UPDATE`), then continues migrating new rows (`pk > last_pk`).
- **Zero New Dependencies:** Uses existing `sqlx` connection/transaction primitives.

---

## 2. File & Component Matrix (Excluding Test Files)

| File Path | Action | Targeted Structs, Traits & Functions |
| :--- | :--- | :--- |
| `backend/src/drivers/mod.rs` | Modify | Add `TransferOptions`, `InsertMode` (`Insert`, `IgnoreConflicts`, `Upsert { pk_columns }`), `WriteSession` trait (`begin_tx`, `insert_batch`, `commit`, `rollback`, `finish`), `read_updated_batch`, and `DatabaseDriver::begin_write_session` |
| `backend/src/drivers/postgres.rs` | Modify | Implement `PgWriteSession` (`SET session_replication_role`, `SET CONSTRAINTS ALL DEFERRED`, `ON CONFLICT (pk) DO UPDATE`, `Transaction`) & `read_updated_batch` |
| `backend/src/drivers/mysql.rs` | Modify | Implement `MysqlWriteSession` (`SET FOREIGN_KEY_CHECKS = 0/1`, `ON DUPLICATE KEY UPDATE`, `Transaction`) & `read_updated_batch` |
| `backend/src/drivers/sqlite.rs` | Modify | Implement `SqliteWriteSession` (`PRAGMA foreign_keys = OFF/ON`, `ON CONFLICT(pk) DO UPDATE`, `Transaction`) & `read_updated_batch` |
| `backend/src/migration/planner.rs` | Modify | Add `transfer_options: TransferOptions` to `MigrationPlanRequest` and optional `updated_at_column` to `TableMigrationSpec` |
| `backend/src/migration/worker.rs` | Modify | Use `WriteSession`, commit every `commit_every_rows` + update `job_checkpoints`, run `transaction_check` delta upsert pass on already-migrated rows (`pk <= last_pk`), then continue `pk > last_pk` |
| `backend/src/copy/cloner.rs` | Modify | Add `transfer_options: TransferOptions` to `CopyJobConfig` and use `WriteSession` + `transaction_check` |
| `frontend/src/types/api.ts` | Modify | Add `TransferOptions` and `updated_at_column` |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Modify | Add Transaction, Commit Every X Rows, Disable Foreign Keys, Defer Constraints, and Transaction Check controls |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modify | Add optional `Updated-At Column` input per table for Transaction Check |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modify | Add Transaction, Commit Every X Rows, Disable Foreign Keys, Defer Constraints, and Transaction Check controls |

---

## 3. Execution Phases & Verification
1. **Phase 1:** Add `TransferOptions` & `WriteSession` in `drivers/mod.rs` and implement across `postgres.rs`, `mysql.rs`, `sqlite.rs`.
2. **Phase 2:** Wire `WriteSession` + `commit_every_rows` + rollback-on-cancel/error into `worker.rs` and `cloner.rs`.
3. **Phase 3:** Expose `TransferOptions` in frontend `PlanReviewStep.tsx` and `SameEngineCloneWizard.tsx`.
4. **Verification:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run typecheck`, `npm run lint`, `npm run build`.
