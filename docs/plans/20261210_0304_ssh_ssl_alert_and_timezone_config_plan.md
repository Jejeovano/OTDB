# Implementation Plan: SSH/SSL Untested Alert & Per-Connection Timezone Config

## 1. Goal & Acceptance Criteria (DoD)
- **SSH & SSL Untested Alert**:
  - Display a clear amber warning banner on the `/connections` page (`ConnectionsPage.tsx`) stating that **SSH Tunnel** and **SSL/TLS** features have not yet been tested against live targets.
  - Display inline warning callouts inside the **SSL / TLS** and **SSH Tunnel** tabs of `ConnectionFormModal.tsx`.
- **Per-Connection Timezone Configuration**:
  - Persist an optional `timezone` string (e.g., `UTC`, `Asia/Jakarta`, `America/New_York`, `+07:00`) per connection in `otdb_meta.db` (auto-migrated idempotently for existing databases).
  - Validate `timezone` strictly (allowing only `[A-Za-z0-9_/+:-]`, 1–64 chars) on create/update and before session SQL execution to prevent SQL injection.
  - Apply the configured session timezone inside `.after_connect(...)` for PostgreSQL (`SET TIME ZONE '...'`) and MySQL/MariaDB (`SET time_zone = '...'`).
  - Include `timezone` (with backward-compatible `#[serde(default)]`) in `.otdb-vault` export and restore.
  - Expose a **Session Timezone** input with common presets in `ConnectionFormModal.tsx` (for non-SQLite engines) and show a `TZ` badge on connection cards in `ConnectionsPage.tsx` when configured.
- **Out of Scope**:
  - HTTP tunneling, SOCKS5/HTTP proxy support, SQLite session timezone commands (not supported by SQLite), and live SSH/SSL server integration tests.

## 2. File & Component Matrix
| File | Change | Target Symbols / Details |
| --- | --- | --- |
| `backend/migrations/0001_otdb_meta.sql` | Modify | Add `timezone TEXT` column to `connections` DDL |
| `backend/src/db/meta.rs` | Modify | Add `ensure_connection_columns` in `init_meta_pool` to `ALTER TABLE connections ADD COLUMN timezone TEXT` when missing |
| `backend/src/db/repo_connections.rs` | Modify | Add `timezone: Option<String>` to `ConnectionPublic`, `ResolvedConnection`, `CreateConnectionInput`, `UpdateConnectionInput`, `ConnectionRow`; add `validate_timezone`; update `create_for_profile` and `update_for_profile` |
| `backend/src/api/connections.rs` | Modify | Add `#[serde(default)] pub timezone: Option<String>` to `VaultExportConnection` and wire it into `export_connections_vault` and `restore_connections_vault` |
| `backend/src/drivers/postgres.rs` | Modify | Run `SET TIME ZONE '<tz>'` in `PostgresDriver::connect` `.after_connect` when `conn.timezone` is set |
| `backend/src/drivers/mysql.rs` | Modify | Run `SET time_zone = '<tz>'` in `MySqlMariaDriver::connect` `.after_connect` when `conn.timezone` is set |
| `frontend/src/types/api.ts` | Modify | Add `timezone: string \| null` to `ConnectionPublic` and `timezone?: string \| null` to `ConnectionFormPayload` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modify | Add SSH/SSL untested alert banner and `TZ` badge on connection cards |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Modify | Add inline SSH/SSL untested alerts in `ssl` and `ssh` tabs; add `Session Timezone` field (with datalist presets) in `general` tab |

## 3. Step-by-Step Execution Phases
1. **Phase 1: Metadata Schema & Connection Repository (`backend/migrations/0001_otdb_meta.sql`, `backend/src/db/meta.rs`, `backend/src/db/repo_connections.rs`, `backend/src/api/connections.rs`)**
   - Add `timezone TEXT` to `connections` and an idempotent `PRAGMA` column check in `meta.rs`.
   - Update all connection structs/queries and `.otdb-vault` export/import structs with `timezone` + strict character validation (`validate_timezone`).
2. **Phase 2: Database Drivers (`backend/src/drivers/postgres.rs`, `backend/src/drivers/mysql.rs`)**
   - In `PostgresDriver::connect` and `MySqlMariaDriver::connect`, pass validated `timezone` into `.after_connect(...)` so every pooled connection initializes with the configured session timezone.
3. **Phase 3: Frontend Types & UI (`frontend/src/types/api.ts`, `frontend/src/features/connections/ConnectionsPage.tsx`, `frontend/src/features/connections/ConnectionFormModal.tsx`)**
   - Update TypeScript interfaces.
   - Add the SSH & SSL "not yet tested" alert banner on `ConnectionsPage.tsx` and inline tab warnings in `ConnectionFormModal.tsx`.
   - Add the `Session Timezone` input (with common IANA & offset presets via `<datalist>`) in `ConnectionFormModal.tsx` and display the timezone badge on connection cards.
4. **Phase 4: Verification**
   - Run backend formatting, clippy, and unit tests, plus frontend typecheck, lint, and production build.

## 4. Risk & Compatibility Analysis
- **Existing `otdb_meta.db` files**: Handled via `ensure_connection_columns` checking `pragma_table_info('connections')` before running `ALTER TABLE`.
- **Existing `.otdb-vault` backups**: `#[serde(default)]` on `VaultExportConnection.timezone` ensures older backups import cleanly as `None`.
- **SQL Injection / Invalid Timezone**: Strict allowlist validation (`[A-Za-z0-9_/+:-]`, max 64 chars) blocks quotes, semicolons, and whitespace; invalid session timezones on connect surface a clear driver error from PostgreSQL/MySQL.

## 5. Verification Checklist
- `cargo fmt --check` (in `backend/`)
- `cargo clippy --all-targets` (in `backend/`)
- `cargo test` (in `backend/`)
- `npx tsc --noEmit` (in `frontend/`)
- `npm run lint` (in `frontend/`)
- `npm run build` (in `frontend/`)
