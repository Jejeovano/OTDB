# Implementation Plan: Create New Database Button on Connections Page

## 1. Goal & Acceptance Criteria (DoD)

### Goal
Add a **New Database** button on the Connections page so users can create a new database on an existing PostgreSQL, MySQL, or MariaDB server connection directly from the UI, without manually running raw DDL in the SQL Workspace.

### Acceptance Criteria (DoD)
- **Backend Endpoint**: `POST /api/connections/{id}/databases` accepts `{ "name": string }` and creates the database on the target server.
- **Engine Support**:
  - **PostgreSQL**: Executes `CREATE DATABASE "<name>"` using safe identifier quoting (`quote_ident`).
  - **MySQL / MariaDB**: Executes ``CREATE DATABASE `<name>` `` using safe identifier quoting (`quote_ident`).
  - **SQLite**: Returns `400 Bad Request` (`AppError::Validation`) explaining that SQLite uses file-based databases and requires a new connection profile.
- **Safety & Validation**:
  - Enforces `enforce_writable_connection` (`403 ReadOnlyViolation`) when the connection has `is_read_only = true`.
  - Validates database name (non-empty after trimming, max 63/64 chars, no null bytes or control characters).
- **Frontend UI**:
  - Each connection card on `ConnectionsPage` includes a **New Database** button alongside **Test** and **Inspect Schema** (disabled with a clear tooltip if `is_read_only` or `engine === "sqlite"`).
  - `ObjectExplorerTree` also exposes a **+ New Database** button in the `Databases` bar when a writable non-SQLite connection's schema is open.
  - Clicking either button opens `CreateDatabaseModal` with database name input, validation, loading state, and inline error display.
  - On success, the modal closes, the connection's schema query is invalidated/refetched, and if that connection is currently selected, `selectedDatabase` switches to the newly created database.
- **Out of Scope**:
  - Dropping/deleting databases, custom tablespace/owner/template options, or creating new SQLite files from this modal.

---

## 2. File & Component Matrix

| File | Change Type | Target Symbols / Responsibility |
| :--- | :--- | :--- |
| `backend/src/api/connections.rs` | Modified | Add `CreateDatabaseInput`, `CreateDatabaseResult`, and `create_database` handler with validation, `enforce_writable_connection`, and engine-specific `CREATE DATABASE` DDL execution. |
| `backend/src/api/mod.rs` | Modified | Register `POST /connections/{id}/databases` route in `build_router`. |
| `frontend/src/types/api.ts` | Modified | Add `CreateDatabasePayload` and `CreateDatabaseResult` interfaces. |
| `frontend/src/lib/apiClient.ts` | Modified | Add `api.createDatabase(id, payload)` method. |
| `frontend/src/features/connections/CreateDatabaseModal.tsx` | Added | Modal component for entering a new database name, displaying target connection info, validating input, and submitting. |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Add **New Database** button to connection cards, manage `createDbTarget` state, render `CreateDatabaseModal`, and refresh/select the new database on success. |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modified | Add optional `onCreateDatabase` and `canCreateDatabase` props to render a **+ New Database** pill in the `Databases` bar. |

---

## 3. Step-by-Step Execution Phases

### Phase 1: Backend API & Safety Guard
1. In `backend/src/api/connections.rs`:
   - Define `CreateDatabaseInput { pub name: String }` and `CreateDatabaseResult { pub database_name: String }`.
   - Implement `pub async fn create_database(State(state), Path(id), Json(input))`:
     - Fetch `resolved` connection via `state.connections.get_resolved(&id).await?`.
     - Enforce `enforce_writable_connection(&resolved.name, resolved.is_read_only, "create database")?`.
     - Reject `EngineKind::Sqlite` with `AppError::Validation`.
     - Validate `db_name` (trimmed non-empty, length <= 64, no `\0` or control chars).
     - Build `CREATE DATABASE {quoted}` using `quote_ident(resolved.engine, db_name)`.
     - Connect via `state.drivers.connect(&resolved).await?` and execute `connected.driver.execute_ddl(&sql).await?`.
     - Return `(StatusCode::CREATED, Json(CreateDatabaseResult { database_name }))`.
2. In `backend/src/api/mod.rs`:
   - Add `.route("/connections/{id}/databases", post(connections::create_database))`.

### Phase 2: Frontend Types, API Client & Modal
1. In `frontend/src/types/api.ts`:
   - Add `CreateDatabasePayload` and `CreateDatabaseResult`.
2. In `frontend/src/lib/apiClient.ts`:
   - Add `createDatabase: (id: string, payload: CreateDatabasePayload) => request<CreateDatabaseResult>(...)`.
3. Create `frontend/src/features/connections/CreateDatabaseModal.tsx`:
   - Match `ConnectionFormModal` dark-theme Tailwind styling (`bg-slate-900`, `border-slate-800`, `indigo-600` primary action).
   - Provide database name input, inline validation, error banner, and loading spinner/disabled state during submission.

### Phase 3: Connections Page & Object Explorer Integration
1. In `frontend/src/features/connections/ConnectionsPage.tsx`:
   - Add `createDbConnection` state (`ConnectionPublic | null`).
   - Add a **New Database** button on each connection card (disabled when `conn.is_read_only` or `conn.engine === "sqlite"`).
   - Wire `createDatabaseMutation` to call `api.createDatabase`, invalidate `["schema", conn.id]` queries, and set `selectedId` + `selectedDatabase` to the new database.
   - Render `CreateDatabaseModal` when `createDbConnection` is set.
2. In `frontend/src/features/connections/ObjectExplorerTree.tsx`:
   - Add optional `canCreateDatabase?: boolean` and `onCreateDatabase?: () => void` props.
   - Render a compact **+ New Database** button in the `Databases` bar when `onCreateDatabase` is provided.

### Phase 4: Verification
- Run backend formatting, clippy, and unit tests.
- Run frontend TypeScript check, ESLint, and Vite production build.

---

## 4. Risk & Compatibility Analysis
- **PostgreSQL Transaction Block**: PostgreSQL forbids `CREATE DATABASE` inside a `BEGIN ... COMMIT` block. `PostgresDriver::execute_ddl` uses `sqlx::raw_sql(sql).execute(&self.pool)` without wrapping in a transaction, so `CREATE DATABASE` executes cleanly.
- **SQL Injection**: Database names are quoted with `quote_ident(resolved.engine, db_name)` rather than interpolated raw, preventing identifier escape or statement injection.
- **Read-Only Connections**: Both backend (`enforce_writable_connection`) and frontend (disabled button + tooltip) prevent database creation on read-only profiles.
- **SQLite Connections**: File-based SQLite cannot create a separate database via `CREATE DATABASE` on the same handle; both UI and backend handle this explicitly with a clear message.

---

## 5. Verification Checklist
- `cargo fmt --check` (in `backend/`)
- `cargo clippy --all-targets -- -D warnings` (in `backend/`)
- `cargo test` (in `backend/`)
- `npx tsc --noEmit` (in `frontend/`)
- `npm run lint` (in `frontend/`)
- `npm run build` (in `frontend/`)
