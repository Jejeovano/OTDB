# Implementation Summary: Multi-Profile App Lock, Per-User Encrypted Vaults & Auto-Wipe

Paired Plan: `docs/plans/20261210_app_lock_vault_plan.md`

## 1. Change Matrix

| File | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/migrations/0002_app_lock.sql` | Added | Adds `vault_profiles` table for multi-profile PIN/DEK storage and timer/attempt settings. |
| `backend/src/config.rs` | Modified | Tracks `secret_key_configured` flag so the UI warns when `OTDB_SECRET_KEY` is unset. |
| `backend/src/error.rs` | Modified | Adds `AppError::Locked` (`423`) and `AppError::Unauthorized` (`401`) RFC-7807 responses. |
| `backend/src/security/crypto.rs` | Modified | Adds PBKDF2-HMAC-SHA256 (600,000 iterations), DEK wrap/unwrap, `enc:v1:` metadata encryption, and `.otdb-vault` export/decrypt helpers. |
| `backend/src/security/lock_manager.rs` | Added | Implements multi-profile `LockManager`, `UnlockedSession` map, progressive cooldown, sudo-mode settings validation, PIN change, and per-user wipe. |
| `backend/src/security/mod.rs` | Modified | Exports `lock_manager`. |
| `backend/src/db/meta.rs` | Modified | Runs `0002_app_lock.sql`, idempotently adds `profile_id` columns/indexes, and implements transactional `wipe_profile_data`. |
| `backend/src/db/repo_connections.rs` | Modified | Scopes connections by `profile_id` and encrypts/decrypts metadata fields with each profile's DEK. |
| `backend/src/db/repo_queries.rs` | Modified | Scopes snippets and query history by `profile_id`, encrypts/decrypts sensitive text, and adds `clear_history_for_profile`. |
| `backend/src/db/repo_jobs.rs` | Modified | Scopes jobs by `profile_id`, encrypts/decrypts `config_json`/`error_message`, and adds `clear_terminal_jobs_for_profile`. |
| `backend/src/jobs/manager.rs` | Modified | Adds profile-scoped job start/resume/pause/cancel and `cancel_jobs_for_profile` before profile wipes. |
| `backend/src/query/executor.rs` | Modified | Scopes SQL execution and query history recording by `profile_id` and profile DEK. |
| `backend/src/query/magic_search.rs` | Modified | Scopes Magic Search connection lookup by `profile_id` and profile DEK. |
| `backend/src/api/lock.rs` | Added | Implements `/api/lock/*` endpoints with `HttpOnly; SameSite=Strict` session cookies and typed wipe confirmation. |
| `backend/src/api/connections.rs` | Modified | Scopes all connection/DB/table endpoints by `UnlockedSession` and adds `.otdb-vault` export/preview/restore endpoints. |
| `backend/src/api/query.rs` | Modified | Scopes query/snippet/history endpoints by `UnlockedSession` and adds `DELETE /api/query/history`. |
| `backend/src/api/jobs.rs` | Modified | Scopes job and SSE endpoints by `UnlockedSession` and adds `DELETE /api/jobs`. |
| `backend/src/api/migrations.rs` | Modified | Scopes migration plan and schema diff connection lookups by `UnlockedSession`. |
| `backend/src/api/mod.rs` | Modified | Mounts `/api/lock/*`, `/api/connections/vault/*`, `DELETE /api/jobs`, `DELETE /api/query/history`, and `require_unlocked_middleware`. |
| `backend/src/state.rs` | Modified | Integrates `LockManager` into `AppState`. |
| `frontend/src/types/api.ts` | Modified | Adds TypeScript interfaces for multi-profile lock, settings, and `.otdb-vault` backup/restore. |
| `frontend/src/lib/apiClient.ts` | Modified | Sends `credentials: "include"`, dispatches `otdb:backend-locked` on `423`, and adds lock, cleanup, and vault backup APIs. |
| `frontend/src/hooks/useIdleLock.ts` | Added | Tracks mouse/keyboard/scroll/touch activity, `visibilitychange`/`focus`, and cross-tab `BroadcastChannel` activity. |
| `frontend/src/hooks/useJobEvents.ts` | Modified | Enables `withCredentials: true` on `EventSource` for cookie-authenticated SSE streams. |
| `frontend/src/features/lock/LockContext.tsx` | Added | Coordinates Stage 1 frontend lock, Stage 2 backend lock, cross-tab sync, and query cache clearing. |
| `frontend/src/features/lock/LockScreenModal.tsx` | Added | Starter setup form (with `OTDB_SECRET_KEY` generator), profile switcher, unlock screen, and typed Forgot PIN wipe flow. |
| `frontend/src/features/lock/LockSettingsModal.tsx` | Added | Settings panel with On/Off & pause-on-jobs warning confirmations, sudo-mode PIN check, Change PIN, and History Cleanup. |
| `frontend/src/features/connections/ConnectionVaultBackupModal.tsx` | Added | UI for PIN-verified `.otdb-vault` export and passphrase-verified preview/restore. |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | Adds **Backup / Restore Vault** button and modal. |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Adds active profile badge, **Lock**, **Switch**, and **Settings** controls and renders lock modals. |
| `frontend/src/main.tsx` | Modified | Wraps `BrowserRouter` in `LockProvider`. |

---

## 2. Technical Breakdown

- **Per-User DEK & `otdb_meta.db` Encryption**: Each profile in `vault_profiles` generates a unique 256-bit DEK wrapped by a PBKDF2-HMAC-SHA256 KEK (600,000 iterations + 16-byte random salt). Connection names/hosts/usernames/paths, saved snippets, query history, and job configs are encrypted with `enc:v1:` AES-256-GCM envelopes using that profile's DEK.
- **Two-Stage Lock & Cross-Tab Sync**: Stage 1 (`useIdleLock`) monitors input events and `document.visibilitychange` / `window.focus` timestamps (shared via `BroadcastChannel` + `localStorage`), locking the UI with an opaque blurred overlay (`LockScreenModal`). Stage 2 (`LockManager` + `require_unlocked_middleware`) tracks `HttpOnly; SameSite=Strict` cookie sessions and returns `423 Locked` after backend inactivity.
- **Brute-Force Protection & Per-User Wipe**: Failed attempts persist in `vault_profiles.failed_attempts` with a progressive cooldown after 3+ failures; reaching `max_attempts` (default `10`, range `3`–`20`) or confirming **Forgot PIN** cancels active jobs for that `profile_id` and deletes only that profile's rows.
- **Panel Hardening & History Cleanup**: Weakening lock settings requires warning confirmation and current PIN re-entry. `LockSettingsModal` also includes **Change PIN / Passphrase**, **Clear Jobs & History** (terminal jobs only), and **Clear SQL Query History** (preserving snippets).
- **Portable `.otdb-vault` Backup & Restore**: Exports connections encrypted with a separate user-supplied Backup Passphrase after mandatory PIN re-confirmation, and restores with preview and `skip`/`overwrite`/`copy` conflict handling.

---

## 3. Verification & Quality Checks

- **Backend (`cd backend`)**:
  - `cargo fmt --check` — Passed
  - `cargo clippy --all-targets -- -D warnings` — Passed (0 warnings)
  - `cargo test` — Passed (`15 passed; 0 failed`)
- **Frontend (`cd frontend`)**:
  - `npx tsc --noEmit` — Passed
  - `npm run lint` — Passed
  - `npm run build` — Passed
