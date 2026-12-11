# Summary: Per-Table Transaction Check (`/migrate` & `/copy`)

## 1. Change Matrix Table

| File Path | Change Type | Impact Analysis |
|---|---|---|
| `backend/src/migration/planner.rs` | Modified | Added `transaction_check: Option<bool>` (`#[serde(default)]`) to `TableMigrationSpec`. |
| `backend/src/migration/worker.rs` | Modified | Evaluated per-table `tx_check = req.transfer_options.transaction_check \|\| spec.transaction_check.unwrap_or(false)` for resume skip, delta pass, and `InsertMode::Upsert`. |
| `backend/src/copy/cloner.rs` | Modified | Added `transaction_check_tables: Vec<String>` (`#[serde(default)]`) to `CopyJobConfig` and evaluated per-table `tx_check` for resume skip, delta pass, and `InsertMode::Upsert`. |
| `frontend/src/types/api.ts` | Modified | Added `transaction_check?: boolean \| null` to `TableMigrationSpec` and `transaction_check_tables?: string[]` to `CopyJobConfig`. |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modified | Added per-table `Transaction Check` checkbox in the Filters panel and a `Tx Check` badge on enabled tables. |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Modified | Clarified the global option as `"Force Transaction Check on all tables (slower; overrides per-table setting)"`. |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Added per-table `Tx Check` toggle pills on tables in `Tables to Clone`, sent `transaction_check_tables`, and clarified the global checkbox. |

## 2. Verification & Quality Checks
- `cargo test --manifest-path backend/Cargo.toml`: 15 passed, 0 failed.
- `npm --prefix frontend run build`: `tsc -b && vite build` passed.
