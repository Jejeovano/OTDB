# Implementation Plan: Multi-Profile App Lock, Per-User Encrypted Vaults & Auto-Wipe

## 1. Goal & Acceptance Criteria (DoD)

### Goal
Implement a multi-profile, two-stage App Lock (Frontend UI lock + Backend session lock) with configurable timers, **per-user DEK** encrypted metadata vaults that render `otdb_meta.db` unreadable to humans, **per-user wipe** on brute-force or "Forgot PIN", a Lock Settings panel (On/Off toggle, Change PIN/Passphrase, configurable max failed attempts), and encrypted connection backup/restore.

### Acceptance Criteria
1. **Multi-Profile Vaults & Per-User DEK (`otdb_meta.db`)**:
   - Supports one or more isolated user profiles (`vault_profiles`) on the same device, each with its own `username`, PIN/passphrase, PBKDF2-HMAC-SHA256 salt (600,000 iterations), and **unique 256-bit Data Encryption Key (DEK)**.
   - **Starter Setup Form & `OTDB_SECRET_KEY` Warning**:
     - On first launch (when no profiles exist), a **Starter Setup Form** prompts for **Username**, **PIN / Passphrase** (minimum `6` characters/digits with strength indicator), and **Confirm PIN / Passphrase**; it also displays the active security defaults (*App Lock: On*, *Frontend Lock: 5 min*, *Backend Lock: 15 min*, *Max Attempts: 10*, *Pause on Active Jobs: Off*—with a note that all can be customized in **Lock Settings** or via an optional expandable section) plus a clear consequence notice about the 10-attempt auto-wipe and `.otdb-vault` backup option. Additional profiles can be created from the lock screen using the same starter form.
     - If `OTDB_SECRET_KEY` is not set in the backend environment (currently falling back to the dev key in `AppConfig`), expose `secret_key_configured: false` in lock status and display a prominent warning banner in `LockScreenModal` (including on the **Starter Setup Form**) and `LockSettingsModal` advising the user to configure `OTDB_SECRET_KEY` in `.env` before production use (never exposing any existing key material). Include a **"Generate `OTDB_SECRET_KEY`"** button in the Starter Setup Form warning banner that generates a fresh 32-byte Base64 key locally via `crypto.getRandomValues` with a one-click **Copy `.env` line** button (`OTDB_SECRET_KEY=...`) and a reminder to restart the backend after saving it to `.env` (never persisting or logging the generated key).
   - Sensitive metadata fields across `connections`, `saved_snippets`, `query_history`, `jobs`, `job_logs`, and `audit_events` are scoped by `profile_id` and encrypted with AES-256-GCM using **that profile's DEK**, so inspecting `otdb_meta.db` directly reveals no readable hosts, usernames, SQL queries, or logs—and one profile's DEK cannot decrypt another profile's data.
2. **Stage 1 — Frontend Lock (Activity, Tab Visibility & Cross-Tab Sync)**:
   - Tracks mouse/keyboard/scroll/touch activity and `document.visibilitychange` / `window` `blur` & `focus` timestamps, synchronized across open browser tabs for the active profile via `BroadcastChannel` / `localStorage`.
   - When idle or hidden for longer than the profile's **Frontend Timeout** (default: `5` minutes), locks the UI immediately with an opaque/heavily blurred (`bg-slate-950/95 backdrop-blur-xl`) profile lock overlay so underlying SQL results and connection details cannot be read.
   - Optional **"Pause Auto-Lock While Watching Active Jobs"** setting (default: **Off**); turning it **On** requires an explicit warning confirmation modal.
3. **Stage 2 — Backend Lock (Independent Per-Session Timer)**:
   - Tracks `last_activity_at` per authenticated session (`HttpOnly; SameSite=Strict` session cookie mapped in `HashMap<SessionToken, UnlockedSession>`) on the Axum backend, supporting both `fetch()` API calls and `EventSource` SSE streams (`/api/jobs/{id}/events`).
   - When idle beyond the profile's **Backend Timeout** (default: `15` minutes) or when **Lock Now** is clicked, removes/zeroes that session's in-memory DEK and rejects protected `/api/*` requests with `423 Locked` / `401`.
   - Active background jobs continue running safely on the backend while locked and remain scoped to their owning `profile_id`.
