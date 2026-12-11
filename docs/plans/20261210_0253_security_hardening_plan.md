# Security Hardening Plan — Network Boundary, Lock Endpoints, SQLite Paths, SSH Trust

> **Mode:** PLANNING — awaiting approval. No code has been modified.
> **Source:** security review of 2026-12-10 (findings F1–F8) + live inspection of `backend/data/otdb_meta.db`.

## 0. Current State Evidence (`backend/data/otdb_meta.db`, read-only inspection)

| Item | Value | Security meaning |
|---|---|---|
| `vault_profiles` | **0 rows** | Combined with `.env` → `OTDB_BYPASS_STARTER_LOCK=true` + `OTDB_BIND_ADDR=0.0.0.0:8080`, **F1 is LIVE**: every `/api/*` protected route is served with a bypass session to any LAN host or any web page (permissive CORS). |
| `connections` | 2 rows (MySQL), `profile_id = NULL`, `ssl_mode = disable` | `name/host/username` stored **plaintext**; passwords encrypted with the global `OTDB_SECRET_KEY` vault. Traffic to these hosts is unencrypted. |
| `query_history` | 109 rows, `profile_id = NULL`, **109 plaintext `sql_text`** | Not re-encrypted by `claim_and_encrypt_legacy_rows` (only `connections` are re-encrypted). |
| `jobs` | 2 rows, `profile_id = NULL`, **plaintext `config_json`** | Same gap as above. |
| `mapping_presets` | 4 built-in only | No custom presets to migrate. |

**Bypass-mode exfiltration chain confirmed in source:** the bypass session uses the global vault (`api/mod.rs` → `LockManager::bypass_session`). Copy/migration workers resolve the **source** connection with the unscoped `ConnectionRepo::get_resolved` (`copy/cloner.rs`, `migration/worker.rs`), and `JobManager::start_*_for_profile` checks only the **target**. A remote caller can therefore start a copy job with a legacy connection as the source and their own connection as the target, and the worker can decrypt the legacy password with the global vault.

---

## 1. Goal & Acceptance Criteria (DoD)

1. **Network boundary (F1, F4)**
   - Default bind is `127.0.0.1:8080`.
   - `CorsLayer::permissive()` is removed.
   - Every `/api/*` request passes a **Host allowlist** check (blocks DNS rebinding).
   - Every unsafe-method request (`POST/PUT/PATCH/DELETE`) that carries an `Origin` header must match the request host or `OTDB_ALLOWED_ORIGINS`; otherwise → `403`.
   - Bypass mode refuses to start unless the bind address is loopback, and is granted only to loopback peers.
   - The server refuses to start on a non-loopback bind when `OTDB_SECRET_KEY` is unset.
2. **Lock endpoints (F2, F3a)**
   - `POST /api/lock/forgot-wipe` and `POST /api/lock/profiles` succeed only when one of these holds:
     - (a) the peer is loopback;
     - (b) a valid `recovery_code` is supplied (random, generated per process start, printed to the server console);
     - (c) profile creation only: zero profiles exist, or the caller holds a valid unlocked session.
   - `POST /api/lock/unlock` is rate-limited per peer IP (default 10 attempts / 5 min → `429`).
   - PBKDF2 derivations run on `spawn_blocking` behind a global semaphore (max 2 concurrent).
3. **SQLite path & file-write guard (F3b)**
   - `sqlite_path` is canonicalized on create/update **and** at connect time.
   - Paths inside `OTDB_DATA_DIR` (the metadata DB) are always rejected.
   - When `OTDB_SQLITE_ROOT` is set, paths outside it are rejected.
   - `ATTACH` / `DETACH` statements are rejected by `sql_guard`.
4. **Cross-profile scoping (F7)**
   - Job start/resume/retry validate **source and target** ownership.
   - `preview_dml` uses the profile-scoped lookup.
   - Mapping presets are scoped to (built-in OR own profile) for list/get/update/delete.
5. **Legacy data (state evidence)**
   - When the first profile is created, legacy `query_history`, `saved_snippets` and `jobs` sensitive columns are re-encrypted with the new profile DEK, alongside `connections`.
