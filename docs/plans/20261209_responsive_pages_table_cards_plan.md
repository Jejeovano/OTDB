# Implementation Plan: Responsive Pages & Table-to-Card Conversion

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Make all active OTDB pages usable on mobile and tablet viewports (`< 768px` and `< 1024px`) and convert the tabular data grid in `DataGridPanel` into a card layout on small screens (`< 768px`).
- **Acceptance Criteria:**
  - On screens `< 768px`, `DataGridPanel` renders each row as a structured card with column name/type labels, formatted values, `NULL` styling, row selection checkbox, staged edit/delete indicators, and tap-to-edit support for editable tables.
  - On screens `>= 768px`, `DataGridPanel` retains the existing virtualized `<table>` without visual or functional regression.
  - `AppShell` collapses its sidebar into a mobile top bar with a slide-over navigation drawer on `< 768px`.
  - Split-pane pages (`ConnectionsPage`, `SqlWorkspacePage`, `MagicQueryPage`, `AdvancedSqlQueryPage`) stack or use responsive drawers on smaller viewports instead of overflowing horizontally.
  - `npm run typecheck`, `npm run lint`, and `npm run build` in `frontend/` pass with zero errors.
- **Out of Scope:** Backend changes; milestone placeholder pages (`/migrate`, `/backups`, `/jobs`).

## 2. File & Component Matrix
| File | Component / Area | Planned Change |
| :--- | :--- | :--- |
| `frontend/src/features/query/DataGridPanel.tsx` | `DataGridPanel` | Add responsive viewport detection (`< 768px`), render virtualized row cards on small screens with selection, inline editing, and delete toggles; make toolbar filter and staged-insert inputs wrap cleanly. |
| `frontend/src/components/layout/AppShell.tsx` | `AppShell` | Add mobile header bar + slide-over navigation drawer for `< md` viewports while keeping collapsible desktop sidebar for `md+`. |
| `frontend/src/components/layout/PageHeader.tsx` | `PageHeader` | Adjust horizontal padding (`px-3 sm:px-5`) and wrapping for compact viewports. |
| `frontend/src/features/connections/ConnectionsPage.tsx` | `ConnectionsPage` | Switch split layout from fixed `w-[440px]` row to `flex-col lg:flex-row` with responsive pane sizing. |
| `frontend/src/features/query/SqlWorkspacePage.tsx` | `SqlWorkspacePage` | Make `Tables` and `History/Saved` sidebars responsive overlay drawers on `< lg`, and make the Save Snippet input `w-full sm:w-72`. |
| `frontend/src/features/query/MagicQueryPage.tsx` | `MagicQueryPage` | Stack matched-tables list above the DataGrid on `< md` (`flex-col md:flex-row`, bounded height on mobile). |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | `AdvancedSqlQueryPage` | Stack FK-Guided Table Builder above SQL Preview + DataGrid on `< lg` (`flex-col lg:flex-row`). |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Navigation Shell & Header:** Update `AppShell.tsx` (mobile top bar + slide-over drawer) and `PageHeader.tsx` (responsive padding/wrapping).
2. **Phase 2 — Table-to-Card DataGrid:** Update `DataGridPanel.tsx` to render a card-based row layout on `< 768px` and keep the virtualized `<table>` on `>= 768px`.
3. **Phase 3 — Responsive Page Split Layouts:** Update `ConnectionsPage.tsx`, `SqlWorkspacePage.tsx`, `MagicQueryPage.tsx`, and `AdvancedSqlQueryPage.tsx`.
4. **Phase 4 — Verification:** Run `npm run typecheck`, `npm run lint`, and `npm run build` in `frontend/`.

## 4. Verification Checklist
- `cd frontend; npm run typecheck`
- `cd frontend; npm run lint`
- `cd frontend; npm run build`
