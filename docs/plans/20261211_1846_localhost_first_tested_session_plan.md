# Implementation Plan: Localhost-First Connection Ordering & Session-Tested Filtering

## 1. Goal & Acceptance Criteria (DoD)
- **Localhost-first ordering:** Connections whose `host` is `localhost` or `127.0.0.1` (case-insensitive, trimmed) always appear at the top of the connection list returned by `GET /api/connections`, preserving the existing `updated_at DESC, name ASC` order within both the localhost group and the non-localhost group.
- **Session-scoped tested connections:**
  - `LockManager` tracks an in-memory `HashSet<String>` of successfully tested connection IDs per `profile_id` for the active unlocked session.
  - `POST /api/connections/{id}/test` marks the connection as tested on success and removes it from the tested set on failure.
  - `PUT /api/connections/{id}` and `DELETE /api/connections/{id}` remove the connection ID from the tested set so edited connections must be re-tested and deleted connections are cleaned up.
  - Locking a session (`lock_session`), session idle expiration (`validate_and_touch`), or profile session eviction (`evict_profile_sessions`) clears the tested set when no active sessions remain for that profile.
- **API & UI filtering:**
  - `ConnectionPublic` exposes `tested_in_session: bool`, and `GET /api/connections` supports `?tested_only=true`.
  - `ConnectionsPage` still displays all connections (so users can manage and test untested/failed ones), shows a `Tested` indicator for `tested_in_session` connections, and invalidates `["connections"]` after every test attempt.
  - All other menus (`SQL Query`, `Magic Query`, `Advanced SQL`, `Compare`, `Migrate`, `Copy`, `Backup`, `Restore`, `Analyze`, `Redundancy`, `Optimize`) query `api.listTestedConnections()` (`/api/connections?tested_only=true`) so untested or failed connections do not appear in their dropdowns.
- **Out of scope:** Persisting test status across server restarts or lock/unlock cycles; changing how `JobsHistoryPage` displays historical job connection names.

## 2. File & Component Matrix
| File | Target | Change |
| --- | --- | --- |
| `backend/src/security/lock_manager.rs` | `LockManager` | Add `tested_connections` map + `mark_connection_tested`, `unmark_connection_tested`, `tested_connection_ids`, `clear_tested_connections`, and cleanup on lock/expiry/eviction |
| `backend/src/db/repo_connections.rs` | `ConnectionPublic`, `ConnectionRepo::list_for_profile` | Add `tested_in_session: bool`; stably sort `localhost` / `127.0.0.1` hosts to the top |
| `backend/src/api/connections.rs` | `list_connections`, `test_connection`, `update_connection`, `delete_connection` | Support `?tested_only=true`, populate `tested_in_session`, and update tested state on test/update/delete |
| `frontend/src/types/api.ts` | `ConnectionPublic` | Add `tested_in_session: boolean` |
| `frontend/src/lib/apiClient.ts` | `api` | Add `listTestedConnections` calling `/api/connections?tested_only=true` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | `handleTestConnection`, connection card | Invalidate `["connections"]` on test success/failure; show `Tested` badge when `tested_in_session` is true |
| `frontend/src/features/sql/SqlWorkspacePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/magic-query/MagicQueryPage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/advanced-sql/AdvancedSqlQueryPage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/compare/ComparePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/migrate/MigratePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/copy/CopyPage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/backup/BackupPage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/backup/RestorePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/analysis/AnalyzePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/analysis/RedundancyPage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |
| `frontend/src/features/analysis/OptimizePage.tsx` | `connectionsQuery` | Switch to `["connections", "tested"]` + `api.listTestedConnections` |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Backend Session Tracking & Sorting:** Update `LockManager`, `ConnectionRepo`, and `api/connections.rs`.
2. **Phase 2 — Frontend API & Pages:** Update `types/api.ts`, `apiClient.ts`, `ConnectionsPage.tsx`, and the 11 other feature pages.
3. **Phase 3 — Verification:** Run backend formatting/tests and frontend type-check, linter, and production build.

## 4. Risk & Compatibility Analysis
- **Existing selections in other menus:** If a user previously had a connection selected in another menu and that connection later fails a test or is edited, `connections` will no longer include it; existing `useEffect` / `find` guards on those pages handle empty/missing selections cleanly without crashing.
- **No DB migration required:** `tested_connections` is intentionally session-scoped in memory on `LockManager`, avoiding schema changes to `otdb_meta.db`.

## 5. Verification Checklist
- `cargo fmt --check` and `cargo test` in `backend/`
- `npm run lint`, `npx tsc --noEmit`, and `npm run build` in `frontend/`
