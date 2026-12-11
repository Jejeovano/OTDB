# Summary: `/migrate` Column Merge, Side-by-Side Mapping, Renaming & Auto-Increment ID Filter

## 1. Change Matrix Table

| File Path | Change Type | Impact Analysis |
|---|---|---|
| `backend/src/migration/transforms.rs` | Modified | Added `ColumnMergeRule`, `CompiledMergeRule`, `MergeProjectionSpec`, and `RowProjector::with_merges` to merge 2+ source columns into 1 target column with configurable separator and null/empty handling. |
| `backend/src/migration/planner.rs` | Modified | Added `column_renames`, `merge_rules`, `id_min`, and `id_max` to `TableMigrationSpec`; added `is_merge_output` to `PlannedColumnInfo`; added `effective_where_clause`; remapped PKs, indexes, and FKs on column/table renames and validated duplicate target column names. |
| `backend/src/migration/worker.rs` | Modified | Updated `MigrationWorker::run` to compile `merge_rules`, apply `column_renames` to `target_cols`, project merged values via `RowProjector::with_merges`, and apply `effective_where_clause` in row counting and batch reads. |
| `frontend/src/types/api.ts` | Modified | Added `ColumnMergeRule`, `id_min`, `id_max`, `column_renames`, `merge_rules`, and `is_merge_output`. |
| `frontend/src/features/migrate/TableFilterStep.tsx` | Modified | Changed `"Columns & WHERE"` / `"Hide Filters & Columns"` to `"Filters"` / `"Hide Filters"`, added `targetSchema` table suggestions, and added optional `Min ID` / `Max ID` inputs when an auto-increment column exists. |
| `frontend/src/features/migrate/MigratePage.tsx` | Modified | Passed `targetSchema` to `MappingAndSplitStep` and updated Step 2 label to `"2. Mapping, Splits & Merges"`. |
| `frontend/src/features/migrate/MappingAndSplitStep.tsx` | Modified | Replaced single-table layout with side-by-side Source vs. Target view, added target table & column renaming with `targetSchema` suggestions, and added Merge button/selection + `ColumnMergeRule` editor with live preview. |

## 2. Technical Breakdown
- **Column Merge (`N → 1`)**: Users can check 2+ source columns or click **Merge** on columns in Step 2 to create a `ColumnMergeRule` with a separator, `skip_null_or_empty`, `keep_source_columns`, and live preview. `RowProjector::with_merges` evaluates per-column transforms before joining values.
- **Side-by-Side Source & Target + Renaming**: Step 2 displays Source columns on the left and Target columns on the right, with target table/column inputs populated via `<datalist>` / `<select>` from `targetSchema`. `MigrationPlanner::build_plan` and `MigrationWorker::run` map renamed columns and tables across DDL (`CREATE TABLE`, PKs, indexes, FKs) and batched `INSERT`s.
- **Optional Auto-Increment ID Filter**: When a source table has an `is_auto_increment` column, Step 1 (`Filters`) exposes `Min ID (>=)` and `Max ID (<=)` inputs. `effective_where_clause` safely quotes the auto-increment identifier and combines the bounds with any custom `WHERE` predicate.

## 3. Verification & Quality Checks
- Backend: `cargo test --manifest-path backend/Cargo.toml` — 15 passed, 0 failed (including `test_column_merge_rule_and_projector`).
- Frontend: `npm --prefix frontend run build` (`tsc -b && vite build`) — verifying TypeScript compilation and production bundle.
