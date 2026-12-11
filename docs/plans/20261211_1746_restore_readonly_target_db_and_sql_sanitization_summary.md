# Summary: `/restore` Read-Only Target DB & Safe `.sql.gz` Sanitization

## 1. Change Matrix
| File | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/src/backup/restore.rs` | Modified | `SafeRestoreWorker::ensure_target_database` now propagates `CREATE DATABASE` failures (ignoring only PostgreSQL `42P04` / `"already exists"`). Added `sanitize_sql_gz_database_statements` to comment out `CREATE DATABASE`, `USE`, `\connect`, and `\c` directives in `.sql.gz` restores. |
| `frontend/src/features/backups/RestorePage.tsx` | Modified | When **"Create target database if it does not exist"** is checked and the archive has a known `manifest.database_name` (not `"uploaded"`), `targetDb` is auto-filled with `manifest.database_name` and marked `readOnly`. |

## 2. Technical Breakdown
- **Backend (`backend/src/backup/restore.rs`)**:
  - `SafeRestoreWorker::ensure_target_database` previously discarded the `Result` of `connected.driver.execute_ddl(&sql).await`. It now returns any real error (e.g., missing permissions or invalid identifier) while still allowing PostgreSQL's `already exists` (`42P04`) error so `CREATE DATABASE` remains idempotent.
  - `sanitize_sql_gz_database_statements(sql: &str) -> String` scans `.sql.gz` lines and prefixes top-level `CREATE DATABASE`, `USE`, `\connect`, and `\c` statements (including multi-line `CREATE DATABASE` / `USE` statements up to `;`) with `-- [OTDB skipped] `. This prevents `.sql.gz` dumps from creating or switching to the old database when restoring into a different target database.
- **Frontend (`frontend/src/features/backups/RestorePage.tsx`)**:
  - Computes `archiveDbName` from `manifest?.database_name` (excluding the `"uploaded"` fallback for external `.sql.gz` uploads).
  - Syncs `targetDb` to `archiveDbName` via `useEffect` whenever `createDb` is enabled and `archiveDbName` is present, and sets `readOnly={isTargetDbReadOnly}` with `cursor-not-allowed opacity-75` styling on the target database input.

## 3. Verification & Quality Checks
- `cargo test --manifest-path backend/Cargo.toml`: **30 passed, 0 failed** (including `backup::restore::tests::sanitizes_database_directives_in_sql_gz` and `backup::restore::tests::rejects_tar_path_traversal`).
- `npm --prefix frontend run build` (`tsc -b && vite build`): **Passed** (exited with code 0).
