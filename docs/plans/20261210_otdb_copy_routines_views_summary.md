# OTDB Milestone 3 Extension — Views, Functions/Procedures & Triggers Copy Summary

> **Plan Reference:** `docs/plans/20261210_otdb_copy_routines_views_plan.md`

---

## 1. Change Matrix Table

| File Path | Change Type | Impact Analysis |
| :--- | :--- | :--- |
| `backend/src/core/schema.rs` | Modified | Added `ViewDef`, `RoutineDef`, `TriggerDef` and extended `SchemaNamespace` with `views`, `routines`, `triggers` |
| `backend/src/drivers/postgres.rs` | Modified | Added introspection for `pg_views` (`pg_get_viewdef`), `pg_proc` (`pg_get_functiondef`), and `pg_trigger` (`pg_get_triggerdef`) |
| `backend/src/drivers/mysql.rs` | Modified | Added introspection for views (`SHOW CREATE VIEW`), routines (`SHOW CREATE FUNCTION/PROCEDURE`), and triggers (`SHOW CREATE TRIGGER`) with `DEFINER` stripping |
| `backend/src/drivers/sqlite.rs` | Modified | Added introspection for `sqlite_master` views and triggers |
| `backend/src/copy/cloner.rs` | Modified | Added `include_views`, `include_routines`, `include_triggers` to `CopyJobConfig` and post-load DDL execution |
| `frontend/src/types/api.ts` | Modified | Added `ViewDef`, `RoutineDef`, `TriggerDef` to `SchemaNamespace` and object toggles to `CopyJobConfig` |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modified | Added **Include Views**, **Include Functions / Procedures**, and **Include Triggers** checkboxes with detected object counts |

---

## 2. Technical Breakdown

1. **Dialect-Native Object Introspection:** Each driver extracts original DDL definitions (`pg_get_viewdef`/`pg_get_functiondef`/`pg_get_triggerdef` in Postgres; `SHOW CREATE VIEW/FUNCTION/PROCEDURE/TRIGGER` with `DEFINER` stripped in MySQL/MariaDB; `sqlite_master` SQL in SQLite).
2. **Post-Load Ordering:** Routines, views, and triggers are created after tables, data, and Post-Data indexes/FKs so triggers do not fire during bulk inserts and views resolve all target tables.

---

## 3. Verification & Quality Checks

- `cargo fmt --manifest-path backend/Cargo.toml --all` — **Passed**
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings` — **Passed (0 warnings)**
- `cargo test --manifest-path backend/Cargo.toml` — **Passed (`12 passed; 0 failed`)**
- `npm --prefix frontend run typecheck` — **Passed**
- `npm --prefix frontend run lint` — **Passed**
- `npm --prefix frontend run build` — **Passed**
