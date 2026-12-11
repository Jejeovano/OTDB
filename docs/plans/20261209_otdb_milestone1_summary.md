# OTDB — Milestone 1 Implementation Summary

> **Scope:** Milestone 1 (Phases 0–2) — Monorepo Foundation, `otdb_meta.db` Metadata Store, AES-256-GCM Credential Vault, `russh` SSH Tunneling, `is_read_only` Guard, Multi-Engine Drivers & Schema Introspector, and Connections / Object Explorer UI.

---

## 1. Change Matrix Table (Excluding Test Files)

| File Path | Change | Impact Analysis |
| :--- | :--- | :--- |
| `.gitignore` | Added | Excludes `/.agents`, `/test`, `/.codegraph`, `/.github`, build outputs, `.env`, and local SQLite files |
| `.env.example` | Added | Masked configuration template (`OTDB_SECRET_KEY=***`, `OTDB_DATA_DIR`, `OTDB_BIND_ADDR`) |
| `LICENSE` | Added | Apache 2.0 open-core license |
| `backend/Cargo.toml` | Added | Rust workspace manifest with Axum 0.8, SQLx 0.8, `russh` 0.49, `aes-gcm`, and `tokio-postgres` |
| `backend/migrations/0001_otdb_meta.sql` | Added | 10-table SQLite WAL metadata schema (`connections`, `jobs`, `job_checkpoints`, `backup_schedules`, plus SSH/TLS, presets, logs, snippets, history, backups, audit) |
| `backend/src/config.rs` | Added | `AppConfig` & `SecretMasterKey` 32-byte key parser/validator |
| `backend/src/error.rs` | Added | RFC-7807 `AppError` JSON responder (`403` Read-Only, `400` Validation, `404`, `502` Driver/SSH) |
| `backend/src/state.rs` | Added | Shared `AppState` holding SQLite pool, `CredentialVault`, `ConnectionRepo`, and `DriverRegistry` |
| `backend/src/security/crypto.rs` | Added | `CredentialVault` AES-256-GCM encryption/decryption with 96-bit random nonces and `Zeroizing` |
| `backend/src/security/ssh_tunnel.rs` | Added | `TunnelManager` (`russh`) local TCP loopback port-forwarder with `Drop`-safe lifecycle |
| `backend/src/security/readonly.rs` | Added | `enforce_writable_connection()` and engine-level read-only session init SQL |
| `backend/src/db/meta.rs` | Added | `init_meta_pool()` WAL bootstrap and startup crash recovery for orphaned `running` jobs |
| `backend/src/db/repo_connections.rs` | Added | Encrypted connection CRUD preserving existing secrets on partial updates |
| `backend/src/core/schema.rs` | Added | `EngineKind`, `NormalizedSchema`, `SchemaNamespace`, `NormalizedTable`, `NormalizedColumn`, keys, indexes, sequences |
| `backend/src/core/identifiers.rs` | Added | Dialect-aware `quote_ident()` and `quote_qualified()` helpers |
| `backend/src/drivers/mod.rs` | Added | `DatabaseDriver` trait and `DriverRegistry::connect()` (wiring SSH tunnels transparently) |
| `backend/src/drivers/postgres.rs` | Added | `PostgresDriver` with SSL/TLS, `SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY`, and `pg_catalog` introspector |
| `backend/src/drivers/mysql.rs` | Added | `MySqlMariaDriver` with SSL/TLS, `transaction_read_only = 1`, and `INFORMATION_SCHEMA` introspector |
| `backend/src/drivers/sqlite.rs` | Added | `SqliteDriver` with `read_only` open mode and `sqlite_master` / `PRAGMA` introspector |
| `backend/src/api/mod.rs` | Added | Axum 0.8 `/api` router + SPA static fallback |
| `backend/src/api/health.rs` | Added | `GET /api/health` endpoint |
| `backend/src/api/connections.rs` | Added | `GET/POST/PUT/DELETE /api/connections`, `POST /api/connections/{id}/test`, `GET /api/connections/{id}/schema` |
| `backend/src/main.rs` | Added | Server entrypoint with tracing, metadata initialization, and graceful shutdown |
| `frontend/package.json` | Added | React 19, Vite 7, Tailwind CSS v4, TanStack Query, React Router, Lucide Icons |
| `frontend/tsconfig.json` | Added | Strict TypeScript configuration (`strict: true`, `noUncheckedIndexedAccess: true`) |
| `frontend/vite.config.ts` | Added | Vite dev proxy (`/api -> 127.0.0.1:8080`) and Tailwind plugin |
| `frontend/eslint.config.js` | Added | ESLint 9 flat config with `typescript-eslint` and `react-hooks` |
| `frontend/index.html` | Added | Dark-themed SPA root document |
| `frontend/src/index.css` | Added | Tailwind v4 theme and monospace typography |
| `frontend/src/types/api.ts` | Added | TypeScript contracts mirroring `ConnectionPublic`, `NormalizedSchema`, and `ApiProblem` |
| `frontend/src/lib/apiClient.ts` | Added | Typed REST client for health, connections CRUD, test, and schema introspection |
| `frontend/src/components/layout/AppShell.tsx` | Added | Primary 5-section navigation rail (`Connections`, `SQL Query`, `Migrate & Copy`, `Backup & Restore`, `Jobs & History`) |
| `frontend/src/features/connections/ConnectionsPage.tsx` | Added | Connection list, test/edit/delete actions, Read-Only/SSH/SSL badges, and Object Explorer split view |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Added | Multi-tab modal (General, SSL/TLS, SSH Tunnel, Read-Only lock) with partial-update secret preservation |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Added | Searchable schema tree (namespaces, tables, columns, PKs, FKs, indexes, sequences) |
| `frontend/src/main.tsx` | Added | React Router + TanStack Query entrypoint with Milestone 2–4 placeholders |

---

## 2. Technical Breakdown
- **Metadata & Secrets:** `init_meta_pool()` configures `otdb_meta.db` in SQLite WAL mode with `foreign_keys = ON` and automatically transitions any orphaned `'running'` jobs from an abrupt process exit into `'paused_error'`. `CredentialVault` encrypts passwords, SSL client keys, SSH passwords, SSH private keys, and SSH passphrases using AES-256-GCM with fresh 96-bit random nonces.
- **Transparent SSH & SSL:** `DriverRegistry::connect()` opens an ephemeral `russh` local TCP loopback tunnel when `ssh_enabled` is true, keeps the `SshTunnelHandle` alive inside `ConnectedDriver`, and drops it automatically when the driver handle goes out of scope.
- **Read-Only Enforcement:** `is_read_only = true` is enforced both by `enforce_writable_connection()` and at the database session level (`SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY` on PostgreSQL, `SET SESSION transaction_read_only = 1` on MySQL/MariaDB, and `SqliteConnectOptions::read_only(true)` on SQLite).

---

## 3. Verification & Quality Checks
- **Frontend Typecheck (`npm --prefix frontend run typecheck`):** Passed (`tsc --noEmit`, exit code `0`).
- **Frontend Linter (`npm --prefix frontend run lint`):** Passed (`eslint src`, exit code `0`).
- **Frontend Production Build (`npm --prefix frontend run build`):** Passed (`vite build`, 1,642 modules transformed, exit code `0`).
- **Backend Rust Build & Clippy (`cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`):** Passed with zero warnings (exit code `0`).
- **Backend Rust Unit Tests (`cargo test --manifest-path backend/Cargo.toml`):** Passed (`1 passed; 0 failed` — `security::crypto::tests::roundtrip_and_tamper_detection`).
