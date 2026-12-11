# Security Hardening Summary — Network Boundary, Lock Endpoints, SQLite Paths, SSH Trust

**Paired Plan:** `docs/plans/20261210_0253_security_hardening_plan.md`
**Date:** 2026-12-10

---

## 1. Change Matrix

| File | Type | Impact |
|---|---|---|
| `.env` (local, untracked) | Modified | Bound server to `127.0.0.1:8080` with `OTDB_BYPASS_STARTER_LOCK=false` |
| `.env.example` | Modified | Switched default bind to `127.0.0.1:8080`; documented `OTDB_ALLOWED_HOSTS`, `OTDB_ALLOWED_ORIGINS`, `OTDB_SQLITE_ROOT` |
| `backend/src/config.rs` | Modified | Defaulted bind to `127.0.0.1:8080`; added startup guards rejecting bypass mode or missing `OTDB_SECRET_KEY` on non-loopback binds; added `allowed_hosts`, `allowed_origins`, `sqlite_root`, and process-scoped `RecoveryCode` |
| `backend/src/main.rs` | Modified | Enabled `into_make_service_with_connect_info::<SocketAddr>()` for peer IP inspection; logged process recovery code once at startup |
| `backend/src/error.rs` | Modified | Added `Forbidden` (`403`), `RecoveryCodeRequired` (`403`, `recovery_code_required`), and `TooManyRequests` (`429`) variants |
| `backend/src/security/request_guard.rs` | Added | Implemented loopback detection (IPv4/IPv6/mapped), `Host` allowlist check, `Origin` boundary check, constant-time recovery code verification, per-IP sliding-window `UnlockRateLimiter`, and canonical `SqlitePathPolicy` |
| `backend/src/security/mod.rs` | Modified | Exported `request_guard` module |
| `backend/src/api/mod.rs` | Modified | Removed `CorsLayer::permissive()`; added `request_boundary_middleware` on `/api/*`; restricted starter-lock bypass to loopback peers only |
| `backend/src/api/lock.rs` | Modified | Gated remote `create_profile` and `forgot_wipe_profile` behind recovery code / session / loopback rules; added per-IP rate limiting to `unlock_profile`; restricted `bypass_starter_lock` status flag to loopback peers |
| `backend/src/security/lock_manager.rs` | Modified | Bounded PBKDF2 `spawn_blocking` concurrency with `Semaphore(2)`; added `CreateProfileInput.recovery_code`; extended `claim_and_encrypt_legacy_rows` to re-encrypt legacy/bypass `connections`, `query_history`, `saved_snippets`, and `jobs` atomically |
| `backend/src/state.rs` | Modified | Wired `UnlockRateLimiter`, `SqlitePathPolicy`, and `meta_pool` into `AppState`, `ConnectionRepo`, and `DriverRegistry` |
| `backend/src/security/sql_guard.rs` | Modified | Rejected `ATTACH` and `DETACH` statements at AST inspection time |
| `backend/src/db/repo_connections.rs` | Modified | Enforced `SqlitePathPolicy` on connection create/update; added `ssh_host_key_sha256` column support and `clear_ssh_host_key` reset (also auto-clearing when SSH host/port changes) |
| `backend/src/drivers/sqlite.rs` | Modified | Re-validated canonical SQLite path against `SqlitePathPolicy` at connect time |
| `backend/src/drivers/mod.rs` | Modified | Passed pinned `ssh_host_key_sha256` into `TunnelManager::open_tunnel` and persisted TOFU fingerprints on first successful connection |
| `backend/src/security/ssh_tunnel.rs` | Modified | Computed SHA-256 host key fingerprint in `check_server_key`, verified against expected fingerprint, and surfaced explicit mismatch errors |
| `backend/src/db/meta.rs` | Modified | Added idempotent `ssh_host_key_sha256 TEXT` migration on `connections` |
| `backend/src/jobs/manager.rs` | Modified | Enforced profile ownership checks on **source** connections (and migration presets) in `start_migration_for_profile`, `start_copy_for_profile`, and `resume_job_for_profile` |
| `backend/src/api/query.rs` | Modified | Scoped `preview_dml` connection lookup to the active profile via `get_resolved_for_profile` |
| `backend/src/db/repo_presets.rs` | Modified | Added profile-scoped `list_for_profile`, `get_for_profile`, `create_for_profile`, `update_for_profile`, and `delete_for_profile` enforcing `is_builtin = 1 OR profile_id = ?` |
| `backend/src/api/migrations.rs` | Modified | Switched preset endpoints and migration planning to profile-scoped `PresetRepo` methods |
| `backend/src/api/connections.rs` | Modified | Passed `clear_ssh_host_key: false` when restoring connections from `.otdb-vault` |
| `frontend/src/types/api.ts` | Modified | Added `ssh_host_key_sha256`, `clear_ssh_host_key`, and `CreateProfilePayload.recovery_code` |
| `frontend/src/lib/apiClient.ts` | Modified | Added optional `recovery_code` parameter to `forgotWipeProfile` |
| `frontend/src/features/lock/LockScreenModal.tsx` | Modified | Added recovery-code prompt on `recovery_code_required` responses for create/wipe flows and friendly `429` rate-limit feedback on unlock |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Modified | Displayed read-only pinned SSH host key fingerprint with a "Reset pinned host key" toggle |

