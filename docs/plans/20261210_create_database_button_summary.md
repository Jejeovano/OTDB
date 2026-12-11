# Summary: Create New Database Button on Connections Page

## 1. Change Matrix

| File Path | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/src/api/connections.rs` | Modified | Added `CreateDatabaseInput`, `CreateDatabaseResult`, `validate_database_name`, and `create_database` handler with `enforce_writable_connection`, SQLite rejection, and `quote_ident`-quoted `CREATE DATABASE` DDL execution. |
| `backend/src/api/mod.rs` | Modified | Registered `POST /connections/{id}/databases` route in `build_router`. |
| `frontend/src/types/api.ts` | Modified | Added `CreateDatabasePayload` and `CreateDatabaseResult` interfaces. |
| `frontend/src/lib/apiClient.ts` | Modified | Added `api.createDatabase(id, payload)` client method. |
| `frontend/src/features/connections/CreateDatabaseModal.tsx` | Added | Created modal component for entering and validating a new database name and submitting to `POST /api/connections/{id}/databases`. |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Added **New Database** button to each connection card (disabled for read-only and SQLite connections), wired `createDatabaseMutation`, and rendered `CreateDatabaseModal`. |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modified | Added optional `onCreateDatabase` prop to render a **+ New Database** button in the `Databases` bar. |

---

## 2. Technical Breakdown
- **Backend (`POST /api/connections/{id}/databases`)**:
  - Resolves the connection via `state.connections.get_resolved(&id)`.
  - Calls `enforce_writable_connection(&resolved.name, resolved.is_read_only, "create database")` so read-only connections return `403 ReadOnlyViolation`.
  - Rejects `EngineKind::Sqlite` with `AppError::Validation` since SQLite databases are file-based.
  - Validates the trimmed database name (non-empty, `<= 64` chars, no null/control characters) and quotes it with `quote_ident(resolved.engine, &db_name)` before executing `CREATE DATABASE {quoted}` via `connected.driver.execute_ddl(&sql)`.
- **Frontend**:
  - `CreateDatabaseModal` handles name input, client-side validation, loading state, and inline error display.
  - `ConnectionsPage` adds a **New Database** button on each connection card (disabled with a descriptive tooltip when `is_read_only` or `engine === "sqlite"`). On creation success, it invalidates the `["schema", id]` query and selects the newly created database in the Object Explorer.
  - `ObjectExplorerTree` also exposes a **+ New Database** pill in its `Databases` bar when a writable non-SQLite connection is selected.

---

## 3. Verification & Quality Checks
- **Backend**:
  - `cargo fmt --check` — Passed
  - `cargo clippy --all-targets -- -D warnings` — Passed
  - `cargo test` — Passed (`12 passed; 0 failed`)
- **Frontend**:
  - `npx tsc --noEmit` — Passed
  - `npm run lint` — Passed
  - `npm run build` — Passed (`vite build` succeeded)
