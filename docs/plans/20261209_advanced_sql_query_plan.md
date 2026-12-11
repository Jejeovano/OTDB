# Implementation Plan: Advanced SQL Query (FK-Guided Multi-Table Builder)

## 1. Goal & Acceptance Criteria (DoD)
- **Goal**: Add an **Advanced SQL Query** workspace menu item directly below **SQL Query** so users can construct and execute multi-table `JOIN` queries where the second and subsequent tables only display tables connected by a foreign key to already-selected tables.
- **Acceptance Criteria**:
  1. Sidebar navigation in `frontend/src/components/layout/AppShell.tsx` includes **Advanced SQL Query** (`Adv SQL` when collapsed) immediately below **SQL Query**, routed to `/advanced-query` in `frontend/src/main.tsx`.
  2. Users can select a Connection and Database to load `NormalizedSchema` (including `foreign_keys`).
  3. **Table 1 (Base Table)** allows choosing any table in the schema.
  4. **Table 2+ (Joined Tables)** only lists tables with at least one foreign key connection (outgoing or incoming) to any already-selected table.
  5. Users can choose the `JOIN` type (`INNER JOIN`, `LEFT JOIN`, `RIGHT JOIN`), FK relationship (when multiple exist), columns per table, optional `WHERE`, `ORDER BY`, and `LIMIT` (`1000` default).
  6. Live dialect-aware SQL is generated into `SqlCodeEditor` and executed via `POST /api/query/execute` with results rendered in `DataGridPanel` (including CSV/JSON export and `DestructiveConfirmModal`).
- **Out of Scope**:
  - Backend API or Rust driver changes.
  - Visual ERD canvas or inline multi-table grid editing.

## 2. File & Component Matrix
| File Path | Action | Target Components / Symbols |
| :--- | :--- | :--- |
| `frontend/src/components/layout/AppShell.tsx` | Edit | Add `/advanced-query` entry (`Advanced SQL Query`) to `navItems` below `/query` |
| `frontend/src/main.tsx` | Edit | Register `<Route path="/advanced-query" element={<AdvancedSqlQueryPage />} />` |
| `frontend/src/features/query/fkQueryBuilder.ts` | Add | `findConnectedTables`, `pruneDisconnectedTables`, `buildMultiTableJoinSql`, `quoteIdent` |
| `frontend/src/features/query/AdvancedSqlQueryPage.tsx` | Add | `AdvancedSqlQueryPage` workspace component |

## 3. Step-by-Step Execution Phases
1. **Phase 1**: Implement FK graph discovery and dialect-aware `JOIN` SQL generation in `frontend/src/features/query/fkQueryBuilder.ts`.
2. **Phase 2**: Implement `frontend/src/features/query/AdvancedSqlQueryPage.tsx` reusing `SqlCodeEditor`, `DataGridPanel`, and `DestructiveConfirmModal`.
3. **Phase 3**: Wire navigation and routing in `frontend/src/components/layout/AppShell.tsx` and `frontend/src/main.tsx`.
4. **Phase 4**: Verify with `npm --prefix frontend run typecheck`, `npm --prefix frontend run lint`, and `npm --prefix frontend run build`.

## 4. Risk & Compatibility Analysis
- **Composite Foreign Keys**: `ON` clause pairs all `columns` and `referenced_columns` in order.
- **Schema Qualification**: PostgreSQL non-default schemas are schema-qualified; SQLite (`main`) and MySQL/MariaDB use engine-appropriate identifier quoting.
- **Cascading Removal**: Removing an upstream table automatically prunes downstream tables whose FK path depended on it.

## 5. Verification Checklist
- `npm --prefix frontend run typecheck`
- `npm --prefix frontend run lint`
- `npm --prefix frontend run build`