6. **SSH trust (F5)**
   - SSH host keys are pinned trust-on-first-use (SHA-256 fingerprint stored per connection).
   - A mismatch aborts with a clear error.
   - The connection form shows the pinned fingerprint and offers "Reset pinned host key".
7. **Errors:** new `AppError::Forbidden` (403, `forbidden` / `recovery_code_required`) and `AppError::TooManyRequests` (429) variants.
8. **Docs:** `.env.example` documents the new variables and safe defaults.

**Out of scope:**
- TLS termination / HTTPS.
- Multi-user RBAC.
- Docker packaging.
- Redacting driver error messages (F8).
- Raising `MIN_PIN_LEN`.
- Absolute session lifetime.
- Changing the existing max-attempts self-wipe semantics (see Decision D2).

---

## 2. Decisions Requiring Approval

| # | Decision | Recommended default |
|---|---|---|
| D1 | How remote (non-loopback) users authorize **Forgot-PIN wipe** / **extra profile creation** | **Recovery code** printed to the server console at startup (works for LAN/Docker setups); loopback peers need no code |
| D2 | Should failed unlocks from **non-loopback** peers still trigger the max-attempts wipe? | **Keep current wipe semantics** + per-IP rate limit (preserves the anti-theft design; the network fixes in F1/F4 already remove the drive-by vector) |
| D3 | Behavior when `OTDB_SQLITE_ROOT` is unset | **Allow any path except inside `OTDB_DATA_DIR`** (backward compatible); set the root to lock down further |
| D4 | Include SSH TOFU pinning (adds a `connections.ssh_host_key_sha256` column + small UI) in this change | **Yes** |
| D5 | Edit the local (uncommitted) `.env`: `OTDB_BIND_ADDR=127.0.0.1:8080`, `OTDB_BYPASS_STARTER_LOCK=false` | **Yes** — do this first, before any code |

No new external dependencies: everything uses existing crates (`tokio::sync::Semaphore`, `tokio::task::spawn_blocking`, `std::net`, `russh_keys::ssh_key` fingerprint API, `rand`, `hex`).

---

## 3. File & Component Matrix (test files excluded)

