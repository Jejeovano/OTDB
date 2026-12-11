# Summary: Collapsible Table Columns & Advanced SQL Functions

## 1. Change Matrix Table
| File Path | Type of Change | Impact Analysis |
| :--- | :--- | :--- |
| `frontend/src/features/query/fkQueryBuilder.ts` | Modified | Added `SetOperator`, `AggregateFunc`, `ColumnConfig`, `QueryBlockSpec`, `buildBlockSql`, and `buildAdvancedSql`. |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Modified | Added click-to-expand / click-outside-to-collapse table column accordion, `UNION`/`UNION ALL`/`INTERSECT`/`EXCEPT` query blocks, `SELECT DISTINCT`, per-column aggregates + aliases, `GROUP BY`, and `HAVING`. |
| `docs/plans/20261209_advanced_sql_query_v2_plan.md` | Added | Saved approved implementation plan. |

## 2. Technical Breakdown
- **Accordion Column List (`AdvancedSqlQueryPage.tsx`)**:
  - Table cards default to collapsed (`expandedNodeId === null`) with a `N/M cols` badge.
  - Clicking a table card sets `expandedNodeId` to that card's ID (automatically collapsing any other table card), and a `mousedown` listener on `document` collapses the active card when clicking outside `cardsContainerRef`.
- **Advanced SQL Functions (`fkQueryBuilder.ts` & `AdvancedSqlQueryPage.tsx`)**:
  - **Set Operations**: `+ Add UNION` creates additional `QueryBlockSpec` tabs combined via `UNION`, `UNION ALL`, `INTERSECT`, or `EXCEPT`, each with its own FK-guided table builder.
  - **Modifiers & Aggregations**: Added `SELECT DISTINCT` toggle, per-column aggregate picker (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`) with optional `AS` alias, plus `GROUP BY`, `HAVING`, and global `ORDER BY` / `LIMIT`.

## 3. Verification & Quality Checks
- `npm --prefix frontend run typecheck` (`tsc --noEmit`): Passed (exit code 0).
- `npm --prefix frontend run lint` (`eslint src`): Passed (exit code 0).
- `npm --prefix frontend run build` (`tsc -b && vite build`): Passed (exit code 0).
