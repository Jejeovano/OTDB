# Implementation Plan: Per-Table Transaction Check (`/migrate` & `/copy`)

## 1. Goal & Acceptance Criteria (DoD)
Move `transaction_check` from a purely global job-level setting to a **per-table** setting on both `/migrate` and `/copy`, while keeping the global option as an optional "Force on all tables" override.
- Static/append-only tables without `transaction_check` keep fast `INSERT` / `IgnoreConflicts` and are skipped on resume once `Completed`.
- Only tables with per-table `transaction_check` enabled use `InsertMode::Upsert` and run the resume delta pass.

## 2. File & Component Matrix

| File Path | Change Type | Target Symbols / Components |
|---|---|---|
| `backend/src/migration/planner.rs` | Modified | Add `transaction_check: Option<bool>` to `TableMigrationSpec` |
| `backend/src/migration/worker.rs` | Modified | Compute per-table `tx_check = req.transfer_options.transaction_check \|\| spec.transaction_check.unwrap_or(false)` in `MigrationWorker::run` |
| `backend/src/copy/cloner.rs` | Modified | Add `transaction_check_tables: Vec<String>` to `CopyJobConfig`; compute per-table `tx_check` in `SameEngineCloner::run` |
| `frontend/src/types/api.ts` | Modified | Add `transaction_check?: boolean \| null` to `TableMigrationSpec` and `transaction_check_tables?: string[]` to `CopyJobConfig` |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modified | Add per-table `Transaction Check` checkbox in Filters panel and `Tx Check` badge |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Modified | Clarify global checkbox as `"Force Transaction Check on all tables"` |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Add per-table `Tx Check` toggle on table items, send `transaction_check_tables`, and clarify global checkbox |

## 3. Verification Checklist
- `cargo test --manifest-path backend/Cargo.toml`
- `npm --prefix frontend run build`