| File | Change | Targets |
|---|---|---|
| `.env` (local, untracked) | Edit | `OTDB_BIND_ADDR`, `OTDB_BYPASS_STARTER_LOCK` (D5) |
| `.env.example` | Edit | Safe bind default; document `OTDB_ALLOWED_HOSTS`, `OTDB_ALLOWED_ORIGINS`, `OTDB_SQLITE_ROOT` |
| `backend/src/config.rs` | Edit | `AppConfig`: `allowed_hosts`, `allowed_origins`, `sqlite_root`, `recovery_code`; `from_env()` defaults bind to `127.0.0.1:8080`; startup guards (bypass ⇒ loopback bind; non-loopback ⇒ secret key required) |
| `backend/src/main.rs` | Edit | `into_make_service_with_connect_info::<SocketAddr>()`; log the recovery code once at startup |
| `backend/src/error.rs` | Edit | Add `Forbidden(String)` → 403, `TooManyRequests(String)` → 429, `RecoveryCodeRequired` → 403 `recovery_code_required` |
| `backend/src/security/request_guard.rs` | **Add** | `is_loopback_peer()`, `host_allowed()`, `origin_allowed()`, `UnlockRateLimiter` (in-memory, per-IP sliding window), `verify_recovery_code()` (constant-time) |
| `backend/src/security/mod.rs` | Edit | Register `request_guard` |
| `backend/src/api/mod.rs` | Edit | Remove `CorsLayer::permissive()`; add `request_boundary_middleware` (Host + Origin) to the `/api` router; `require_unlocked_middleware` grants bypass only to loopback peers |
| `backend/src/api/lock.rs` | Edit | `create_profile`, `forgot_wipe_profile`: `ConnectInfo` + gate per D1; `unlock_profile`: rate limiter; request structs gain optional `recovery_code` |
| `backend/src/security/lock_manager.rs` | Edit | PBKDF2 calls in `create_profile`, `unlock_profile`, `verify_pin_for_profile`, `change_pin` → `spawn_blocking` + `Semaphore`; `claim_and_encrypt_legacy_rows` re-encrypts `query_history`, `saved_snippets`, `jobs` |
| `backend/src/state.rs` | Edit | Hold the `UnlockRateLimiter`; pass the SQLite path policy and meta pool into `ConnectionRepo` / `DriverRegistry` |
| `backend/src/security/sql_guard.rs` | Edit | `classify_statement`: `AttachDatabase` / `DetachDatabase` → reject (`Validation` error from `inspect_sql_statements`) |
| `backend/src/db/repo_connections.rs` | Edit | `validate_connection_fields` → enforce the SQLite path policy; new column `ssh_host_key_sha256` in rows/public/resolved structs; `clear_ssh_host_key` flag on update; `save_ssh_host_key()` |
| `backend/src/drivers/sqlite.rs` | Edit | `SqliteDriver::connect`: re-validate the canonical path before opening (protects pre-existing rows) |
| `backend/src/drivers/mod.rs` | Edit | `DriverRegistry::new` takes the path policy + meta pool; `connect` passes the pinned fingerprint to the tunnel and persists it on first use |
| `backend/src/security/ssh_tunnel.rs` | Edit | `OtdbSshClientHandler` holds the expected fingerprint; `check_server_key` compares SHA-256; `open_tunnel` returns the observed fingerprint |
| `backend/src/db/meta.rs` | Edit | Idempotent `ALTER TABLE connections ADD COLUMN ssh_host_key_sha256 TEXT` (same pattern as `ensure_profile_id_columns`) |
| `backend/src/jobs/manager.rs` | Edit | `start_migration_for_profile`, `start_copy_for_profile`, `resume_job_for_profile`: `get_resolved_for_profile` for the **source** connection too |
| `backend/src/api/query.rs` | Edit | `preview_dml`: take `Extension<UnlockedSession>`, use `get_resolved_for_profile` |
| `backend/src/db/repo_presets.rs` | Edit | `list/get/update/delete` scoped to `is_builtin = 1 OR profile_id = ?`; `create` stamps `profile_id` |
| `backend/src/api/migrations.rs` | Edit | Pass `session.profile_id` to preset repo calls |
| `frontend/src/lib/apiClient.ts` | Edit | `createProfile` / `forgotWipeProfile` accept optional `recovery_code` |
| `frontend/src/types/api.ts` | Edit | `CreateProfilePayload.recovery_code?`; connection types gain `ssh_host_key_sha256?`, `clear_ssh_host_key?` |
| `frontend/src/features/lock/LockScreenModal.tsx` | Edit | On `ApiError.code === "recovery_code_required"`, reveal a "Recovery code (shown in server console)" field and resubmit; friendly `429` cooldown message |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Edit | Read-only pinned fingerprint + "Reset pinned host key" toggle in the SSH section |

---

## 4. Execution Phases

**Phase 0 — Immediate config (no code)**
- Apply D5 to `.env` and restart the backend.
- Verify that `/api/lock/status` now reports `needs_setup: true`.

**Phase 1 — Network boundary (F1, F4)**
- `config.rs` defaults + startup guards; `main.rs` ConnectInfo.
- `request_guard.rs` Host/Origin helpers; `api/mod.rs` middleware + CORS removal.
- Default allowed hosts: `localhost`, `127.0.0.1`, `[::1]`, plus the bind IP when it is specific, plus `OTDB_ALLOWED_HOSTS`.
- Default allowed origins: same-host, plus `http://localhost:5173` and `http://127.0.0.1:5173` (the Vite dev proxy keeps the browser `Origin`), plus `OTDB_ALLOWED_ORIGINS`.

**Phase 2 — Lock endpoint hardening (F2, F3a, F6)**
- `error.rs` variants; recovery code; gates in `lock.rs`.
- Rate limiter; `spawn_blocking` + semaphore in `lock_manager.rs`.
- Legacy re-encryption extension in `claim_and_encrypt_legacy_rows`.

