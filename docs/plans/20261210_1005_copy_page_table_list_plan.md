# Implementation Plan: /copy Page Table List & Metadata Columns

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Convert the "Tables to Clone" picker in `SameEngineCloneWizard.tsx` on `/copy` from a flex-wrap chip cloud into a structured, scrollable table/list view displaying table metadata.
- **Acceptance Criteria:**
  - Tables are rendered in a clean, scannable list/table with a sticky header inside a scrollable container.
  - Each row displays: selection checkbox, table name, estimated row count (`row_count_estimate` formatted with thousand separators, or `—` when `null`), table size (`size_bytes` formatted as `B`/`KB`/`MB`/`GB`/`TB`, or `—` when `null`), collation (`collation`, or `—` when `null`), and the per-table `Tx Check` toggle button.
  - Existing filtering (`tableFilter`), `Select All`, `Clear`, and `Start Clone Job` behaviors remain intact.
- **Out of Scope:** Backend driver introspection changes; `SchemaDiffPanel.tsx` table chips.

## 2. File & Component Matrix
| File | Action | Target |
| :--- | :--- | :--- |
| `frontend/src/lib/formatNumber.ts` | Modify | Add `formatBytes(bytes: number \| null \| undefined): string` helper |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modify | Replace flex-wrap table chips with a structured `<table />` list featuring Name, Rows, Size, Collation, and Tx Check columns |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — Formatting Utility:** Add `formatBytes` to `frontend/src/lib/formatNumber.ts` to convert byte counts into human-readable units (`B`, `KB`, `MB`, `GB`, `TB`), returning `—` for `null`/`undefined`.
2. **Phase 2 — Table List UI:** Update `frontend/src/features/copy/SameEngineCloneWizard.tsx` to render filtered tables in a scrollable table with a sticky header, tabular-nums alignment for row counts and sizes, graceful `—` fallbacks for `null` metadata, row click/checkbox selection, and the `Tx Check` toggle.
3. **Phase 3 — Verification:** Run TypeScript type-checking and production build in `frontend/`.

## 4. Risk & Compatibility Analysis
- **Null Metadata:** PostgreSQL and SQLite return `null` for `collation` (and SQLite returns `null` for `row_count_estimate`); rendering `—` avoids misleading `0` values.
- **API Compatibility:** Selection state continues to use `t.name`, keeping `api.startCopyJob` payloads unchanged.

## 5. Verification Checklist
- `npm run build` (and `npx tsc --noEmit`) in `frontend/` completes with zero errors.
