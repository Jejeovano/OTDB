# Summary: /copy Page Database Info Bar

## 1. Change Matrix Table
| File | Change | Impact |
| :--- | :--- | :--- |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Added shared `DatabaseInfoBar` component rendered inside both Source and Target connection cards. |

## 2. Technical Breakdown
- **Shared `DatabaseInfoBar` Component:** Aggregates table count, total estimated rows (`row_count_estimate`), and total size (`size_bytes` via `formatBytes`) across `schema.namespaces`, and displays `server_version`, `default_charset`, and `default_collation` with `—` fallbacks for `null` values and `truncate` + `title` tooltips for long version/collation strings.
- **DRY Rendering:** Both Source (`schemaQuery.data`) and Target (`targetSchemaQuery.data`) cards reuse `DatabaseInfoBar`.

## 3. Verification & Quality Checks
- `npx tsc --noEmit` in `frontend/`: Passed with zero errors.
- `npm run build` (`tsc -b && vite build`) in `frontend/`: Passed (`✓ built in 5.03s`).
