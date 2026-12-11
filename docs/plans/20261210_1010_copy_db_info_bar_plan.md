# Implementation Plan: /copy Page Database Info Bar

## 1. Goal & Acceptance Criteria (DoD)
- **Goal:** Display database-level metadata inside the Source Connection and Target Connection cards on `/copy`.
- **Acceptance Criteria:**
  - When `schemaQuery.data` (Source) or `targetSchemaQuery.data` (Target) is loaded, render a compact `DatabaseInfoBar` showing:
    - Server version (`server_version`)
    - Default charset (`default_charset ?? "—"`)
    - Default collation (`default_collation ?? "—"`)
    - Total tables count, total estimated rows (when available), and total size (via `formatBytes`, when available)
  - No duplicated JSX between Source and Target cards (shared `DatabaseInfoBar` component).
- **Out of Scope:** Backend driver changes (e.g. PostgreSQL `default_collation`).

## 2. File & Component Matrix
| File | Action | Target |
| :--- | :--- | :--- |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modify | Add `DatabaseInfoBar` component and render it in Source and Target connection cards |

## 3. Step-by-Step Execution Phases
1. **Phase 1 — UI Component:** Add `DatabaseInfoBar` helper component in `SameEngineCloneWizard.tsx` and render it in both Source and Target cards.
2. **Phase 2 — Verification:** Run `npx tsc --noEmit` and `npm run build` in `frontend/`.

## 4. Risk & Compatibility Analysis
- Long `server_version` strings (e.g. PostgreSQL full version banner) should truncate cleanly with `truncate` and `title` tooltip so the card layout stays compact.

## 5. Verification Checklist
- `npx tsc --noEmit` and `npm run build` in `frontend/` pass with zero errors.