---

## 2. Technical Breakdown

1. **Network Boundary & Startup Safety (F1, F4):**
   - `AppConfig::from_env()` now defaults `OTDB_BIND_ADDR` to `127.0.0.1:8080` and refuses to boot if `OTDB_BYPASS_STARTER_LOCK=true` or an unset `OTDB_SECRET_KEY` is combined with a non-loopback bind.
   - Removed `CorsLayer::permissive()` and mounted `request_boundary_middleware` on `/api/*` to validate `Host` against `OTDB_ALLOWED_HOSTS` (preventing DNS rebinding) and enforce same-origin or `OTDB_ALLOWED_ORIGINS` on `POST`/`PUT`/`PATCH`/`DELETE` requests.
   - `require_unlocked_middleware` and `get_lock_status` only honor `bypass_starter_lock` for loopback peers.
2. **Lock Endpoint & CPU Protection (F2, F3a, F6):**
   - Remote `POST /api/lock/forgot-wipe` and extra `POST /api/lock/profiles` require the process-scoped `RecoveryCode` logged at startup (or an active unlocked session for extra profiles); loopback peers remain frictionless.
   - `POST /api/lock/unlock` enforces an in-memory per-IP sliding window (`10` attempts / `5` minutes → `429`), while `LockManager` bounds PBKDF2 `spawn_blocking` workers to `2` concurrent derivations via `Semaphore(2)`.
   - First-profile creation now re-encrypts legacy and `bypass-local` rows in `connections`, `query_history`, `saved_snippets`, and `jobs` within the same transaction.
3. **SQLite Path & ATTACH Guard (F3b):**
   - `SqlitePathPolicy::validate()` canonicalizes paths (handling non-existent leaves and `..` traversal, rejecting `file:` URIs and NUL bytes), always blocks `OTDB_DATA_DIR`, and optionally restricts paths to `OTDB_SQLITE_ROOT`. Enforced on create/update and re-checked in `SqliteDriver::connect`.
   - `sql_guard::inspect_sql_statements` rejects `ATTACH` and `DETACH` statements.
4. **Cross-Profile Isolation (F7):**
   - `JobManager` now validates both source and target connections (plus custom presets) against the caller's `profile_id` on job start and resume/retry.
   - `preview_dml` and all `/api/presets` routes enforce profile scoping.
5. **SSH Host-Key Pinning (F5):**
   - Added `connections.ssh_host_key_sha256` with TOFU pinning on first successful tunnel open, mismatch abort with old/new fingerprints, automatic reset when SSH host/port changes, and manual reset in `ConnectionFormModal`.

---

## 3. Verification & Quality Checks

- **Backend formatting (`cargo fmt --check`):** Passed.
- **Backend tests (`cargo test`):** **24 passed, 0 failed** (including 8 new unit tests covering Host/Origin allowlists, loopback IPv4/IPv6/mapped detection, constant-time recovery code checks, per-IP rate limiting, SQLite path policy, `ATTACH`/`DETACH` rejection, and preset profile isolation).
- **Backend clippy (`cargo clippy --all-targets -- -D warnings`):** **0 warnings/errors in all modified and newly added files** (14 pre-existing lints remain in untouched `repo_jobs.rs`, `copy/cloner.rs`, and `migration/worker.rs`).
- **Frontend (`npm run typecheck`, `npm run lint`, `npm run build`):** Passed with **0 errors** (1 pre-existing hook warning in untouched `SameEngineCloneWizard.tsx`; production bundle built cleanly).
