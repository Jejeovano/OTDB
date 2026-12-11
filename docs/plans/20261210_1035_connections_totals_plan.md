# Implementation Plan: /connections Page Total Rows & Total Size

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Display aggregated total rows and total size in the Object Explorer header on `/connections`.
- **Acceptance Criteria:**
  - `ObjectExplorerTree.tsx` computes total tables, total estimated rows, and total size across `schema.namespaces`.
  - Displays these totals in the Object Explorer database header alongside `server_version` and `default_charset` / `default_collation`.
  - Reuses the shared `formatBytes` helper from `frontend/src/lib/formatNumber.ts` and removes the duplicate local `formatBytes` function.
- **Out of Scope:** Backend changes.

## 2. File & Component Matrix
| File | Action | Target |
| :--- | :--- | :--- |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modify | Display total rows & total size in header; reuse shared `formatBytes` |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Update ObjectExplorerTree:** Compute `totalTables`, `totalRows`, `totalSize` from `schema.namespaces`, render them in the header, and replace local `formatBytes` with `formatBytes` from `../../lib/formatNumber`.
2. **Phase 2 — Verification:** Run `npx tsc --noEmit` and `npm run build` in `frontend/`.

## 4. Risk & Compatibility Analysis
- `TableNode` previously called `formatBytes(table.size_bytes)` where `table.size_bytes` was guarded by `!= null`; shared `formatBytes` accepts `number | null | undefined` so it is 100% compatible.

## 5. Verification Checklist
- `npx tsc --noEmit` and `npm run build` in `frontend/` pass with zero errors.
