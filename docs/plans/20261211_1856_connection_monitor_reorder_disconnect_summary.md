# Post-Task Summary: Background Connection Health Monitor, Alerts, Drag-and-Drop Reorder & Disconnect

## 1. Change Matrix Table
| File | Type | Impact Analysis |
| --- | --- | --- |
| `backend/src/db/meta.rs` | Modified | Added idempotent `sort_order INTEGER NOT NULL DEFAULT 0` column to `connections` |
| `backend/src/security/lock_manager.rs` | Modified | Added `profile_vaults` and `disconnect_alerts` tracking (`ConnectionDisconnectAlert`) plus alert list/dismiss/clear helpers and cleanup on lock/expiry/eviction |
| `backend/src/db/repo_connections.rs` | Modified | Added `sort_order` to `ConnectionPublic`/`ConnectionRow`, `ORDER BY sort_order ASC, updated_at DESC, name ASC`, and `reorder_for_profile` |
| `backend/src/drivers/health_monitor.rs` | Added | Added 60-second background health monitor (`spawn_connection_health_monitor`) pinging active tested connections with a 10-second timeout |
| `backend/src/drivers/mod.rs` | Modified | Exported `health_monitor` module |
| `backend/src/api/connections.rs` | Modified | Added `disconnect_connection`, `reorder_connections`, `list_connection_alerts`, `dismiss_connection_alert`, `dismiss_all_connection_alerts`, and vault/alert updates on `test_connection` |
| `backend/src/api/mod.rs` | Modified | Mounted `/connections/reorder`, `/connections/alerts`, `/connections/alerts/dismiss-all`, `/connections/alerts/{id}/dismiss`, and `/connections/{id}/disconnect` |
| `backend/src/main.rs` | Modified | Started `spawn_connection_health_monitor(state.clone())` at server startup |
| `frontend/src/types/api.ts` | Modified | Added `sort_order` to `ConnectionPublic` and `ConnectionDisconnectAlert` interface |
| `frontend/src/lib/apiClient.ts` | Modified | Added `disconnectConnection`, `reorderConnections`, `listConnectionAlerts`, `dismissConnectionAlert`, and `dismissAllConnectionAlerts` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Added **Disconnect** button on tested cards and Option A HTML5 drag-and-drop reordering within Localhost and Remote groups |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Added 15-second alert polling while unlocked, `["connections"]` cache invalidation, and dismissible `role="alert"` disconnection toasts |

## 2. Technical Breakdown
- **Background 1-minute monitor:** `spawn_connection_health_monitor` ticks every 60 seconds, reads `(profile_id, vault, conn_ids)` from `LockManager::active_tested_targets()`, and pings each tested connection concurrently with a 10-second timeout. On failure, it unmarks the connection as tested and records a deduplicated `ConnectionDisconnectAlert`.
- **Global disconnection alerts:** `AppShell` polls `GET /api/connections/alerts` every 15 seconds while unlocked. When new alerts appear, it invalidates `["connections"]` so other menus drop the disconnected connection immediately, and renders a dismissible toast with **Connections** navigation and **Dismiss** actions.
- **Disconnect & Option A drag-and-drop:** `ConnectionsPage` renders a **Disconnect** button on tested cards (`POST /api/connections/{id}/disconnect`) and supports drag-and-drop reordering (`PUT /api/connections/reorder`) constrained within the `localhost`/`127.0.0.1` group or within the remote group so local connections stay pinned at the top.

## 3. Verification & Quality Checks
- `cargo fmt --check` (passed, exit code 0)
- `cargo test` (34 passed, 0 failed)
- `npm run lint` (0 errors, 1 pre-existing warning in `SameEngineCloneWizard.tsx`)
- `npx tsc --noEmit` (passed, exit code 0)
- `npm run build` (passed, exit code 0)
