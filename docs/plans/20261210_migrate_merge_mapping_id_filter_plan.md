# Implementation Plan: `/migrate` Column Merge, Side-by-Side Mapping, Renaming & Auto-Increment ID Filter

## 1. Goal & Acceptance Criteria (DoD)
Upgrade `/migrate` across the Rust backend and React/TypeScript frontend so users can:
1. **Merge** 2 or more source columns into 1 target column (e.g., `first_name` + `last_name` → `full_name`) with configurable separator, null/empty-skipping, `keep_source_columns` toggle, and live preview.
2. **View Source and Target side-by-side** in Step 2 (`MappingAndSplitStep`), displaying source columns alongside target columns and existing `targetSchema` tables/columns.
3. **Remap/Rename tables and columns** (e.g., `source a` / `table a` / `column c` → `target a` / `table b` / `column d`), with DDL generation (`CREATE TABLE`, PKs, indexes, FKs) and batched `INSERT`s honoring the mapped names.
4. **Filter optionally by Auto-Increment ID** (`id_min` / `id_max`) in Step 1 (`TableFilterStep`) whenever a table has an `is_auto_increment` column, safely combined with any user `WHERE` clause.

**Out of Scope:**
- Generating `ALTER TABLE` statements for pre-existing target tables when `drop_existing` is false.
- Cross-table joins during migration.

## 2. File & Component Matrix

| File Path | Change Type | Target Symbols / Components |
|---|---|---|
| `backend/src/migration/transforms.rs` | Modified | `ColumnMergeRule`, `CompiledMergeRule`, `RowProjector`, `ColumnProjectionSpec` |
| `backend/src/migration/planner.rs` | Modified | `TableMigrationSpec` (`column_renames`, `merge_rules`, `id_min`, `id_max`), `PlannedColumnInfo` (`is_merge_output`), `MigrationPlanner::build_plan`, `effective_where_clause` |
| `backend/src/migration/worker.rs` | Modified | `MigrationWorker::run` (compile `merge_rules`, map `target_cols` with `column_renames`, use `effective_where_clause`) |
| `frontend/src/types/api.ts` | Modified | `ColumnMergeRule`, `TableMigrationSpec`, `PlannedColumnInfo` |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modified | Initialize `column_renames` / `merge_rules`, target table suggestions from `targetSchema`, optional auto-increment `id_min`/`id_max` filter |
| `frontend/src/features/migrate/MigratePage.tsx` | Modified | Pass `targetSchema` to `MappingAndSplitStep`, update Step 2 label |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | Modified | Side-by-side Source vs. Target mapping table, target table/column renaming with `targetSchema` suggestions, Merge button & `ColumnMergeRule` editor with live preview |
| `frontend/src/features/migrate/PlanReviewStep.tsx` | Modified | Display merge/rename indicators in planned columns table |

## 3. Step-by-Step Execution Phases
1. **Phase 1 (Backend Transforms):** Add `ColumnMergeRule`, `CompiledMergeRule`, and extend `RowProjector` in `backend/src/migration/transforms.rs`.
2. **Phase 2 (Backend Planner & Worker):** Add `column_renames`, `merge_rules`, `id_min`, `id_max`, and `effective_where_clause` in `backend/src/migration/planner.rs`; remap PK/index/FK column & table names; update `backend/src/migration/worker.rs` to project merged/renamed columns and use `effective_where_clause`.
3. **Phase 3 (Frontend UI):** Update `frontend/src/types/api.ts`, `TableFilterStep.tsx`, `MigratePage.tsx`, `MappingAndSplitStep.tsx`, and `PlanReviewStep.tsx`.
4. **Phase 4 (Verification):** Run `cargo test` in `backend/` and `npm run build` in `frontend/`.

## 4. Risk & Compatibility Analysis
- `#[serde(default)]` on all new `TableMigrationSpec` fields preserves backwards compatibility.
- PKs/indexes/FKs are remapped on column/table rename; references to dropped source columns emit planner warnings and are omitted from DDL.
- Duplicate target column names in a single table are rejected during planning.

## 5. Verification Checklist
- `cargo test` (in `backend/`)
- `npm run build` (in `frontend/`)
