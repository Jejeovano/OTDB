# Implementation Plan: Manual Per-Table Copy on Compare Page

## 1. Goal & Acceptance Criteria (DoD)
Add a **Copy** action button on each table row in `frontend/src/features/compare/ComparePage.tsx` (for any table present in Source) that opens a confirmation modal and launches a single-table copy/migration job from Source to Target.

### Acceptance Criteria
- **Row Action Button:** Each table row with `source !== null` displays a **Copy** button in an `Actions` column (`e.stopPropagation()` so it does not toggle row expansion). Disabled with a tooltip if the Target connection is marked `is_read_only`.
- **Confirmation & Options Modal:** Clicking **Copy** opens a compact modal showing:
  - Source → Target connection/database and target table name (plus Source row estimate).
  - **Mode** (`Schema & Data`, `Schema Only`, `Data Only`).
  - **Conflict Policy** (`Drop & Recreate`, `Truncate & Load`, `Fail if Exists`) with a destructive-action warning when overwriting target data/schema.
- **Same-Engine & Cross-Engine Support:**
  - Same-engine (including MySQL ↔ MariaDB): calls `api.startCopyJob` with `tables: [tableName]`.
  - Cross-engine: calls `api.startMigrationJob` with `include_tables: [tableName]`.
- **Job Feedback:** On launch, displays the created Job ID with a **View Job** button (navigating to `/jobs`) and a **Refresh Compare** button.

## 2. File & Component Matrix
| File Path | Action | Target / Responsibility |
| :--- | :--- | :--- |
| `frontend/src/features/compare/ComparePage.tsx` | Modify | Add `Actions` column with per-table **Copy** button, read-only guard, and `ManualTableCopyModal` launching `api.startCopyJob` / `api.startMigrationJob` |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Row Action & Modal:** Add the `Actions` column and `ManualTableCopyModal` state/UI to `ComparePage.tsx`.
2. **Phase 2 — Verification:** Run `cd frontend; npx tsc --noEmit` and `cd frontend; npm run build`.

## 4. Risk & Compatibility Analysis
- **Accidental Overwrites:** Mitigated by requiring confirmation in the modal with explicit conflict policy selection.
- **Read-Only Targets:** Guarded in the UI (`disabled` when `targetConn.is_read_only`) and enforced by the backend.

## 5. Verification Checklist
- `cd frontend; npx tsc --noEmit` — zero TypeScript errors.
- `cd frontend; npm run build` — clean Vite production bundle.
