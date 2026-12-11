# Implementation Plan: Connection Health Monitor, Alerts, Drag-and-Drop Reorder & Disconnect

## 1. Goal & Acceptance Criteria (DoD)
- **Background 1-minute connection health monitor:**
  - `spawn_connection_health_monitor` runs every 60 seconds (`CONNECTION_HEALTH_CHECK_INTERVAL_SECS = 60`), resolving and pinging every connection currently in `LockManager::tested_connections` (with a 10-second timeout per connection).
  - Works in both standard App Lock mode and `OTDB_BYPASS_STARTER_LOCK` mode by storing the active profile's `CredentialVault` when a connection is marked tested.
  - On ping/connect failure, the connection is removed from `tested_connections` (immediately hiding it from other menus) and a deduplicated `ConnectionDisconnectAlert` is recorded for that profile.
- **Disconnection alerts & manual disconnect:**
  - `GET /api/connections/alerts` returns pending `ConnectionDisconnectAlert` items for the active profile.
  - `POST /api/connections/alerts/{id}/dismiss` and `POST /api/connections/alerts/dismiss-all` dismiss alerts.
  - `POST /api/connections/{id}/disconnect` removes the connection from `tested_connections` and clears any pending disconnect alerts for that connection.
  - Re-testing a connection successfully (`POST /api/connections/{id}/test`) clears any pending disconnect alert for that connection.
  - Locking, idle expiry, or profile eviction clears pending alerts and cached vaults.
- **Drag-and-drop reordering (Option A — localhost pinned):**
  - `connections.sort_order` (`INTEGER NOT NULL DEFAULT 0`) is added idempotently in `meta.rs`.
  - `PUT /api/connections/reorder` persists `ordered_ids` into `sort_order`.
  - `ConnectionsPage` supports native HTML5 drag-and-drop reordering within the `localhost`/`127.0.0.1` group and within the remote/other group, keeping local connections pinned at the top.
  - `ConnectionsPage` renders a **Disconnect** button on tested connection cards.
- **Frontend global alert toast:**
  - `AppShell` polls `api.listConnectionAlerts()` every 15 seconds while unlocked, invalidates `["connections"]` when alerts appear, and renders a dismissible `role="alert"` disconnection banner with **Connections** navigation and **Dismiss** actions.

## 2. File & Component Matrix
| File | Target | Change |
| --- | --- | --- |
| `backend/src/db/meta.rs` | `ensure_connection_columns` | Add `sort_order INTEGER NOT NULL DEFAULT 0` |
| `backend/src/security/lock_manager.rs` | `LockManager`, `ConnectionDisconnectAlert` | Track `profile_vaults` and `disconnect_alerts`; add alert helpers + cleanup on lock/expiry/eviction |
| `backend/src/db/repo_connections.rs` | `ConnectionPublic`, `ConnectionRow`, `ConnectionRepo` | Add `sort_order`, `ORDER BY sort_order ASC, updated_at DESC, name ASC`, and `reorder_for_profile` |
| `backend/src/drivers/health_monitor.rs` | `spawn_connection_health_monitor` | New 60s background task pinging tested connections with 10s timeout |
| `backend/src/drivers/mod.rs` | module exports | Export `pub mod health_monitor;` |
| `backend/src/api/connections.rs` | handlers | Add `disconnect_connection`, `reorder_connections`, `list_connection_alerts`, `dismiss_connection_alert`, `dismiss_all_connection_alerts`; clear alert on `test_connection` success |
| `backend/src/api/mod.rs` | `protected_api` | Mount reorder, disconnect, and alert routes |
| `backend/src/main.rs` | `main` | Spawn `spawn_connection_health_monitor(state.clone())` |
| `frontend/src/types/api.ts` | interfaces | Add `sort_order` to `ConnectionPublic`; add `ConnectionDisconnectAlert` |
| `frontend/src/lib/apiClient.ts` | `api` | Add `disconnectConnection`, `reorderConnections`, `listConnectionAlerts`, `dismissConnectionAlert`, `dismissAllConnectionAlerts` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | connection cards | Add **Disconnect** button on tested cards and Option A drag-and-drop reordering within local/remote groups |
| `frontend/src/components/layout/AppShell.tsx` | `AppShell` | Poll `api.listConnectionAlerts()`, invalidate `["connections"]`, and render disconnection alert toast(s) |

## 3. Verification Checklist
- `cargo fmt --check` and `cargo test` in `backend/`
- `npm run lint`, `npx tsc --noEmit`, and `npm run build` in `frontend/`
