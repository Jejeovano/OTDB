# Post-Task Summary: Manual Per-Table Copy on Compare Page

## 1. Change Matrix
| File Path | Type of Change | Impact Analysis |
| :--- | :--- | :--- |
| `frontend/src/features/compare/ComparePage.tsx` | Modified | Added `Actions` column with per-table **Copy** button (guarded against read-only targets) and `ManualTableCopyModal` supporting same-engine (`api.startCopyJob`) and cross-engine (`api.startMigrationJob`) single-table transfers |

## 2. Technical Breakdown
- **Per-Table Copy Action:** Each table row with `source !== null` renders a **Copy** button in the `Actions` column (`e.stopPropagation()` prevents toggling row expansion). Targets marked `is_read_only` disable the button with a lock icon and tooltip.
- **ManualTableCopyModal:** Displays Source/Target connection & database, target table name, and Source row estimate. Same-engine (including MySQL ↔ MariaDB) allows choosing `CopyMode` (`schema_and_data`, `schema_only`, `data_only`) and `CopyConflictPolicy` (`drop_and_recreate`, `truncate_and_load`, `fail_if_exists`); cross-engine provides a `drop_existing` toggle and launches `api.startMigrationJob`.
- **Job Feedback:** Displays the started Job ID with **Close & Refresh** and **View in Jobs & History** actions.

## 3. Verification & Quality Checks
- `cd frontend; npx tsc --noEmit` — passed with 0 errors.
- `cd frontend; npm run build` (`tsc -b && vite build`) — passed, built 1707 modules cleanly in 5.68s.
