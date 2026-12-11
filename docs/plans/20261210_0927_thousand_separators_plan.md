# Implementation Plan: Add Thousand Separators to All Numbers

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Standardize numeric formatting across all UI views, counters, badges, tooltips, durations, byte sizes, and progress/summary labels using a single shared helper (`formatNumber` / `formatInteger`).
- **Acceptance Criteria:**
  - All UI counts (tables, columns, rows, matches, statements, jobs, checkpoints, logs, sequences, databases, selected items, staged items) render with thousand separators (e.g., `1,234`).
  - `formatBytes` in `ObjectExplorerTree.tsx` and `formatDuration` in `formatDuration.ts` format numeric values with thousand separators when ≥ 1,000 (e.g., `1,024 h`, `1,000 B`).
  - Existing ad-hoc `.toLocaleString()` calls on numbers are unified onto `formatNumber` for consistent locale/grouping behavior.
- **Explicitly Out of Scope:**
  - Network port numbers (e.g., `5432`, `3306`, `22`), database/job IDs, timestamps/dates, and `<input type="number">` form values.
  - Raw numeric values inside SQL query result cells (`formatCellValue` in `DataGridPanel.tsx`), which remain raw so IDs, years, and numeric literals stay unambiguous.

## 2. File & Component Matrix

| File | Target Symbol / Area | Change |
| :--- | :--- | :--- |
| `frontend/src/lib/formatNumber.ts` | `formatNumber`, `formatInteger` | **Add** shared `Intl.NumberFormat("en-US")` utility |
| `frontend/src/lib/formatDuration.ts` | `formatDuration` | **Modify** to format `hours` and `ms` with `formatNumber` / `formatInteger` |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | `formatBytes`, table/schema/database/column/row counts | **Modify** to use `formatNumber` |
| `frontend/src/features/connections/ConnectionVaultBackupModal.tsx` | `total_count`, `imported_count`, `updated_count`, `skipped_count` | **Modify** to use `formatNumber` |
| `frontend/src/features/query/DataGridPanel.tsx` | `rows.length`, `rows_affected`, `selectedIndices.length`, `stagedCount`, `stagedInserts.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/query/DmlPreviewModal.tsx` | `statements.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/query/MagicQueryPage.tsx` | `selectedTableKeys.size`, `allTables.length`, `t.columns.length`, `tables_matched`, `total_matches`, `tables_searched` | **Modify** to use `formatNumber` |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | `snippets.length`, `visibleTables.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | `selectedColumns.length`, `table.columns.length`, `opt.edges.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | `jobs.length`, `checkpoints.length`, `logs.length`, `rowsDone`, `totalEst`, `rows_per_sec` | **Modify** to use `formatNumber` |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | `viewCount`, `procCount`, `funcCount`, `triggerCount`, `eventCount`, `allTables.length`, `selectedTables.length`, `row_count_estimate` | **Modify** to use `formatNumber` |
| `frontend/src/features/copy/SchemaDiffPanel.tsx` | `availableTableNames.length`, `selectedTables.length`, `report.tables.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/migrate/TableFilterStep.tsx` | `selectedTables` count, `allTables.length`, `columns.length`, `row_count_estimate`, `included_columns.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | `columns.length`, `mergeSelection.length`, `split_rules.length`, `mergeRules.length` | **Modify** to use `formatNumber` |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | `plan.warnings.length`, `plan.ordered_tables.length` | **Modify** to use `formatNumber` |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Shared Utility:** Create `frontend/src/lib/formatNumber.ts` and update `frontend/src/lib/formatDuration.ts`.
2. **Phase 2 — Connections & Explorer:** Update `ObjectExplorerTree.tsx` and `ConnectionVaultBackupModal.tsx`.
3. **Phase 3 — Query & Data Grid:** Update `DataGridPanel.tsx`, `DmlPreviewModal.tsx`, `MagicQueryPage.tsx`, `SqlWorkspacePage.tsx`, and `AdvancedSqlQueryPage.tsx`.
4. **Phase 4 — Jobs, Copy & Migrate Wizards:** Update `JobsHistoryPage.tsx`, `SameEngineCloneWizard.tsx`, `SchemaDiffPanel.tsx`, `TableFilterStep.tsx`, `MappingAndSplitStep.tsx`, and `PlanReviewStep.tsx`.
5. **Phase 5 — Verification:** Run TypeScript typecheck, ESLint, and production Vite build.

## 4. Risk & Compatibility Analysis
- **Low risk:** Purely presentational formatting changes in the React frontend; no backend, API, or database schema changes.
- **Edge cases:** `formatNumber` guards against `NaN`, `Infinity`, and `null`/`undefined` so malformed or loading states never throw or display `"NaN"`.

## 5. Verification Checklist
- `npm run typecheck` (in `frontend/`)
- `npm run lint` (in `frontend/`)
- `npm run build` (in `frontend/`)
