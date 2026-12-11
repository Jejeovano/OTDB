# OTDB Milestone 3 Extension — Same-Engine Copy: Views, Functions/Procedures & Triggers Plan

> **Goal:** Add introspection and optional same-engine cloning support for **Views**, **Functions / Stored Procedures**, and **Triggers** in `/copy` (`SameEngineCloner` & `SameEngineCloneWizard`).

---

## 1. Goal & Acceptance Criteria (DoD)
- **Schema Introspection (`NormalizedSchema`):**
  - Extend `SchemaNamespace` with `views: Vec<ViewDef>`, `routines: Vec<RoutineDef>` (functions & procedures), and `triggers: Vec<TriggerDef>`.
  - Introspect views, routines, and triggers natively across `PostgresDriver`, `MySqlMariaDriver`, and `SqliteDriver` (views & triggers for SQLite).
- **Copy Options (`CopyJobConfig` & UI):**
  - Add `include_views: bool` (default `true`), `include_routines: bool` (default `false`), and `include_triggers: bool` (default `false`) to `CopyJobConfig` and expose checkboxes in `SameEngineCloneWizard.tsx` (with a selectable preview/count of detected views, routines, and triggers).
  - Execute view, routine, and trigger DDL in `SameEngineCloner` **after** tables, data, and Post-Data indexes/FKs are loaded (so triggers don't fire during bulk data load and views find all target tables).
- **Zero New Dependencies.**

---

## 2. File & Component Matrix (Excluding Test Files)

| File Path | Action | Targeted Structs, Traits & Functions |
| :--- | :--- | :--- |
| `backend/src/core/schema.rs` | Modify | Add `ViewDef`, `RoutineDef`, `TriggerDef` and add `views`, `routines`, `triggers` (with `#[serde(default)]`) to `SchemaNamespace` |
| `backend/src/drivers/postgres.rs` | Modify | Introspect `pg_views` (`pg_get_viewdef`), `pg_proc` (`pg_get_functiondef`), and `pg_trigger` (`pg_get_triggerdef`) |
| `backend/src/drivers/mysql.rs` | Modify | Introspect views (`SHOW CREATE VIEW`), routines (`SHOW CREATE FUNCTION`/`PROCEDURE`), and triggers (`SHOW CREATE TRIGGER`) |
| `backend/src/drivers/sqlite.rs` | Modify | Introspect `sqlite_master` (`type IN ('view', 'trigger')`) |
| `backend/src/copy/cloner.rs` | Modify | Add `include_views`, `include_routines`, `include_triggers` to `CopyJobConfig`; apply object DDL post-load with `DROP IF EXISTS` / `CREATE OR REPLACE` when `DropAndRecreate` |
| `frontend/src/types/api.ts` | Modify | Add `ViewDef`, `RoutineDef`, `TriggerDef` to `SchemaNamespace` and `include_views`, `include_routines`, `include_triggers` to `CopyJobConfig` |
| `frontend/src/features/copy/SameEngineCloneWizard.tsx` | Modify | Add **Include Views**, **Include Functions / Procedures**, and **Include Triggers** checkboxes with detected object counts |

---

## 3. Verification Checklist
- `cargo fmt --manifest-path backend/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings`
- `cargo test --manifest-path backend/Cargo.toml`
- `npm --prefix frontend run typecheck`
- `npm --prefix frontend run lint`
- `npm --prefix frontend run build`
