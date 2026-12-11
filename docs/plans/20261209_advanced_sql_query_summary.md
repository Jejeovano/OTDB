# Summary: Advanced SQL Query (FK-Guided Multi-Table Builder)

## 1. Change Matrix Table
| File Path | Type of Change | Impact Analysis |
| :--- | :--- | :--- |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Added **Advanced SQL Query** (`/advanced-query`) menu item directly below **SQL Query**. |
| `frontend/src/main.tsx` | Modified | Registered `/advanced-query` route rendering `AdvancedSqlQueryPage`. |
| `frontend/src/features/query/fkQueryBuilder.ts` | Added | Implemented bidirectional FK edge discovery (`findConnectedTables`), cascading removal pruning (`removeTableAndPrune`), and dialect-aware `JOIN` SQL generation (`buildMultiTableJoinSql`). |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Added | Implemented the FK-guided multi-table query builder UI with `SqlCodeEditor`, `DataGridPanel`, CSV/JSON export, and `DestructiveConfirmModal`. |
| `docs/plans/20261209_advanced_sql_query_plan.md` | Added | Persisted the approved implementation plan. |
| `.agents/documentation.md` | Modified | Documented `/advanced-query` under FR-4. |

## 2. Technical Breakdown
- **FK-Filtered Table Selection (`fkQueryBuilder.ts`)**:
  - `findConnectedTables` inspects `NormalizedSchema` and returns only unselected tables that have at least one outgoing or incoming `ForeignKeyDef` linking them to any already-selected table.
  - Supports composite foreign keys (pairing `columns` and `referenced_columns` in `ON` clauses) and multiple FK edges between two tables.
  - `removeTableAndPrune` automatically removes downstream joined tables if an upstream table they depended on is removed, and re-numbers aliases (`t1`, `t2`, ...).
- **Workspace UI (`AdvancedSqlQueryPage.tsx`)**:
  - Reuses `api.listConnections`, `api.getSchema`, `SqlCodeEditor`, `DataGridPanel` (`editableTable={null}`), `api.exportQuery`, and `DestructiveConfirmModal`.
  - Generates dialect-specific SQL (`postgres`, `mysql`, `mariadb`, `sqlite`) and allows manual SQL overrides with a **Reset to Builder SQL** action.

## 3. Verification & Quality Checks
- `npm --prefix frontend run typecheck` (`tsc --noEmit`): Passed (exit code 0).
- `npm --prefix frontend run lint` (`eslint src`): Passed (exit code 0).
- `npm --prefix frontend run build` (`tsc -b && vite build`): Passed (exit code 0).
