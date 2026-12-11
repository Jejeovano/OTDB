# OTDB Milestone 4 Summary (Phases 6–7)

> **Paired Plan:** `docs/plans/20261211_1522_otdb_milestone4_plan.md`  
> **Status:** Complete & Verified (Backend `cargo fmt` + `cargo test` `28/28`, Frontend `typecheck` + `eslint` + `vite build`)

## 1. Change Matrix Table (Excluding Test Files)

| File Path | Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/Cargo.toml` | Modified | Added `blake3`, `flate2`, `tar`, `tokio-cron-scheduler`, and `reqwest` (`rustls-tls`) |
| `backend/src/core/value.rs` | Modified | Added `CanonicalValue::write_canonical_hash_bytes` with decimal normalization, sorted JSON keys, `-0.0` normalization, and UTC microsecond timestamps |
| `backend/src/extensions/mod.rs` | Added | Defined Apache 2.0 Open-Core traits (`RowInterceptor`, `AuthProvider`, `PolicyHook`, `AuditSink`) and `ExtensionRegistry` persisting `audit_events` |
| `backend/src/migration/recheck.rs` | Added | Implemented `RecheckVerifier` for Level-1 (`COUNT(*)`) and Level-2 (chunked BLAKE3 checksums + binary-search chunk bisection for mismatched PKs) |
| `backend/src/migration/mod.rs` | Modified | Exported `recheck` module |
| `backend/src/db/repo_jobs.rs` | Modified | Added `JobRepo::update_checkpoint_verification` for persisting per-table recheck results |
| `backend/src/db/repo_backups.rs` | Added | Implemented `BackupRepo` for profile-scoped `backup_schedules` and `backup_archives` with encrypted webhook secrets |
| `backend/src/db/mod.rs` | Modified | Exported `repo_backups` |
| `backend/src/backup/mod.rs` | Added | Exported `archive`, `restore`, and `scheduler` modules |
| `backend/src/backup/archive.rs` | Added | Implemented `ArchiveWriter` for `.otdb.tar.gz` and `.sql.gz` backups with `manifest.json` and SHA-256 digests |
| `backend/src/backup/restore.rs` | Added | Implemented `SafeRestoreWorker` with tar path-traversal/symlink/size-limit validation, SHA-256 verification, and `is_read_only` (`403`) enforcement |
| `backend/src/backup/scheduler.rs` | Added | Implemented `CronBackupService` (`tokio-cron-scheduler`), `keep_last_n` retention pruning, and HMAC-SHA256 webhook dispatch |
| `backend/src/jobs/manager.rs` | Modified | Wired `JobType::Recheck`, `JobType::Backup`, `JobType::Restore`, and `start_job_internal` |
| `backend/src/state.rs` | Modified | Added `backups`, `extensions`, and `cron_backups` to `AppState` |
| `backend/src/main.rs` | Modified | Registered `backup` and `extensions` modules and started `CronBackupService` on boot |
| `backend/src/api/jobs.rs` | Modified | Added `Recheck`, `Backup`, and `Restore` variants to `StartJobRequest` |
| `backend/src/api/backups.rs` | Added | Implemented `/api/schedules/*` and `/api/backups/*` endpoints including multipart archive upload and streaming download |
| `backend/src/api/mod.rs` | Modified | Mounted backup and schedule routes inside `protected_api` |
| `frontend/src/types/api.ts` | Modified | Added `RecheckReport`, `BackupManifest`, `BackupArchiveRecord`, and `BackupScheduleRecord` types |
| `frontend/src/lib/apiClient.ts` | Modified | Added typed API client methods for recheck, backups, schedules, manifest inspection, and archive upload |
| `frontend/src/features/backups/BackupPage.tsx` | Added | Built On-Demand Backup, Cron Schedule & Retention manager, and Archive Inventory UI |
| `frontend/src/features/backups/RestorePage.tsx` | Added | Built archive upload, Pre-Flight Manifest Inspector, Read-Only target guard, and Restore trigger UI |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modified | Added `Recheck L1 (Count)` / `Recheck L2 (BLAKE3)` triggers and Level-2 mismatched-PK report viewer |
| `frontend/src/main.tsx` | Modified | Wired `/backup` (`BackupPage`) and `/restore` (`RestorePage`) routes |
| `Dockerfile` | Added | 3-stage Docker build (`node:22-alpine` $\rightarrow$ `rust:1.85-bookworm` $\rightarrow$ `debian:bookworm-slim` non-root `otdb` user) |
| `docker-compose.yml` | Added | Compose configuration exposing `8080:8080`, `otdb_data:/data`, and `host.docker.internal:host-gateway` |

## 2. Verification & Quality Checks
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`: **Passed**
- `cargo test --manifest-path backend/Cargo.toml -- --nocapture`: **Passed (`28 passed; 0 failed`)**
- `npm --prefix frontend run typecheck`: **Passed**
- `npm --prefix frontend run lint`: **Passed (`0 errors`, 1 pre-existing warning in `SameEngineCloneWizard.tsx`)**
- `npm --prefix frontend run build`: **Passed (`vite build` succeeded)**
- `docker compose build` & `npx --prefix .agents/playwright playwright test`: Scaffolded (`Dockerfile`, `docker-compose.yml`, `.agents/playwright/*`); not executed in this local run.
