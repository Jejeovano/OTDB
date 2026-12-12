# OTDB QA Remediation Plan — UI/UX, Routing, SQLite & Query Grid Fixes

## 1. Goal & Acceptance Criteria (DoD)
Remediate the functional, routing, accessibility, and responsive UI/UX issues identified during the full live QA pass across all 13 OTDB routes.

**Acceptance Criteria (DoD):**
1. **SPA 200 OK Fallback**: Direct navigation or browser refresh (`F5`) on any frontend route (`/connections`, `/compare`, `/query`, `/jobs`, etc.) returns HTTP `200 OK` with `index.html` and zero `404` console errors.
2. **Duplicate Column Safety**: Multi-table `JOIN` queries in `/advanced-query` and raw SQL in `/query` never overwrite values when two tables share a column name (e.g., `id`). `DataGridPanel` keys cells by column index, and `fkQueryBuilder` auto-aliases colliding column names.
3. **Clean SQLite Path Display**: Canonicalized SQLite paths on Windows do not expose the `\\?\` verbatim UNC prefix in API responses, dropdowns, Object Explorer, or analysis cards.
4. **SQLite Row Count Estimates**: SQLite schema introspection populates `row_count_estimate` so `/connections`, `/compare`, `/copy`, and `/analyze` display accurate row counts instead of `—` / `0`.
5. **Modal Accessibility & Escape Dismissal**: Modals use `role="dialog"`, `aria-modal="true"`, close on `Escape` (except mandatory lock screen when locked), and icon-only close/refresh buttons have `aria-label`.
6. **Responsive & Wording Polish**:
   - Mobile (`390×844`) headers on `/compare` and `/jobs`, `<select>` dropdowns on `/query`, and status pills on `/compare` wrap or truncate cleanly without horizontal clipping.
   - Empty `SELECT` results with 0 rows display `"0 rows returned"` instead of `"0 rows affected"`.
   - Singular/plural labels (`1 table` vs `2 tables`, `1 finding` vs `2 findings`) and directional empty-state copy are grammatically accurate across desktop and mobile.
   - `SameEngineCloneWizard.tsx` `useMemo` ESLint warning is resolved, and route-level code splitting reduces the main bundle chunk warning.

**Out of Scope:**
- Adding a light/dark theme toggle (dark-only developer theme is intentional unless requested separately).
- Adding an in-modal "Test Connection" button before saving (deferred to a separate connection UX enhancement).

---

## 2. File & Component Matrix

| File | Target Symbol / Area | Change Type | Purpose |
| :--- | :--- | :--- | :--- |
| `backend/src/api/mod.rs` | `build_router` (`spa_service`) | Modified | Return `200 OK` when serving `index.html` for unknown non-API routes instead of `ServeDir::not_found_service` returning `404` |
| `backend/src/security/request_guard.rs` | `resolve_canonical_path` | Modified | Strip Windows `\\?\` verbatim path prefix after `std::fs::canonicalize` while preserving canonical security boundary checks |
| `backend/src/drivers/sqlite.rs` | `introspect_schema` (`row_count_estimate`) | Modified | Populate `row_count_estimate` for SQLite tables via `sqlite_stat1` or fast `COUNT(*)` |
| `frontend/src/features/query/DataGridPanel.tsx` | `GridRowRecord`, `data`, `columns`, `editingCell` | Modified | Key grid records and `ColumnDef.id` by column index (`col_${idx}`) so duplicate column names do not collide |
| `frontend/src/features/query/fkQueryBuilder.ts` | `buildBlockSql` | Modified | Auto-alias colliding column names across joined tables when no explicit column alias is configured |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | Result status bar & `<select>` database picker | Modified | Show `"0 rows returned"` for 0-row `SELECT`s; truncate long database names cleanly in header `<select>` |
| `frontend/src/components/ui/ModalShell.tsx` | `ModalShell` | Added | Shared accessible modal wrapper (`role="dialog"`, `aria-modal="true"`, `Escape` key handler) |
| `frontend/src/features/connections/ConnectionFormModal.tsx` | Modal wrapper, password placeholder | Modified | Adopt `ModalShell`; shorten truncated password placeholder |
| `frontend/src/features/connections/ConnectionVaultBackupModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/connections/CreateDatabaseModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/connections/DatabaseActionModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/connections/TableActionModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/backups/BackupPage.tsx` | Backup & schedule modals | Modified | Adopt `ModalShell` for both modals |
| `frontend/src/features/analysis/OptimizationActionsModal.tsx` | Modal wrapper & close button | Modified | Adopt `ModalShell`; add `aria-label="Close modal"` to close `X` button |
| `frontend/src/features/query/DestructiveConfirmModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/query/DmlPreviewModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/lock/LockSettingsModal.tsx` | Modal wrapper | Modified | Adopt `ModalShell` |
| `frontend/src/features/compare/ComparePage.tsx` | Header subtitle, status pill, modal | Modified | Allow mobile subtitle wrapping (`min-w-0 break-words`), add `whitespace-nowrap` to status pills, adopt `ModalShell` |
| `frontend/src/features/jobs/JobsHistoryPage.tsx` | Header subtitle, refresh button, empty state | Modified | Allow mobile subtitle wrapping, add `aria-label="Refresh jobs"`, update directional empty-state copy |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Table count label & empty state | Modified | Fix singular/plural (`1 table` / `N tables`) and responsive empty-state copy |
| `frontend/src/features/analysis/AnalyzePage.tsx` | Table & finding count labels | Modified | Fix singular/plural (`table`/`tables`, `finding`/`findings`) |
| `frontend/src/features/analysis/RedundancyPage.tsx` | Finding count label | Modified | Fix singular/plural (`finding`/`findings`) |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | `allTables` `useMemo` | Modified | Wrap `allTables` in `useMemo` to clear `react-hooks/exhaustive-deps` ESLint warning |
| `frontend/src/main.tsx` | Route imports | Modified | Lazy-load heavy route pages with `React.lazy` + `Suspense` to split bundle chunks |

---

## 3. Step-by-Step Execution Phases

### Phase 1: Backend Routing, SQLite Path & Row Count Fixes
1. Update `backend/src/api/mod.rs` so non-API fallback serves `index.html` with `200 OK` (while still returning `404` for missing static asset files under `/assets/*` if needed, or using a fallback handler that returns `Html` / `ServeFile` with `StatusCode::OK`).
2. Update `resolve_canonical_path` in `backend/src/security/request_guard.rs` to strip the `\\?\` prefix on Windows (`#[cfg(windows)]`) after canonicalization, keeping `OTDB_DATA_DIR` / `OTDB_SQLITE_ROOT` containment checks intact.
3. Update `backend/src/drivers/sqlite.rs` (`introspect_schema`) to populate `row_count_estimate` (using `sqlite_stat1` when available, or a fast `COUNT(*)` query per table).

### Phase 2: Query Grid Duplicate Column & Result Wording Fixes
1. Update `DataGridPanel.tsx` to store and read row values by column index (`col_${colIdx}`) and use `col_${colIdx}` for `ColumnDef.id`, while preserving `col.name` for display headers, CSV/JSON export, and PK-backed DML editing.
2. Update `buildBlockSql` in `fkQueryBuilder.ts` to track seen output column names across joined tables and automatically append `AS "<alias>_<col>"` when a column name collides and has no explicit user alias.
3. Update `SqlWorkspacePage.tsx` (and/or `DataGridPanel.tsx`) to display `"0 rows returned"` when a `SELECT`/`WITH`/`PRAGMA`/`EXPLAIN` statement returns 0 rows.

### Phase 3: Accessible Modals, UI/UX Polish & Bundle Cleanup
1. Create `frontend/src/components/ui/ModalShell.tsx` providing `role="dialog"`, `aria-modal="true"`, and `Escape` key dismissal, and migrate the modal overlays listed in the matrix.
2. Add missing `aria-label` attributes (`OptimizationActionsModal.tsx` close button, `JobsHistoryPage.tsx` refresh button).
3. Fix mobile (`390×844`) subtitle clipping (`ComparePage.tsx`, `JobsHistoryPage.tsx`), `<select>` truncation (`SqlWorkspacePage.tsx`), badge wrapping (`ComparePage.tsx`), pluralization (`ObjectExplorerTree.tsx`, `AnalyzePage.tsx`, `RedundancyPage.tsx`), password placeholder (`ConnectionFormModal.tsx`), and `SameEngineCloneWizard.tsx` `useMemo` warning.
4. Add route-level `React.lazy` + `Suspense` in `frontend/src/main.tsx` to eliminate the Vite `> 500 kB` chunk warning.

### Phase 4: Verification
1. Run backend unit tests (`cargo test --manifest-path backend/Cargo.toml`).
2. Run frontend typecheck, lint, and production build (`npm --prefix frontend run typecheck`, `npm --prefix frontend run lint`, `npm --prefix frontend run build`).
3. Start the local OTDB server and run the Playwright E2E suite (`npm --prefix .agents/playwright test`) verifying `200 OK` on all 13 routes, zero console/page errors, mobile viewport layout, and end-to-end SQLite workflows.

---

## 4. Risk & Compatibility Analysis
- **Windows Path Stripping (`resolve_canonical_path`)**: Stripping `\\?\` only removes the verbatim prefix (`\\?\D:\...` -> `D:\...`) without altering path normalization or `starts_with` containment checks; UNC network paths (`\\?\UNC\...`) should be converted to `\\...` if encountered, or left untouched if not a drive-letter path.
- **SQLite `COUNT(*)` Performance**: Running `COUNT(*)` during introspection on huge SQLite databases could add latency; using `sqlite_stat1` first (when present) and falling back to `COUNT(*)` keeps normal databases instant while avoiding blocking on analyzed large tables.
- **`DataGridPanel` Keying by `col_${idx}`**: Inline DML editing (`stagedUpdates`, `editingCell`) references column names for `UPDATE`/`INSERT` payloads—keep a mapping between `colIdx` and `col.name` for DML operations, and guard inline editing when duplicate column names exist on a multi-table join (where `editableTable` is already `null`).
- **SPA 200 OK Fallback**: Ensure `/api/*` routes still return proper `404` / JSON error responses and only non-API HTML navigation routes fall back to `index.html` with `200 OK`.

---

## 5. Verification Checklist
- [ ] `cargo test --manifest-path backend/Cargo.toml --quiet` passes with 0 failures
- [ ] `npm --prefix frontend run typecheck` passes with 0 errors
- [ ] `npm --prefix frontend run lint` passes with 0 errors and 0 warnings
- [ ] `npm --prefix frontend run build` succeeds without `> 500 kB` chunk warnings
- [ ] `npm --prefix .agents/playwright test` passes all E2E tests (including `200 OK` on all 13 routes and `390×844` mobile layout checks)
