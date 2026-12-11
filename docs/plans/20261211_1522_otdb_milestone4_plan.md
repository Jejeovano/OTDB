# OTDB Milestone 4 Implementation Plan (Phases 6–7)

> **Status:** Approved (Single-Agent Execution)  
> **Scope:** Post-Migration Data Recheck (Level 1 & Level 2 BLAKE3), Backup & Restore (`.sql.gz` & `.otdb.tar.gz`), `tokio-cron-scheduler` Retention & Webhooks, Open-Core Extension Traits, `Dockerfile` + `docker-compose.yml`, and Playwright E2E Verification.

## 1. Goal & Acceptance Criteria (DoD)
- **DoD-1 (Level-1 & Level-2 Data Recheck):** Exact `COUNT(*)` comparison (Level 1) and streaming keyset-chunked canonical BLAKE3 checksums (Level 2) with chunk bisection to pinpoint mismatched PKs and column diffs.
- **DoD-2 (Backup, Scheduled Retention & Restore):** `.sql.gz` & `.otdb.tar.gz` (`manifest.json`, `schema.sql`, `post_data.sql`, table data chunks, SHA-256) in `full`, `schema_only`, and `data_only` modes; `tokio-cron-scheduler` with `keep_last_n` pruning and HMAC-SHA256 webhooks; `SafeRestoreWorker` with path-traversal/size-limit validation, `manifest.json` inspection, and `is_read_only` (`403`) enforcement.
- **DoD-3 (Open-Core Extension Traits):** `RowInterceptor`, `AuthProvider`, `PolicyHook`, `AuditSink` in `backend/src/extensions/mod.rs` with `CommunityExtensionBundle` persisting to `audit_events`.
- **DoD-4 (Container Packaging & E2E):** Multi-stage `Dockerfile` + `docker-compose.yml` (`8080:8080`, `/data`, `host.docker.internal:host-gateway`) and Playwright E2E suite.

## 2. Approved External Dependencies
- `backend/Cargo.toml`: `blake3 = "1.5"`, `flate2 = "1.0"`, `tar = "0.4"`, `tokio-cron-scheduler = "0.13"`, `reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }`.
- `.agents/playwright/package.json`: `@playwright/test = "^1.50.0"`.

## 3. File & Component Matrix (Excluding Test Files)
- **Backend:** `backend/Cargo.toml`, `backend/src/core/value.rs`, `backend/src/extensions/mod.rs`, `backend/src/migration/recheck.rs`, `backend/src/migration/mod.rs`, `backend/src/db/repo_backups.rs`, `backend/src/db/mod.rs`, `backend/src/backup/mod.rs`, `backend/src/backup/archive.rs`, `backend/src/backup/restore.rs`, `backend/src/backup/scheduler.rs`, `backend/src/jobs/manager.rs`, `backend/src/state.rs`, `backend/src/main.rs`, `backend/src/api/backups.rs`, `backend/src/api/mod.rs`.
- **Frontend & Infra:** `frontend/src/types/api.ts`, `frontend/src/lib/apiClient.ts`, `frontend/src/features/backups/BackupPage.tsx`, `frontend/src/features/backups/RestorePage.tsx`, `frontend/src/features/jobs/JobsHistoryPage.tsx`, `frontend/src/main.tsx`, `Dockerfile`, `docker-compose.yml`.

## 4. Verification Checklist
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path backend/Cargo.toml -- --nocapture`
- `npm --prefix frontend run typecheck`, `npm --prefix frontend run lint`, `npm --prefix frontend run build`
- `docker compose build` & `docker compose up -d` (`GET http://localhost:8080/api/health`)
- `npx --prefix .agents/playwright playwright test`
