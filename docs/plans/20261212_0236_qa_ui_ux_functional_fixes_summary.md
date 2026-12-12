# OTDB QA Remediation Summary — UI/UX, Routing, SQLite & Query Grid Fixes

Paired Plan: `docs/plans/20261212_0236_qa_ui_ux_functional_fixes_plan.md`

## 1. Change Matrix

| File | Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/src/api/mod.rs` | Modified | Replaced `ServeDir::not_found_service` with `ServeDir::fallback` so SPA routes return `200 OK` instead of `404` on refresh/direct load |
| `backend/src/security/request_guard.rs` | Modified | Added `strip_windows_verbatim_prefix` in `resolve_canonical_path` so Windows `\\?\` UNC prefixes no longer leak into SQLite connection paths |
| `backend/src/drivers/sqlite.rs` | Modified | Populated `row_count_estimate` in SQLite schema introspection via `sqlite_stat1` with `COUNT(*)` fallback |
| `frontend/src/features/query/DataGridPanel.tsx` | Modified | Keyed `GridRowRecord` and `ColumnDef.id` by column index (`col_${idx}`) to prevent duplicate column overwrite; added `"0 rows returned"` wording for 0-row read queries |
| `frontend/src/features/query/fkQueryBuilder.ts` | Modified | Auto-aliased colliding column names across joined tables in `buildBlockSql` |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | Modified | Passed `executedSql` to `DataGridPanel`; added `max-w-full min-w-0 truncate` to header `<select>` controls |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Modified | Passed `executedSql="SELECT"` to `DataGridPanel` |
| `frontend/src/components/ui/ModalShell.tsx` | Added | Shared accessible dialog wrapper (`role="dialog"`, `aria-modal="true"`, `Escape` key dismissal) |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Modified | Adopted `ModalShell`, added close `aria-label`, shortened truncated password placeholder |
| `frontend/src/features/connections/ConnectionVaultBackupModal.tsx` | Modified | Adopted `ModalShell` for `Escape` dismissal |
| `frontend/src/features/analysis/OptimizationActionsModal.tsx` | Modified | Adopted `ModalShell` and added `aria-label="Close modal"` |
| `frontend/src/features/backups/BackupPage.tsx` | Modified | Adopted `ModalShell` for schedule and manifest inspector modals |
| `frontend/src/components/layout/PageHeader.tsx` | Modified | Added `min-w-0` and `break-words` so long subtitles wrap cleanly on `390px` mobile viewports |
| `frontend/src/features/compare/ComparePage.tsx` | Modified | Added `whitespace-nowrap` on status pills and adopted `ModalShell` for manual table copy modal |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Modified | Added `aria-label="Refresh jobs"` and responsive empty-state copy |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modified | Fixed singular/plural table & row labels and responsive empty-state copy |
| `frontend/src/features/analysis/AnalyzePage.tsx` | Modified | Fixed singular/plural table, index, and finding labels |
| `frontend/src/features/analysis/RedundancyPage.tsx` | Modified | Fixed singular/plural finding label |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Wrapped `allTables` in `useMemo` to resolve `react-hooks/exhaustive-deps` warning |
| `frontend/src/main.tsx` | Modified | Added `React.lazy` + `Suspense` route-level code splitting, eliminating the Vite `> 500 kB` main chunk warning |

---

## 2. Technical Breakdown
1. **SPA 200 OK Fallback (`backend/src/api/mod.rs`)**: `tower_http::services::ServeDir::not_found_service` forces HTTP `404` even when serving `index.html`. Switching to `ServeDir::fallback(ServeFile::new(index_html))` preserves `200 OK` for client-side routes while keeping `/api/*` error codes intact.
2. **Duplicate Column Collision (`DataGridPanel.tsx` & `fkQueryBuilder.ts`)**: `DataGridPanel` previously keyed row objects and TanStack Table column IDs by `col.name`, causing joined tables sharing `id` to overwrite earlier columns. Keying by `col_${colIdx}` preserves every column's values while `fkQueryBuilder` auto-aliases colliding join columns (`t2_id`).
3. **SQLite Path & Row Count Fixes (`request_guard.rs` & `sqlite.rs`)**: Stripping `\\?\` after `std::fs::canonicalize` on Windows cleans up all SQLite UI dropdowns and summaries without weakening path containment. SQLite introspection now reads `sqlite_stat1` or falls back to `COUNT(*)`.
4. **Accessibility, Mobile & Bundle Polish**: `ModalShell` standardizes `role="dialog"`, `aria-modal="true"`, and `Escape` key dismissal. `PageHeader` subtitle wrapping and `<select>` truncation fix `390×844` mobile clipping, and `React.lazy` splits all 13 routes into separate Vite chunks.

---

## 3. Verification & Quality Checks
- `cargo test --manifest-path backend/Cargo.toml --quiet`: **34 passed, 0 failed**
- `npm --prefix frontend run typecheck`: **0 errors**
- `npm --prefix frontend run lint`: **0 errors, 0 warnings**
- `npm --prefix frontend run build`: **Succeeded** (0 chunk-size warnings)
- `npm --prefix .agents/playwright test`: **6 passed, 0 failed** (including `200 OK` on all 13 routes, `390×844` mobile overflow & drawer, `Escape` modal dismissal, SQLite row counts, clean paths, and duplicate-column `JOIN` grid verification)
