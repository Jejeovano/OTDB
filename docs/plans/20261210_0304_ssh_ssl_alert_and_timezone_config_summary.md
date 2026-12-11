# Summary: SSH/SSL Untested Alert & Per-Connection Timezone Config

Paired Plan: `docs/plans/20261210_0304_ssh_ssl_alert_and_timezone_config_plan.md`

## 1. Change Matrix
| File | Change Type | Impact Analysis |
| --- | --- | --- |
| `backend/migrations/0001_otdb_meta.sql` | Modified | Added `timezone TEXT` column to `connections` table DDL |
| `backend/src/db/meta.rs` | Modified | Added idempotent `ensure_connection_columns` check in `init_meta_pool` to `ALTER TABLE connections ADD COLUMN timezone TEXT` on existing databases |
| `backend/src/db/repo_connections.rs` | Modified | Added `timezone` to `ConnectionPublic`, `ResolvedConnection`, `CreateConnectionInput`, `UpdateConnectionInput`, `ConnectionRow`; added `normalize_and_validate_timezone` allowlist validator; updated `INSERT` and `UPDATE` queries |
| `backend/src/api/connections.rs` | Modified | Added backward-compatible `#[serde(default)] timezone` to `VaultExportConnection` and wired it into `export_connections_vault` and `restore_connections_vault` |
| `backend/src/drivers/postgres.rs` | Modified | Applied `SET TIME ZONE '<tz>'` in `PostgresDriver::connect` `.after_connect` hook when `conn.timezone` is set |
| `backend/src/drivers/mysql.rs` | Modified | Applied `SET time_zone = '<tz>'` in `MySqlMariaDriver::connect` `.after_connect` hook when `conn.timezone` is set |
| `frontend/src/types/api.ts` | Modified | Added `timezone` to `ConnectionPublic` and `ConnectionFormPayload` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Added amber SSH & SSL untested notice banner and `TZ: <timezone>` badge on connection cards |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Modified | Added inline untested alerts in **SSL / TLS** and **SSH Tunnel** tabs and `Session Timezone` input with `<datalist>` presets in **General** tab |

## 2. Technical Breakdown
- **SSH & SSL Untested Alerts**:
  - `ConnectionsPage.tsx` renders a persistent amber notice banner below `PageHeader` informing users that SSH Tunnel and SSL/TLS modes are implemented in the driver layer but have not yet been tested against live remote targets.
  - `ConnectionFormModal.tsx` displays inline warning callouts inside both the `ssl` and `ssh` tabs.
- **Per-Connection Session Timezone**:
  - `normalize_and_validate_timezone` trims whitespace, maps empty values to `None`, enforces a 64-character cap, and restricts characters to `[A-Za-z0-9_/+:-]` to prevent SQL injection.
  - `PostgresDriver::connect` and `MySqlMariaDriver::connect` execute `SET TIME ZONE '<tz>'` / `SET time_zone = '<tz>'` inside `.after_connect(...)` before any read-only session lock or user query runs.
  - Existing `otdb_meta.db` files auto-migrate via `ensure_connection_columns`, and older `.otdb-vault` exports default `timezone` to `None`.

## 3. Verification & Quality Checks
- **Backend** (`backend/`):
  - `cargo fmt --check`: Passed (exit code 0)
  - `cargo clippy --all-targets`: Passed (exit code 0)
  - `cargo test`: Passed (`15 passed; 0 failed; 0 ignored`)
- **Frontend** (`frontend/`):
  - `npx tsc --noEmit`: Passed (exit code 0)
  - `npm run lint`: Passed (exit code 0)
  - `npm run build`: Passed (exit code 0, `vite build` succeeded)