**Phase 3 — SQLite path & ATTACH guard (F3b)**
- Path policy in the repo (create/update) and the driver (connect).
- `sql_guard` rejection of ATTACH/DETACH.

**Phase 4 — Cross-profile scoping (F7)**
- Job source ownership, `preview_dml`, preset scoping.

**Phase 5 — SSH TOFU (F5, if D4 = yes)**
- Meta column migration; tunnel handler fingerprint check; registry persistence; repo/API fields.

**Phase 6 — Frontend**
- `apiClient.ts`, `types/api.ts`, `LockScreenModal.tsx`, `ConnectionFormModal.tsx`.

**Phase 7 — Verification & docs**
- Run the checklist below.
- Update `.env.example`, `.agents/memory.md`, `.agents/documentation.md`, `.agents/flow.md`.
- Write `docs/plans/20261210_0253_security_hardening_summary.md`.

---

## 5. Risk & Compatibility Analysis

| Risk | Mitigation |
|---|---|
| LAN users who relied on `0.0.0.0` lose access after the bind default changes | Explicit opt-in: set `OTDB_BIND_ADDR=0.0.0.0:8080` and add the LAN host to `OTDB_ALLOWED_HOSTS`; documented in `.env.example` |
| Host allowlist breaks access through a reverse proxy or custom hostname | `OTDB_ALLOWED_HOSTS` env; the rejection error names the offending host |
| Vite dev (`:5173`) blocked by the Origin check | Dev origins in the default allowlist; the proxy already makes the API same-origin from the browser's view |
| Docker / port-forwarded peers never look like loopback | Recovery code path (D1) |
| Startup now fails for existing configs (bypass on a non-loopback bind) | Clear `AppError::Config` message stating which variable to change |
| `spawn_blocking` semaphore adds latency under concurrent unlocks | Bounded at 2 concurrent; unlock is a rare, human-paced action |
| SQLite connections already pointing inside `data/` stop working | Intended; the error explains the policy. The current DB has **no** SQLite connections |
| Legacy re-encryption fails halfway | Runs inside the existing `create_profile` transaction → atomic rollback |
| SSH host key legitimately rotated | "Reset pinned host key" toggle; the mismatch error shows old and new fingerprints |
| Preset scoping hides presets created in bypass mode (`profile_id='bypass-local'`) | Built-ins unaffected; the DB currently has only built-ins |

---

## 6. Verification Checklist

**Backend** (in `backend/`):
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- New inline unit tests:
  - Host/Origin allow/deny matrix
  - Loopback detection (IPv4/IPv6/mapped)
  - Rate-limiter window
  - Recovery-code constant-time compare
  - SQLite path policy (data-dir rejection, root enforcement, `..` traversal, symlink canonicalization)
  - `sql_guard` ATTACH/DETACH rejection
  - Preset scoping SQL

**Frontend** (in `frontend/`):
- `npm run typecheck`
- `npm run lint`
- `npm run build`

**Manual / E2E** (loopback only, dummy data):
1. With `.env` fixed: `GET /api/connections` without a cookie → `423 vault_locked`.
2. `curl -X POST -H "Origin: http://evil.example" .../api/lock/unlock` → `403`.
3. `curl -H "Host: attacker.example" .../api/health` → `403`.
4. Forgot-wipe from a non-loopback peer without a code → `403 recovery_code_required`; with the console code → succeeds.
5. 11 rapid wrong unlocks from one IP → `429` on the 11th.
6. Create a SQLite connection with path `data/otdb_meta.db` → `400`. `ATTACH DATABASE 'x.db' AS x` on a writable SQLite connection → `400`.
7. Copy job whose source is another profile's connection → `404`.
8. SSH connection: first test pins the fingerprint; a changed key → mismatch error; reset → re-pins.
9. Create the first profile → re-inspect `otdb_meta.db`: legacy `connections`, `query_history` and `jobs` fields all start with `enc:v1:`.
