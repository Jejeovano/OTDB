# Summary: /connections Page Total Rows & Total Size

## 1. Change Matrix Table
| File | Change | Impact |
| :--- | :--- | :--- |
| `frontend/src/features/connections/ObjectExplorerTree.tsx` | Modified | Added total tables, total estimated rows, total size, and `default_collation` to the Object Explorer database header; replaced duplicate local `formatBytes` with shared `formatBytes` from `formatNumber.ts`. |

## 2. Technical Breakdown
- **Database Totals in Header:** `ObjectExplorerTree` aggregates `row_count_estimate` and `size_bytes` across `schema.namespaces[].tables` and displays them in the database metadata line (`server_version`, `default_charset`, `default_collation`, `tables`, `rows`, `size`).
- **Shared Helper Reuse:** Removed the local `formatBytes` function in `ObjectExplorerTree.tsx` in favor of `formatBytes` from `frontend/src/lib/formatNumber.ts`.

## 3. Verification & Quality Checks
- `npx tsc --noEmit` in `frontend/`: Passed with zero errors.
- `npm run build` (`tsc -b && vite build`) in `frontend/`: Passed (`✓ built in 5.82s`).
