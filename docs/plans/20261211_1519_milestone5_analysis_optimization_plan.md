# Milestone 5 (Phase 8): Database Analysis, Optimization, Redundancy Check & Maintenance

> **Status:** Approved — Executing Directly
> **Parent Plan:** `docs/plans/20261209_otdb_full_platform_plan.md`

---

## 1. Goal & Acceptance Criteria (Definition of Done)
- **Health, Storage & Bloat Telemetry (`/analyze`):** Run on-demand database health scans across PostgreSQL, MySQL/MariaDB, and SQLite; compute a `0–100` Health Score, per-table data vs. index size breakdown, dead-tuple/fragmentation metrics (`pg_stat_user_tables`, MySQL `DATA_FREE`, SQLite `freelist_count`), and stale-statistics alerts, gracefully degrading when optional extensions (`pg_stat_statements`, `performance_schema`) are unavailable. Persist historical snapshots in `analysis_reports`.
- **Index, Schema & Data Redundancy (`/redundancy`):** Detect exact duplicate indexes, redundant prefix-covered indexes, unused/never-scanned indexes, unindexed foreign key columns, keyless tables, and optional sampled duplicate-row / candidate-key checks.
- **Execution Plan & Safe Maintenance (`/optimize`):** Multi-dialect `EXPLAIN` / `EXPLAIN ANALYZE` analyzer (with `403` read-only enforcement and `BEGIN ... ROLLBACK` + `409 ConfirmationRequired` safety for mutating DML) rendering a normalized plan-node tree with sequential-scan and sort warnings, plus reviewable dialect-specific remediation SQL (`CREATE INDEX CONCURRENTLY`, `DROP INDEX`, `ANALYZE`, `VACUUM`, `OPTIMIZE TABLE`, `PRAGMA optimize`) gated by `403` read-only and `409 ConfirmationRequired` lock-impact checks.
- **Out of Scope:** Live background continuous query-profiling daemons, automatic unconfirmed DDL execution, and Milestone 4 backup/restore routes (`/backup`, `/restore` remain untouched).
- **Dependencies:** Zero new external Rust crates or npm packages required.

---

## 2. File & Component Matrix (Excluding Test Files)

### Backend (`backend/`)
| File Path | Action | Targeted Structs, Traits & Functions |
| :--- | :--- | :--- |
| `migrations/0003_analysis_reports.sql` | Add | `analysis_reports` table (`id`, `profile_id`, `connection_id`, `database_name`, `health_score`, `summary_json`, `findings_json`, `created_at`) and indexes |
| `src/db/meta.rs` | Edit | Execute `0003_analysis_reports.sql` in `init_meta_pool()` and include `analysis_reports` in `ensure_profile_id_columns()` |
| `src/db/mod.rs` | Edit | Export `repo_analysis` |
| `src/db/repo_analysis.rs` | Add | `AnalysisRepo`, `AnalysisReportRecord`: `save_report`, `list_reports_for_profile`, `get_report_for_profile`, `delete_report_for_profile` |
| `src/drivers/mod.rs` | Edit | `AnalysisTelemetry`, `TableTelemetry`, `IndexTelemetry`, `CapabilityNotice`; add `collect_analysis_telemetry()` to `DatabaseDriver` |
| `src/drivers/postgres.rs` | Edit | Implement `collect_analysis_telemetry()` via `pg_stat_user_tables`, `pg_stat_user_indexes`, `pg_total_relation_size`, and `pg_stat_statements` probe |
| `src/drivers/mysql.rs` | Edit | Implement `collect_analysis_telemetry()` via `INFORMATION_SCHEMA.TABLES` and `performance_schema.table_io_waits_summary_by_index_usage` probe |
| `src/drivers/sqlite.rs` | Edit | Implement `collect_analysis_telemetry()` via `PRAGMA page_count`, `PRAGMA page_size`, `PRAGMA freelist_count`, and `sqlite_stat1` probe |
| `src/analysis/mod.rs` | Add | `DatabaseAnalysisService`, `AnalysisReportPayload`, `AnalysisFinding`, `RunAnalysisRequest` |
| `src/analysis/redundancy.rs` | Add | `RedundancyAnalyzer`: duplicate, prefix-covered, unused, and missing-FK index detectors; keyless table & optional sampled row-redundancy checks |
| `src/analysis/bloat.rs` | Add | `StorageBloatAnalyzer`: table/index size breakdown, dead-tuple/fragmentation scoring, stale-stats detector |
| `src/analysis/explain.rs` | Add | `ExplainAnalyzer`, `ExplainRequest`, `ExplainResult`, `ExplainNode`: dialect-aware `EXPLAIN` / `EXPLAIN ANALYZE` with `ROLLBACK` guard and plan-node parser |
| `src/analysis/optimizer.rs` | Add | `OptimizationAdvisor`, `OptimizationAction`, `OptimizeExecuteRequest`: dialect-specific DDL/maintenance SQL generator & `403`/`409`-gated executor |
| `src/api/analysis.rs` | Add | Handlers for `POST /connections/{id}/analyze`, `GET /connections/{id}/analysis-reports`, `GET/DELETE /connections/{id}/analysis-reports/{report_id}`, `POST /analysis/explain`, `POST /analysis/optimize` |
| `src/api/mod.rs` | Edit | Register `analysis` module and protected routes |
| `src/state.rs` | Edit | Add `analysis: AnalysisRepo` and `analysis_service: DatabaseAnalysisService` to `AppState` |
| `src/main.rs` | Edit | Declare `mod analysis;` |

