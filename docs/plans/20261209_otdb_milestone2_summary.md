# OTDB — Milestone 2 Implementation Summary

> **Scope:** Milestone 2 (Phase 3) — Multi-Tab CodeMirror 6 SQL Editor, `sqlparser` AST Read-Only & Destructive SQL Guardrails, TanStack Data Grid with Inline DML Preview & Commit, Saved Snippets, Query History, Streaming CSV/JSON Export, and MySQL 8.4 `INFORMATION_SCHEMA` Introspection Fix.

---

## 1. Change Matrix Table (Excluding Test Files)

| File Path | Change | Impact Analysis |
| :--- | :--- | :--- |
| `backend/Cargo.toml` | Modified | Added `sqlparser` (`0.53`) and `csv` (`1.3`) |
| `backend/src/core/value.rs` | Added | Engine-neutral `CanonicalValue` & `CanonicalRow` with lossless JSON, CSV display, and SQL literal formatting |
| `backend/src/drivers/mod.rs` | Modified | Added `QueryColumnMeta`, `DriverQueryOutput`, and `DatabaseDriver::execute_query()` |
| `backend/src/drivers/postgres.rs` | Modified | Implemented `execute_query()` with multi-statement `sqlx::raw_sql` streaming and `PgRow` decoding |
| `backend/src/drivers/mysql.rs` | Modified | Fixed MySQL 8.4 `INFORMATION_SCHEMA` `CAST(... AS CHAR)` / safe `try_get` decoding (`HTTP 500` fix) and implemented `execute_query()` |
| `backend/src/drivers/sqlite.rs` | Modified | Implemented `execute_query()` with `SqliteRow` decoding |
| `backend/src/security/sql_guard.rs` | Added | Dialect-aware `sqlparser` AST inspector detecting mutating statements, writable CTEs, and destructive SQL (`DROP`, `TRUNCATE`, `UPDATE`/`DELETE` without `WHERE`) |
| `backend/src/error.rs` | Modified | Added `AppError::ConfirmationRequired` (`HTTP 409`) with structured `reasons` payload |
| `backend/src/db/repo_queries.rs` | Added | SQLite repositories for `saved_snippets` and bounded `query_history` |
| `backend/src/state.rs` | Modified | Wired `QueryWorkspaceRepo` into `AppState` |
| `backend/src/query/executor.rs` | Added | `QueryExecutor::execute_sql()` (read-only + 409 destructive gate + history logging) and `preview_dml()` |
| `backend/src/query/exporter.rs` | Added | `ResultExporter::to_csv_bytes()` and `to_json_bytes()` |
| `backend/src/api/query.rs` | Added | Handlers for `/api/query/execute`, `/api/query/export`, `/api/query/history`, `/api/grid/preview-dml`, `/api/grid/commit-dml`, `/api/snippets` |
| `backend/src/api/mod.rs` | Modified | Registered all Milestone 2 query, grid, snippet, and history routes |
| `frontend/package.json` | Modified | Added `@codemirror/lang-sql`, `@codemirror/state`, `@codemirror/view`, `@uiw/react-codemirror`, `@tanstack/react-table`, `@tanstack/react-virtual` |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | Added | Multi-tab SQL workspace with connection switcher, snippets/history drawers, and export actions |
| `frontend/src/features/query/SqlCodeEditor.tsx` | Added | CodeMirror 6 SQL editor with schema-aware table/column autocomplete and Run All / Run Selection shortcuts |
| `frontend/src/features/query/DataGridPanel.tsx` | Added | Paginated/virtualized TanStack Table with sorting, filtering, and inline edit/insert/delete staging |
| `frontend/src/features/query/DmlPreviewModal.tsx` | Added | SQL preview and commit confirmation modal for staged inline grid edits |
| `frontend/src/features/query/DestructiveConfirmModal.tsx` | Added | High-visibility `HTTP 409` confirmation modal for destructive SQL |

---

## 2. Verification & Quality Checks
- **Backend Unit Tests (`cargo test --manifest-path backend/Cargo.toml`):** Passed (`3 passed; 0 failed` — `crypto::tests::roundtrip_and_tamper_detection`, `sql_guard::tests::detects_safe_select_and_writable_cte`, `sql_guard::tests::detects_destructive_statements_and_safe_updates`).
- **Backend Strict Linter (`cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`):** Passed with zero warnings (exit code `0`).
- **Frontend TypeScript (`npm --prefix frontend run typecheck`):** Passed (`tsc --noEmit`, exit code `0`).
- **Frontend Linter (`npm --prefix frontend run lint`):** Passed (`eslint src`, exit code `0`).
- **Frontend Build (`npm --prefix frontend run build`):** Passed (`vite build`, 1,683 modules transformed, exit code `0`).
