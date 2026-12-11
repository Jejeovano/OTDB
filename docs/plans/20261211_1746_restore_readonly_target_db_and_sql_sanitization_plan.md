# Implementation Plan: `/restore` Read-Only Target DB & Safe `.sql.gz` Sanitization

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Prevent accidental database-name mismatches on `/restore` when auto-creating the target database, surface real `CREATE DATABASE` failures instead of swallowing them, and sanitize old database-level statements in `.sql.gz` archives during restore.
- **Acceptance Criteria:**
  1. On `/restore` (`RestorePage.tsx`), when **"Create target database if it does not exist"** is checked and the selected archive has a known `manifest.database_name` (non-empty and not the `"uploaded"` fallback), the target database input is automatically populated with `manifest.database_name` and set to `readOnly`.
  2. If the selected archive is an uploaded `.sql.gz` whose `manifest.database_name` is `"uploaded"` (unknown), the input remains editable so the user can still specify a target database name.
  3. In `SafeRestoreWorker::ensure_target_database` (`backend/src/backup/restore.rs`), errors from `CREATE DATABASE` are propagated to the job log/status instead of being silently ignored (while still ignoring PostgreSQL's "already exists" error when the database is already present).
  4. In `SafeRestoreWorker::run` (`backend/src/backup/restore.rs`), `.sql.gz` restores comment out (`-- [OTDB skipped] ...`) top-level `CREATE DATABASE`, `USE`, and psql `\connect` / `\c` directives so restoring into any target database does not execute or switch to the old database name.
- **Out of Scope:** Modifying `.otdb.tar.gz` archive generation (`backend/src/backup/archive.rs`), which already omits MySQL/MariaDB database qualifiers and writes `-- Database: ...` as a comment.

## 2. File & Component Matrix
| File | Target Symbol / Area | Change Type | Purpose |
| :--- | :--- | :--- | :--- |
| `backend/src/backup/restore.rs` | `SafeRestoreWorker::ensure_target_database` | Modified | Propagate `CREATE DATABASE` errors (ignoring only Postgres already-exists). |
| `backend/src/backup/restore.rs` | `SafeRestoreWorker::run` & `sanitize_sql_gz_database_statements` | Modified / Added | Comment out `CREATE DATABASE`, `USE`, and `\connect` / `\c` lines in `.sql.gz` restores. |
| `frontend/src/features/backups/RestorePage.tsx` | `RestorePage` (`createDb`, `targetDb`, `manifest`) | Modified | Auto-fill `targetDb` from `manifest.database_name` and make input `readOnly` when `createDb` is checked (unless `"uploaded"`). |

## 3. Step-by-Step Execution Phases
- **Phase 1: Backend Restore Hardening (`backend/src/backup/restore.rs`)**
  1. Update `SafeRestoreWorker::ensure_target_database` to inspect the `execute_ddl(&sql)` result: allow PostgreSQL "already exists" (`42P04` / `"already exists"`), and return `Err(...)` for all other failures.
  2. Add `sanitize_sql_gz_database_statements(sql: &str) -> String` to comment out leading `CREATE DATABASE ...;`, `USE ...;`, `\connect ...`, and `\c ...` directives in `.sql.gz` content.
  3. Call `sanitize_sql_gz_database_statements(&sql_buf)` before `execute_ddl` in the `sql_gz` branch of `SafeRestoreWorker::run`.
- **Phase 2: Frontend `/restore` UI (`frontend/src/features/backups/RestorePage.tsx`)**
  1. Add a `useEffect` (and update the `createDb` checkbox handler) so that when `createDb` is `true` and `manifest?.database_name` is a known database name (not empty and not `"uploaded"`), `targetDb` is synced to `manifest.database_name`.
  2. Set `readOnly` and subtle read-only styling on the `targetDb` `<input>` when `createDb` is `true` and the archive has a known `database_name`.
- **Phase 3: Verification**
  1. Add unit tests for `sanitize_sql_gz_database_statements`.
  2. Run backend tests and frontend production build.

## 4. Risk & Compatibility Analysis
- **Low Risk:** Sanitization targets only line-leading `CREATE DATABASE`, `USE`, `\connect`, and `\c` directives, leaving `CREATE TABLE`, `INSERT INTO`, comments, and multi-line string values untouched.
- **PostgreSQL `already exists`:** Checking for `"already exists"` / `42P04` ensures idempotency when "Create target database if it does not exist" is checked for an existing Postgres database, while still surfacing permission or syntax errors.

## 5. Verification Checklist
- `cargo test --manifest-path backend/Cargo.toml`
- `npm --prefix frontend run build`