### Frontend (`frontend/`)
| File Path | Action | Targeted Components, Hooks & Modules |
| :--- | :--- | :--- |
| `src/types/api.ts` | Edit | Add `AnalysisReport`, `AnalysisFinding`, `TableHealthMetric`, `ExplainNode`, `ExplainResponse`, `OptimizationAction`, `OptimizeResponse` |
| `src/lib/apiClient.ts` | Edit | Add `analyzeConnection`, `listAnalysisReports`, `getAnalysisReport`, `deleteAnalysisReport`, `explainQuery`, `runOptimizationAction` |
| `src/features/analysis/AnalyzePage.tsx` | Add | Connection/database selector, Health Scorecard, capability notices, Storage & Bloat table, historical `analysis_reports` list |
| `src/features/analysis/RedundancyPage.tsx` | Add | Filterable index/schema/data redundancy findings with severity badges and "Preview Fix SQL" trigger |
| `src/features/analysis/OptimizePage.tsx` | Add | `ExplainPlanViewer` (SQL input, `EXPLAIN`/`EXPLAIN ANALYZE` toggle, `409` gate, normalized plan tree) & maintenance actions panel |
| `src/features/analysis/OptimizationActionsModal.tsx` | Add | Reviewable remediation SQL preview modal with lock-risk badges and `409 ConfirmationRequired` confirmation flow |
| `src/main.tsx` | Edit | Wire `AnalyzePage` (`/analyze`), `RedundancyPage` (`/redundancy`), and `OptimizePage` (`/optimize`) |

---

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Metadata Migration & Repository:** Add `0003_analysis_reports.sql`, update `meta.rs`, and implement `AnalysisRepo` (`repo_analysis.rs`) with profile scoping.
2. **Phase 2 — Driver Telemetry Extensions:** Extend `DatabaseDriver` and implement `collect_analysis_telemetry()` in `PostgresDriver`, `MySqlMariaDriver`, and `SqliteDriver` with graceful capability degradation.
3. **Phase 3 — Analysis, Explain & Optimization Services:** Implement `RedundancyAnalyzer`, `StorageBloatAnalyzer`, `ExplainAnalyzer`, `OptimizationAdvisor`, and `DatabaseAnalysisService`, plus `api/analysis.rs` routes and `AppState` wiring.
4. **Phase 4 — Frontend Analysis, Redundancy & Optimize UI:** Add TypeScript types/API client methods, build `AnalyzePage`, `RedundancyPage`, `OptimizePage`, and `OptimizationActionsModal`, and wire routes in `main.tsx`.
5. **Phase 5 — Verification & Sync:** Run Rust & TypeScript linters/compilers/tests, sync `.agents/` documentation, and write the Milestone 5 summary.

---

## 4. Risk & Compatibility Analysis
- **Table Locking on Live Maintenance:** Running `DROP INDEX`, `VACUUM FULL`, or `OPTIMIZE TABLE` can lock production tables. *Mitigation:* `OptimizationAdvisor` defaults to non-blocking variants (`CREATE INDEX CONCURRENTLY`, `ANALYZE`, `VACUUM` without `FULL`) and gates lock-impacting or schema-mutating actions behind `409 ConfirmationRequired` + explicit lock-risk badges.
- **Telemetry Privilege Variance:** Non-superuser accounts may lack access to `pg_stat_statements` or `performance_schema`. *Mitigation:* Drivers probe capabilities safely and emit `CapabilityNotice` warnings while still completing structural index/schema/size analysis.
- **Mutating `EXPLAIN ANALYZE` Side Effects:** Running `EXPLAIN ANALYZE` on `UPDATE`/`DELETE`/`INSERT` mutates data unless rolled back. *Mitigation:* `ExplainAnalyzer` enforces `is_read_only` (`403`), requires `409` confirmation for mutating statements, and wraps execution in `BEGIN ... ROLLBACK`.

---

## 5. Verification Checklist
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path backend/Cargo.toml -- --nocapture`
- `npm --prefix frontend run typecheck`
- `npm --prefix frontend run lint`
- `npm --prefix frontend run build`
