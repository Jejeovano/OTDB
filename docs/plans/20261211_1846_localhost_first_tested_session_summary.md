# Post-Task Summary: Localhost-First Connection Ordering & Session-Tested Filtering

## 1. Change Matrix Table
| File | Type | Impact Analysis |
| --- | --- | --- |
| `backend/src/security/lock_manager.rs` | Modified | Added in-memory per-profile `tested_connections` tracking and cleanup on lock, idle timeout, and profile eviction |
| `backend/src/db/repo_connections.rs` | Modified | Added `tested_in_session` to `ConnectionPublic`, `is_localhost_host`, and stable localhost-first sorting in `list_for_profile` / `list_resolved_for_profile` |
| `backend/src/api/connections.rs` | Modified | Added `?tested_only=true` filtering to `list_connections`, populated `tested_in_session`, and updated tested state on test/update/delete |
| `frontend/src/types/api.ts` | Modified | Added `tested_in_session: boolean` to `ConnectionPublic` |
| `frontend/src/lib/apiClient.ts` | Modified | Added `api.listTestedConnections()` calling `/api/connections?tested_only=true` |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Invalidated `["connections"]` after test attempts and added `TESTED` badge on tested connection cards |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/query/MagicQueryPage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/compare/ComparePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/migrate/MigratePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/copy/CopyPage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/backups/BackupPage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/backups/RestorePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/analysis/AnalyzePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/analysis/RedundancyPage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |
| `frontend/src/features/analysis/OptimizePage.tsx` | Modified | Switched connection query to `api.listTestedConnections` |

## 2. Technical Breakdown
- **Localhost-first sorting:** `is_localhost_host` checks whether the decrypted `host` (trimmed, case-insensitive) is `"localhost"` or `"127.0.0.1"`. `ConnectionRepo::list_for_profile` and `list_resolved_for_profile` stably sort matching connections to the front while preserving `updated_at DESC, name ASC` within each group.
- **Session-scoped tested connections:** `LockManager` stores `HashMap<String, HashSet<String>>` keyed by `profile_id`. `test_connection` inserts the connection ID on success and removes it on failure; `update_connection` and `delete_connection` also remove it so edited connections must be re-tested. Locking, idle session expiry, or profile eviction clears the set when no active sessions remain for that profile.
- **Frontend filtering:** `ConnectionsPage` still lists all connections via `api.listConnections()` so users can manage and test any connection, while all 11 other menus use `api.listTestedConnections()` (`/api/connections?tested_only=true`).

## 3. Verification & Quality Checks
- `cargo fmt --check` (passed, exit code 0)
- `cargo test` (34 passed, 0 failed)
- `npm run lint` (0 errors, 1 pre-existing warning in `SameEngineCloneWizard.tsx`)
- `npx tsc --noEmit` (passed, exit code 0)
- `npm run build` (passed, exit code 0)
