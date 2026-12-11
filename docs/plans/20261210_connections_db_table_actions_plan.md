# Implementation Plan: Database & Table Actions on `/connections`

## 1. Goal & Acceptance Criteria (DoD)
**Goal:** Enable safe, engine-aware database (`Drop`, `Truncate`, `Empty`) and table (`Truncate`, `Drop`, `Rename`, `Set Auto-Increment`) actions directly inside `/connections` after inspecting a schema and selecting a database.

**Acceptance Criteria:**
- **Database Actions** (in Object Explorer for the active database):
  - **Truncate Database**: Deletes all rows from every table in the selected database while preserving table structures.
  - **Empty Database**: Drops all tables, views, sequences, triggers, routines, and events inside the selected database while keeping the database itself.
  - **Drop Database**: Drops the selected database (`DROP DATABASE ...`). Blocks system databases (`postgres`, `template0`, `template1`, `mysql`, `information_schema`, `performance_schema`, `sys`) and returns a validation error for SQLite. On Postgres, connects to `postgres` when dropping the currently selected database.
- **Table Actions** (on each table row in `ObjectExplorerTree`):
  - **Truncate Table**: Clears all rows in the table.
  - **Drop Table**: Drops the table.
  - **Rename Table**: Renames the table (`ALTER TABLE ... RENAME TO ...`).
  - **Set Auto-Increment**: Updates the next auto-increment / sequence value for tables with auto-increment columns.
- **Safety & Guardrails:**
  - All mutating endpoints enforce `enforce_writable_connection`.
  - Destructive actions require explicit modal confirmation (typed database name for database-wide actions).
  - Post-action schema query invalidation / `selectedDatabase` reset.

## 2. File & Component Matrix
| File | Change Type | Purpose / Symbols |
| :--- | :--- | :--- |
| `backend/src/api/mod.rs` | Modified | Register database & table action routes |
| `backend/src/api/connections.rs` | Modified | Handlers & DTOs for database and table actions |
| `backend/src/drivers/mod.rs` | Modified | `DatabaseDriver` methods: `set_auto_increment`, `truncate_all_tables`, `empty_database` |
| `backend/src/drivers/postgres.rs` | Modified | Postgres implementations |
| `backend/src/drivers/mysql.rs` | Modified | MySQL/MariaDB implementations |
| `backend/src/drivers/sqlite.rs` | Modified | SQLite implementations |
| `frontend/src/types/api.ts` | Modified | TypeScript payload & result types |
| `frontend/src/lib/apiClient.ts` | Modified | API client methods for database & table actions |
| `frontend/src/features/connections/DatabaseActionModal.tsx` | Added | Confirmation modal for Drop / Truncate / Empty Database |
| `frontend/src/features/connections/TableActionModal.tsx` | Added | Modal for Truncate / Drop / Rename / Set Auto-Increment |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modified | Database action bar & per-table action buttons |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Mutations, modals, read-only guards, cache invalidation |

## 3. Step-by-Step Execution Phases
1. Backend driver primitives (`drivers/mod.rs`, `postgres.rs`, `mysql.rs`, `sqlite.rs`)
2. Backend API handlers & routes (`api/connections.rs`, `api/mod.rs`)
3. Frontend types, API client, and modals (`types/api.ts`, `apiClient.ts`, `DatabaseActionModal.tsx`, `TableActionModal.tsx`)
4. UI integration (`ObjectExplorerTree.tsx`, `ConnectionsPage.tsx`)
5. Verification (`cargo fmt --check`, `cargo clippy`, `cargo test`, `tsc`, `eslint`, `vite build`)

## 4. Verification Checklist
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- `npx tsc --noEmit`
- `npm run lint`
- `npm run build`
