# Implementation Plan: Database Compare Menu & Workspace

## 1. Goal & Acceptance Criteria (DoD)
Add a new **Compare** menu item directly below **Connections** in the sidebar navigation (`/compare`), providing a side-by-side database comparison workspace powered by existing schema introspection (`GET /api/connections/:id/schema`).

### Acceptance Criteria
- **Navigation:** A `Compare` menu item (`GitCompare` icon, route `/compare`) appears immediately below `Connections` in both desktop and mobile navigation in `frontend/src/components/layout/AppShell.tsx`.
- **Source & Target Selection:** Users can select a Source Connection (+ optional Database selector when `available_databases` is populated) and a Target Connection (+ optional Database selector), plus a quick Swap button and Refresh action.
- **Summary & Filtering:**
  - Top KPI bar showing total tables in Source vs Target, Matched tables, Modified/Diff tables, Missing in Target, and Extra in Target.
  - Search/filter by table name and status filter (`All`, `Differences Only`, `Matched`, `Missing in Target`, `Extra in Target`).
- **Table Comparison Matrix:** Side-by-side comparison per table showing:
  - **Table Name** & **Diff Status badge** (`Matched`, `Diff`, `Missing in Target`, `Extra in Target`)
  - **Qty of Columns** (Source vs Target, highlighted when different)
  - **Qty of Rows Data** (`row_count_estimate` formatted with thousand separators via `formatNumber`, showing delta/mismatch indicator when different)
  - **Auto Increment** (`auto_increment_value` on table level + auto-increment column indicator, highlighted when different)
  - **Indexing Fields** (index count + expandable/inline list of indexes showing index name, indexed columns, `PRIMARY` / `UNIQUE` / `INDEX` badges, and `index_type`)
- **Detailed Column Information (Expandable per Table):**
  - Clicking/expanding any table row reveals a detailed side-by-side column comparison table:
    - Column name & diff status (`Matched`, `Modified`, `Missing in Target`, `Extra in Target`)
    - Ordinal position (`#`)
    - Data type (`native_type`, `max_length`, `numeric_precision`/`numeric_scale`)
    - Nullable (`YES`/`NO`), Unsigned, Auto Increment (`AI` badge)
    - Default expression (`default_expr`)
    - Charset / Collation
    - Index membership (which indexes/PK reference this column)
  - Visual highlighting on any mismatched column attribute (type, nullability, auto-increment, default, length/precision, charset/collation).
- **Out of Scope:** Generating/executing `ALTER` sync DDL scripts (already covered in `Copy -> Schema Diff & Sync`) or running live `SELECT COUNT(*)` queries on every table.

## 2. File & Component Matrix
| File Path | Action | Target / Responsibility |
| :--- | :--- | :--- |
| `frontend/src/components/layout/AppShell.tsx` | Modify | Add `{ to: "/compare", label: "Compare", shortLabel: "Compare", icon: GitCompare }` immediately below `Connections` in `navItems` |
| `frontend/src/main.tsx` | Modify | Register `<Route path="/compare" element={<ComparePage />} />` |
| `frontend/src/features/compare/compareUtils.ts` | Add | Pure comparison helpers (`compareSchemas`, `TableComparison`, `ColumnComparison`, `IndexComparison`) |
| `frontend/src/features/compare/ComparePage.tsx` | Add | Full Compare workspace UI |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Comparison Engine (`compareUtils.ts`):** Implement pure TypeScript diffing functions over `NormalizedSchema`.
2. **Phase 2 — Compare Page UI (`ComparePage.tsx`):** Build the responsive dark-mode Compare workspace.
3. **Phase 3 — Navigation & Routing (`AppShell.tsx`, `main.tsx`):** Add `Compare` menu item below `Connections` and wire `/compare`.
4. **Phase 4 — Verification:** Run TypeScript type-checking and Vite production build.

## 4. Risk & Compatibility Analysis
- SQLite's `introspect_schema` returns `row_count_estimate: null`; display `—` without treating `null` vs `null` as a mismatch.
- Multi-namespace schemas (PostgreSQL) are matched consistently across namespaces.
- Zero backend changes required; reuses `GET /api/connections/:id/schema`.

## 5. Verification Checklist
- `cd frontend; npx tsc --noEmit` — zero TypeScript errors.
- `cd frontend; npm run build` — clean Vite production bundle.
