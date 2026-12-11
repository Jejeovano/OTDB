# Milestone 5 (Phase 8) Summary: Database Analysis, Optimization, Redundancy Check & Maintenance

> **Paired Plan:** `docs/plans/20261211_1519_milestone5_analysis_optimization_plan.md`  
> **Proposed Commit Category:** `#minor` (Feature addition — non-breaking)

---

## 1. Change Matrix Table (Excluding Test Files)

| File Path | Change | Impact Analysis |
| :--- | :--- | :--- |
| `backend/migrations/0003_analysis_reports.sql` | Added | Creates `analysis_reports` table and indexes for profile- and connection-scoped health snapshots |
| `backend/src/db/meta.rs` | Modified | Runs `0003_analysis_reports.sql` on startup and registers `analysis_reports` in `ensure_profile_id_columns()` |
| `backend/src/db/mod.rs` | Modified | Exports `repo_analysis` |
| `backend/src/db/repo_analysis.rs` | Added | Implements `AnalysisRepo` (`save_report`, `list_reports_for_profile`, `get_report_for_profile`, `delete_report_for_profile`) |
| `backend/src/drivers/mod.rs` | Modified | Adds `AnalysisTelemetry`, `TableTelemetry`, `IndexTelemetry`, `CapabilityNotice`, `collect_analysis_telemetry()`, and `execute_explain_rolled_back()` |
| `backend/src/drivers/postgres.rs` | Modified | Collects `pg_stat_user_tables`, `pg_stat_user_indexes`, relation sizes, `pg_stat_statements` probe, and `BEGIN ... ROLLBACK` EXPLAIN execution |
| `backend/src/drivers/mysql.rs` | Modified | Collects `INFORMATION_SCHEMA.TABLES` sizes/`DATA_FREE`, `performance_schema` index usage probe, and `START TRANSACTION ... ROLLBACK` EXPLAIN execution |
| `backend/src/drivers/sqlite.rs` | Modified | Collects `PRAGMA page_count`/`page_size`/`freelist_count`, `sqlite_stat1` probe, and `BEGIN ... ROLLBACK` EXPLAIN execution |
| `backend/src/analysis/mod.rs` | Added | `DatabaseAnalysisService` orchestrating schema introspection, telemetry, redundancy/bloat scoring, and report persistence |
| `backend/src/analysis/redundancy.rs` | Added | `RedundancyAnalyzer` detecting duplicate, prefix, unused, and missing-FK indexes, keyless/wide/identical tables, and sampled duplicate rows |
| `backend/src/analysis/bloat.rs` | Added | `StorageBloatAnalyzer` computing table/index footprints, bloat %, scan ratios, stale stats alerts, and per-table health scores |
| `backend/src/analysis/explain.rs` | Added | `ExplainAnalyzer` running dialect-specific `EXPLAIN` / `EXPLAIN ANALYZE` with `is_read_only` (`403`) & `409` confirmation + `ROLLBACK` guard |
| `backend/src/analysis/optimizer.rs` | Added | `OptimizationAdvisor` classifying lock risk and gating DDL/maintenance execution behind `403` Read-Only and `409 ConfirmationRequired` |
| `backend/src/api/analysis.rs` | Added | Exposes `/connections/{id}/analyze`, `/connections/{id}/analysis-reports`, `/connections/{id}/analysis-reports/{report_id}`, `/analysis/explain`, and `/analysis/optimize` |
| `backend/src/api/mod.rs` | Modified | Registers `analysis` module and protected routes |
| `backend/src/state.rs` | Modified | Wires `AnalysisRepo` and `DatabaseAnalysisService` into `AppState` |
| `backend/src/main.rs` | Modified | Declares `mod analysis;` |
| `frontend/src/types/api.ts` | Modified | Adds TypeScript interfaces for analysis reports, findings, table metrics, `EXPLAIN` nodes, and optimization responses |
| `frontend/src/lib/apiClient.ts` | Modified | Adds `analyzeConnection`, `listAnalysisReports`, `getAnalysisReport`, `deleteAnalysisReport`, `explainQuery`, and `runOptimizationAction` |
| `frontend/src/features/analysis/OptimizationActionsModal.tsx` | Added | Reviewable remediation SQL modal with lock-risk badges and `409 ConfirmationRequired` confirmation flow |
| `frontend/src/features/analysis/AnalyzePage.tsx` | Added | Health Scorecard, telemetry capability notices, Storage & Bloat table, and historical snapshot viewer |
| `frontend/src/features/analysis/RedundancyPage.tsx` | Added | Filterable index/schema/data redundancy findings with severity/category filters and "Preview Fix SQL" action |
| `frontend/src/features/analysis/OptimizePage.tsx` | Added | `ExplainPlanViewer` (normalized plan tree + warnings + raw output toggle) and dialect maintenance actions |
| `frontend/src/main.tsx` | Modified | Replaces Milestone 5 placeholders on `/analyze`, `/redundancy`, and `/optimize` with the new pages |

---

## 2. Technical Breakdown
- **Graceful Telemetry Probing:** Each driver probes optional statistics views (`pg_stat_statements`, `performance_schema.table_io_waits_summary_by_index_usage`, `sqlite_stat1`) and emits structured `CapabilityNotice` entries when unavailable, ensuring structural index, FK, keyless, and size checks still complete without failing.
- **Safety & Lock-Risk Gating:** `ExplainAnalyzer` rejects mutating queries on `is_read_only` connections (`403`), requires `409 ConfirmationRequired` for `EXPLAIN ANALYZE` on mutating DML, and always executes inside `BEGIN ... ROLLBACK` on a single pinned connection. `OptimizationAdvisor` classifies lock impact (`none`, `low`, `high`) and gates `DROP INDEX`, `VACUUM FULL`, `OPTIMIZE TABLE`, and non-concurrent `CREATE INDEX` behind `409 ConfirmationRequired`.
- **Profile Isolation:** `analysis_reports` rows are scoped by `profile_id` and `connection_id`, matching the existing App Lock vault architecture.

---

## 3. Verification & Quality Checks
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`: **Passed**
- `cargo test --manifest-path backend/Cargo.toml -- --nocapture`: **Passed (`25 passed; 0 failed`)**
- `npm --prefix frontend run typecheck`: **Passed**
- `npm --prefix frontend run lint`: **Passed (`0 errors`, 1 pre-existing warning in `SameEngineCloneWizard.tsx`)**
- `npm --prefix frontend run build`: **Passed (`vite build` succeeded)**
