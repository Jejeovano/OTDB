# Summary: /copy Page Table List & Metadata Columns

## 1. Change Matrix Table
| File | Change | Impact |
| :--- | :--- | :--- |
| `frontend/src/lib/formatNumber.ts` | Modified | Added `formatBytes(bytes)` helper to format byte counts as `B`, `KB`, `MB`, `GB`, or `TB` with `—` fallback for `null`/invalid values. |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Replaced flex-wrap table chip grid with a sortable, scrollable table list showing checkbox selection, table name (with schema prefix when multiple namespaces exist), estimated row count, size, collation, and `Tx Check` toggle. |

## 2. Technical Breakdown
- **Byte Size Formatting:** `formatBytes` in `frontend/src/lib/formatNumber.ts` converts `size_bytes` from `NormalizedTable` into human-readable units (`0 B`, `KB`, `MB`, `GB`, `TB`) using `en-US` number formatting, returning `—` when `null`, `undefined`, or negative.
- **Structured Table List UI:** `SameEngineCloneWizard.tsx` now renders `filteredTables` inside a `<table />` with a sticky header (`max-h-96 overflow-auto`) and sortable columns (`Table`, `Rows`, `Size`, `Collate`), plus a header checkbox to select/deselect all visible (filtered) tables.
- **Row Interaction & Metadata Fallbacks:** Clicking a row toggles its selection; checkbox and `Tx Check` button clicks stop propagation so they act independently. Missing metadata (such as `collation` on PostgreSQL/SQLite or `row_count_estimate` on SQLite) renders `—`.

## 3. Verification & Quality Checks
- `npx tsc --noEmit` in `frontend/`: Passed with zero errors.
- `npm run build` (`tsc -b && vite build`) in `frontend/`: Passed (`✓ built in 5.12s`).
