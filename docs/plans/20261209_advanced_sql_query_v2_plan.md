# Implementation Plan: Collapsible Table Columns & Advanced SQL Functions

## 1. Goal & Acceptance Criteria (DoD)
- **Goal**: Improve table-card ergonomics in **Advanced SQL Query** with click-to-expand/click-outside-to-collapse column lists, and add `UNION` / `UNION ALL` / `INTERSECT` / `EXCEPT` query blocks, `SELECT DISTINCT`, column aggregates (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`), `GROUP BY`, and `HAVING`.
- **Acceptance Criteria**:
  1. Table cards default to collapsed column lists; clicking a table card expands its column list and collapses any other table card; clicking outside the table cards (or clicking the card header toggle) collapses it.
  2. Users can add/remove secondary Query Blocks combined with `UNION`, `UNION ALL`, `INTERSECT`, or `EXCEPT`, each with its own FK-guided table builder.
  3. Each block supports `SELECT DISTINCT`, per-column aggregate functions (`COUNT`, `SUM`, `AVG`, `MIN`, `MAX`) with optional alias, `GROUP BY`, and `HAVING`.
  4. Generated SQL is dialect-aware (`postgres`, `mysql`, `mariadb`, `sqlite`) and executes via `POST /api/query/execute`.

## 2. File & Component Matrix
| File Path | Action | Target Components / Symbols |
| :--- | :--- | :--- |
| `frontend/src/features/query/fkQueryBuilder.ts` | Edit | `SetOperator`, `AggregateFunc`, `QueryBlockSpec`, `buildAdvancedSql` |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Edit | Accordion column list with outside-click collapse, Query Block tabs (`UNION` etc.), `DISTINCT`, aggregates, `GROUP BY`, `HAVING` |

## 3. Step-by-Step Execution Phases
1. **Phase 1**: Extend `frontend/src/features/query/fkQueryBuilder.ts` with `SetOperator`, `AggregateFunc`, `QueryBlockSpec`, and `buildAdvancedSql`.
2. **Phase 2**: Update `frontend/src/features/query/AdvancedSqlQueryPage.tsx` with click-to-expand / click-outside-to-collapse table cards and UI controls for `UNION` blocks, `DISTINCT`, aggregates, `GROUP BY`, and `HAVING`.
3. **Phase 3**: Verify with `npm --prefix frontend run typecheck`, `npm --prefix frontend run lint`, and `npm --prefix frontend run build`.

## 4. Verification Checklist
- `npm --prefix frontend run typecheck`
- `npm --prefix frontend run lint`
- `npm --prefix frontend run build`