4. **Brute-Force Protection & Per-User Wipe ("Forgot PIN")**:
   - Failed unlock attempts are persisted server-side per profile in `vault_profiles.failed_attempts` against `max_attempts` (default: `10`, configurable in Lock Settings), with a progressive cooldown delay (1–2s after 3+ failed attempts) to prevent accidental rapid burn-through.
   - Reaching `max_attempts` or confirming **Forgot PIN / Reset Profile** cancels any active background jobs owned by that `profile_id` and wipes **only that profile's** connections, query history, snippets, jobs, checkpoints, logs, backup metadata, audit events, and profile record—leaving all other profiles on the device untouched.
5. **Lock Settings, Enable/Disable Toggle & Change PIN/Passphrase**:
   - Accessible from `AppShell` sidebar/header for the active profile, allowing configuration of **App Lock On/Off** (default: **On**; turning **Off** requires an explicit warning confirmation modal; note that disabling auto-lock stops idle/tab locking while still requiring PIN entry once after a backend restart to unwrap the DEK), Frontend timeout, Backend timeout, Max failed attempts (`10` default, bounded `3`–`20`), **"Pause Auto-Lock While Watching Active Jobs"** (default: **Off**, with warning confirmation when turning **On**), manual **Lock Now**, **Switch Profile**, a **Backup Reminder** banner for `.otdb-vault`, and **Change PIN / Passphrase** (verifies current PIN/passphrase, enforces 6+ char minimum with strength hint, and re-wraps that profile's DEK without losing data).
   - **Panel Hardening ("Sudo Mode" & Anti-Tampering)**:
     - Saving any security-weakening change in `LockSettingsModal` (turning App Lock **Off**, raising `max_attempts`, increasing timeouts, or enabling **Pause Auto-Lock**) **requires an explicit warning confirmation** explaining the exact security consequence **and re-entering the current PIN/passphrase** on the backend so a walk-up user on an unlocked tab cannot silently disable protection or hijack the PIN.
     - **Forgot PIN / Reset Profile** requires typing the profile `username` (or `RESET`) in the confirmation modal to prevent accidental wipes.
     - All PIN/passphrase inputs use masked fields (`type="password"`, `autoComplete="off"`), are wrapped in `Zeroizing<String>` on the backend, and are never written to `tracing` logs or `audit_events`.
6. **Encrypted Connection Backup & Restore (No Plaintext Exports)**:
   - **Self-Contained Encrypted Export (`.otdb-vault`)**: Exports the active profile's saved connections (including credentials, SSL, and SSH keys/passphrases) encrypted with AES-256-GCM using a key derived from a user-supplied **Backup Passphrase** (PBKDF2-HMAC-SHA256 + random 16-byte salt), independent of `OTDB_SECRET_KEY` or the profile's DEK so backups remain portable across wipes or new instances.
   - **Mandatory PIN Re-Confirmation**: Exporting requires an unlocked session **and** re-verification of the active profile's current PIN/passphrase, with no exceptions.
   - **Safe Restore Flow**: Decrypts `.otdb-vault` with the Backup Passphrase, previews connection count/names, handles duplicate names (Skip / Overwrite / Import as copy), and re-encrypts all imported credentials with the active profile's DEK before saving to `otdb_meta.db`.
   - **No Plaintext Export**: Plaintext JSON/CSV export of connection credentials is strictly disallowed.
7. **History Cleanup in Settings (`LockSettingsModal`)**:
   - Provides a **Data & History Cleanup** section inside `LockSettingsModal` for the active profile with separate actions for **Clear Jobs & History** and **Clear SQL Query History**.
   - **Clear Jobs & History**: Deletes only terminal jobs (`completed`, `failed`, `cancelled`) owned by the active `profile_id` along with their `job_checkpoints` and `job_logs` rows; leaves `queued`, `running`, and `paused_error` jobs untouched so active or resumable migrations are never disrupted.
   - **Clear SQL Query History**: Deletes `query_history` rows owned by the active `profile_id` (all or scoped to a selected `connection_id`) while preserving `saved_snippets`.
   - Both actions require an explicit confirmation prompt in `LockSettingsModal` and immediately invalidate the corresponding React Query caches (`["jobs"]`, `["job-detail"]`, `["query-history"]`).

### Out of Scope
- Enterprise OAuth/SSO or centralized RBAC server.
- SQLCipher C-library linking (using pure-Rust AES-256-GCM + PBKDF2-HMAC-SHA256 with existing `Cargo.toml` crates).

---

## 2. File & Component Matrix

| File | Change Type | Target Components / Symbols | Purpose |
| :--- | :--- | :--- | :--- |
| `backend/migrations/0002_app_lock.sql` | Added | `vault_profiles` table, `profile_id` columns | Creates `vault_profiles` (`id`, `username`, `is_enabled`, `pbkdf2_salt`, `wrapped_dek`, `pin_verifier`, timers, `max_attempts`, `failed_attempts`) and adds `profile_id` scoping to user tables. |
| `backend/src/security/crypto.rs` | Modified | `derive_kek_pbkdf2`, `CredentialVault::from_raw_bytes`, `wrap_dek`, `unwrap_dek`, `encrypt_vault_export`, `decrypt_vault_export` | Pure-Rust PBKDF2-HMAC-SHA256 KDF, per-user DEK wrapping/unwrapping, and self-contained `.otdb-vault` backup encryption/decryption using existing `aes-gcm`, `hmac`, `sha2`, `zeroize`. |
| `backend/src/security/lock_manager.rs` | Added | `LockManager`, `UnlockedSession`, `ProfileSummary`, `LockSettingsInput`, `UnlockOutcome` | Manages `HashMap<SessionToken, UnlockedSession>` (per-user DEK + `profile_id`), backend inactivity timers, per-profile failed-attempt tracking, PIN change, and per-user wipe. |
| `backend/src/config.rs` | Modified | `AppConfig`, `from_env` | Tracks `secret_key_configured: bool` (`true` when `OTDB_SECRET_KEY` env var is set, `false` when using dev fallback). |
| `backend/src/error.rs` | Modified | `AppError::Locked`, `AppError::Unauthorized` | Maps locked/invalid-PIN/missing-session states to HTTP `423 Locked` / `401 Unauthorized` RFC-7807 JSON responses. |
| `backend/src/db/meta.rs` | Modified | `init_meta_pool`, `wipe_profile_data` | Applies `0002_app_lock.sql` migration and provides transactional per-profile wipe deleting only rows matching `profile_id` while preserving other profiles and built-in presets. |
| `backend/src/db/repo_connections.rs` | Modified | `ConnectionRepo` | Scopes queries by `profile_id` and encrypts/decrypts metadata fields (`name`, `host`, `database_name`, `username`, `sqlite_path`, `ssh_host`, `ssh_username`) with the profile's DEK vault. |
| `backend/src/db/repo_queries.rs` | Modified | `QueryWorkspaceRepo`, `clear_history` | Scopes `saved_snippets` and `query_history` by `profile_id`, encrypts/decrypts sensitive text fields with the profile's DEK vault, and adds per-profile `clear_history` (preserving `saved_snippets`). |
| `backend/src/db/repo_jobs.rs` | Modified | `JobRepo`, `clear_terminal_jobs` | Scopes `jobs` and `job_logs` by `profile_id`, encrypts/decrypts `jobs.config_json`, `jobs.error_message`, and `job_logs.message` with the profile's DEK vault, and deletes terminal jobs (`completed`, `failed`, `cancelled`) with cascading checkpoints/logs. |
| `backend/src/api/query.rs` | Modified | `clear_history` | Adds `DELETE /api/query/history` endpoint scoped to active `profile_id` (with optional `connection_id` filter). |
| `backend/src/api/jobs.rs` | Modified | `clear_jobs_history` | Adds `DELETE /api/jobs` endpoint scoped to active `profile_id` to clear terminal jobs and their logs/checkpoints. |
| `backend/src/api/lock.rs` | Added | `list_profiles`, `get_lock_status`, `create_profile`, `unlock_profile`, `lock_now`, `update_lock_settings`, `change_pin`, `forgot_wipe_profile` | REST endpoints under `/api/lock/*` for profile listing, creation, unlock, session lock, settings, PIN change, and per-profile wipe. |
| `backend/src/api/connections.rs` | Modified | `export_connections_vault`, `preview_connections_vault`, `restore_connections_vault` | Endpoints for PIN-verified `.otdb-vault` export, passphrase-verified restore preview, and connection import scoped to active `profile_id`. |
| `backend/src/api/mod.rs` | Modified | `build_router`, `require_unlocked_middleware` | Mounts `/api/lock/*`, `/api/connections/vault/*`, `DELETE /api/query/history`, and `DELETE /api/jobs` routes and injects `UnlockedSession` extension on protected `/api/*` routes. |
| `backend/src/state.rs` | Modified | `AppState` | Integrates `LockManager` into shared application state. |
| `frontend/src/types/api.ts` | Modified | `VaultProfileSummary`, `LockStatusResponse`, `LockSettingsPayload`, `ChangePinPayload`, `UnlockResponse` | TypeScript contracts for multi-profile status, settings, unlock, and wipe responses. |
| `frontend/src/lib/apiClient.ts` | Modified | `api.listProfiles`, `api.createProfile`, `api.unlockProfile`, `api.lockNow`, `api.updateLockSettings`, `api.changePin`, `api.forgotWipeProfile`, `api.clearJobsHistory`, `api.clearQueryHistory`, `request` | Uses `credentials: "include"` (`HttpOnly` session cookie), adds history-clearing methods, and dispatches a global lock event on HTTP `423` / `401`. |
| `frontend/src/hooks/useIdleLock.ts` | Added | `useIdleLock` | Monitors mouse/keyboard/scroll/touch events, `document.visibilitychange` / `focus` timestamps, and cross-tab `BroadcastChannel` activity for Stage 1 Frontend Lock. |
| `frontend/src/features/lock/LockContext.tsx` | Added | `LockProvider`, `useAppLock` | Coordinates active profile, Stage 1 (frontend) and Stage 2 (backend) lock state, session token, cross-tab lock sync, and React Query cache clearing on lock/switch/wipe. |
| `frontend/src/features/lock/LockScreenModal.tsx` | Added | `LockScreenModal` | Starter Setup Form (`username`, `PIN/passphrase` + confirm + visible defaults summary + wipe consequence notice + client-side `OTDB_SECRET_KEY` generator & copy button when unset), Profile selector, Unlock screen with remaining-attempts indicator, and "Forgot PIN / Reset Profile" typed confirmation flow. |
| `frontend/src/features/lock/LockSettingsModal.tsx` | Added | `LockSettingsModal` | Settings panel for active profile: App Lock On/Off toggle (with warning confirmation when turning off), Frontend timer, Backend timer, Max failed attempts (`10` default), Change PIN/Passphrase form, and Data & History Cleanup actions (**Clear Jobs & History**, **Clear SQL Query History**). |
| `frontend/src/features/connections/ConnectionVaultBackupModal.tsx` | Added | `ConnectionVaultBackupModal` | UI for exporting encrypted `.otdb-vault` connection backups (requires current PIN + Backup Passphrase) and restoring from `.otdb-vault` (with preview and duplicate handling). |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Modified | `ConnectionsPage` | Adds **Backup / Restore Vault** action button opening `ConnectionVaultBackupModal`. |
| `frontend/src/components/layout/AppShell.tsx` | Modified | `AppShell` | Shows active profile badge, **Lock Now**, **Switch Profile**, and **Lock Settings** triggers in the sidebar footer, plus renders `LockScreenModal` and `LockSettingsModal`. |
| `frontend/src/main.tsx` | Modified | Root app tree | Wraps `BrowserRouter` in `LockProvider`. |

---

## 3. Step-by-Step Execution Phases

### Phase 1: Cryptography, Multi-Profile Schema & Lock Manager (Backend Core)
1. Add `backend/migrations/0002_app_lock.sql` creating `vault_profiles` and adding `profile_id` columns/indexes to `connections`, `saved_snippets`, `query_history`, `jobs`, `backup_archives`, `backup_schedules`, and `audit_events`.
2. Extend `backend/src/security/crypto.rs` with pure-Rust `derive_kek_pbkdf2` (600,000 iterations of PBKDF2-HMAC-SHA256) and `wrap_dek` / `unwrap_dek` using `Aes256Gcm`.
3. Create `backend/src/security/lock_manager.rs` holding `RwLock<HashMap<String, UnlockedSession>>` (each session storing `profile_id`, `username`, `CredentialVault` from that profile's DEK, and `last_activity_at`), implementing:
   - `create_profile(username, pin, settings)` (generates unique DEK for the profile, migrates any legacy unowned plaintext rows if this is the first profile, stores wrapped DEK).
   - `unlock_profile(profile_id, pin)` (verifies PIN with progressive cooldown after 3+ failures, increments `failed_attempts` for that profile on mismatch, triggers `wipe_profile_data(profile_id)` when `failed_attempts >= max_attempts`, or unwraps that profile's DEK and issues a session token).
   - `change_pin(profile_id, current_pin, new_pin)` (verifies `current_pin`, enforces 6+ char minimum, unwraps DEK, generates new salt, re-wraps DEK).
   - `lock_session(token)` & `validate_and_touch(token)` (zeroes/evicts session DEK when `backend_timeout_secs` elapses).
   - `wipe_profile_data(profile_id)` (cancels any in-flight `JobManager` tasks owned by `profile_id`, then transactionally deletes only that `profile_id`'s rows across all user tables + clears active sessions/cached pools for that profile).

### Phase 2: Per-Profile Metadata Encryption & Axum Lock Middleware
1. Update `ConnectionRepo`, `QueryWorkspaceRepo`, and `JobRepo` to filter all queries by `profile_id` and encrypt/decrypt sensitive text columns with that profile's active `CredentialVault` (DEK), and add `clear_history` (`QueryWorkspaceRepo`) and `clear_terminal_jobs` (`JobRepo`).
2. Add `AppError::Locked` (`423 Locked`) and `AppError::Unauthorized` (`401 Unauthorized`) in `backend/src/error.rs`.
3. Create `backend/src/api/lock.rs`, add `DELETE /api/query/history` (`backend/src/api/query.rs`) and `DELETE /api/jobs` (`backend/src/api/jobs.rs`), and wire all routes + `require_unlocked_middleware` (injecting `UnlockedSession` into request extensions) in `backend/src/api/mod.rs` and `backend/src/state.rs`.

### Phase 3: Frontend Multi-Profile UI, Activity/Tab Detection & Settings Panel
1. Add multi-profile lock types to `frontend/src/types/api.ts` and lock/history-clear API methods + `credentials: "include"` (`HttpOnly` cookie) + `423`/`401` handler to `frontend/src/lib/apiClient.ts`.
2. Implement `useIdleLock.ts` tracking DOM input events (throttled to 1s), `document.visibilitychange` / `window.focus` (`Date.now() - lastActiveAt >= frontendTimeoutMs`), and cross-tab `BroadcastChannel` activity sync.
3. Implement `LockContext.tsx`, `LockScreenModal.tsx` (Starter Setup Form with client-side `OTDB_SECRET_KEY` 32-byte Base64 generator & copy button when `secret_key_configured === false`, Profile picker, Create Profile, Unlock with remaining attempts, Forgot/Wipe confirmation for selected profile), and `LockSettingsModal.tsx` (App Lock On/Off toggle with warning confirmation when turning off, Frontend timer, Backend timer, Max attempts default `10`, Change PIN/Passphrase, and Data & History Cleanup for clearing terminal jobs or SQL query history with confirmation modals).
4. Integrate active profile indicator, **Lock Now**, **Switch Profile**, and **Lock Settings** into `AppShell.tsx` and wrap the app in `LockProvider` in `main.tsx`.

### Phase 4: Encrypted Connection Backup & Restore
1. Add `encrypt_vault_export` and `decrypt_vault_export` in `backend/src/security/crypto.rs` using a versioned binary/JSON envelope (`magic/version || salt || nonce || ciphertext || gcm_tag`) keyed via PBKDF2-HMAC-SHA256 from the user-supplied Backup Passphrase.
2. Implement `export_connections_vault` (verifying active profile's current PIN/passphrase before exporting), `preview_connections_vault`, and `restore_connections_vault` (supporting Skip / Overwrite / Import as copy, scoped to active `profile_id` and re-encrypting secrets with that profile's DEK) in `backend/src/api/connections.rs` and `ConnectionRepo`.
3. Add `ConnectionVaultBackupModal.tsx` and wire it into `ConnectionsPage.tsx` and `apiClient.ts`.

---

## 4. Risk & Compatibility Analysis

- **Existing Unencrypted Rows**: Users upgrading an existing `otdb_meta.db` will have legacy rows without a `profile_id`. Creating the first profile will claim and encrypt those legacy rows atomically inside a SQLite transaction.
- **Cross-Profile Isolation**: Every repository query (`ConnectionRepo`, `QueryWorkspaceRepo`, `JobRepo`) must enforce `WHERE profile_id = ?` using the server-verified `UnlockedSession.profile_id` (never trusting a client-supplied `profile_id` header).
- **Background Tab Timer Throttling**: Browsers throttle `setTimeout` when a tab is hidden. `useIdleLock` mitigates this by storing `lastActiveAt` timestamps and evaluating `Date.now() - lastActiveAt` immediately on `visibilitychange` and `focus`.
- **In-Flight Background Jobs & Wipe Safety**: Locking a session must not abort running migration/copy jobs; `JobManager` holds its own runtime references for already-started jobs while new API requests are blocked with `423 Locked`. When a **Per-User Wipe** triggers, active jobs owned by that `profile_id` are cancelled before deleting database rows. By contrast, **Clear Jobs & History** in Settings only deletes terminal jobs (`completed`, `failed`, `cancelled`), preserving `queued`, `running`, and `paused_error` jobs, and **Clear SQL Query History** leaves `saved_snippets` intact.
- **Backend Restart When App Lock Is Off**: Even with `is_enabled = false`, `otdb_meta.db` remains encrypted at rest; a backend server restart still requires entering the profile PIN once to unwrap the DEK into memory.
- **No New External Dependencies**: PBKDF2-HMAC-SHA256 uses `hmac` and `sha2` already present in `backend/Cargo.toml`.

---

## 5. Verification Checklist

### Backend Verification
```powershell
cd backend
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### Frontend Verification
```powershell
cd frontend
npx tsc --noEmit
npm run lint
npm run build
```

### Functional & Security Verification
- Verify `OTDB_SECRET_KEY` unset warning banner appears in `LockScreenModal` (including Starter Setup Form) and `LockSettingsModal` when running without `OTDB_SECRET_KEY`, that the **"Generate `OTDB_SECRET_KEY`"** button produces a valid 32-byte Base64 key (`OTDB_SECRET_KEY=...`) accepted by `SecretMasterKey::from_raw`, and that the banner disappears once configured.
- Verify `otdb_meta.db` inspected with SQLite CLI/viewer contains no readable hostnames, usernames, SQL queries, or logs after setup.
- Verify **Per-User DEK Isolation**: Create two profiles (Profile A and Profile B); verify Profile A's connections/history are completely invisible and undecryptable from Profile B.
- Verify **Per-User Wipe Isolation**: Trigger 10 consecutive wrong PINs (or **Forgot PIN**) on Profile A; verify Profile A's connections, history, snippets, and jobs are wiped while Profile B remains completely intact.
- Verify Stage 1 Frontend Lock triggers after configured mouse/keyboard idle time and after switching/hiding the browser tab past the timeout, and syncs across open tabs.
- Verify Stage 2 Backend Lock returns `423 Locked` on `/api/connections` after backend timeout or manual **Lock Now**.
- Verify App Lock defaults to **On**, and turning it **Off** in Lock Settings displays a warning confirmation before disabling auto-lock/session lock.
- Verify Change PIN/Passphrase preserves existing connections and history for that profile.
- Verify `.otdb-vault` export requires current PIN/passphrase confirmation, produces an unreadable encrypted file (no plaintext credentials), and restores cleanly into a wiped/new profile using the Backup Passphrase.
- Verify **Clear Jobs & History** in `LockSettingsModal` removes only terminal jobs (`completed`, `failed`, `cancelled`) and their logs/checkpoints for the active profile while leaving `running`/`paused_error` jobs and other profiles untouched.
- Verify **Clear SQL Query History** in `LockSettingsModal` removes `query_history` for the active profile while preserving `saved_snippets` and other profiles' history.
