# Implementation Plan: Magic Query (Cross-Table Database Search)

## 1. Goal & Acceptance Criteria (Definition of Done)

Add a **Magic Query** menu item directly below **SQL Query** in the primary sidebar navigation, backed by a phpMyAdmin-style cross-table database search workspace that lets users find values across any or all tables in a selected database connection.

### Acceptance Criteria
1. **Sidebar Navigation**:
   - A new menu item labeled **Magic Query** (`shortLabel: "Magic"`, route `/magic-query`) appears immediately below **SQL Query** (`/query`) and above **Advanced SQL Query** (`/advanced-query`) in `AppShell.tsx`.
2. **Database & Table Selection**:
   - Users can select any saved connection and switch the target database (when `available_databases` is populated, e.g. MySQL/MariaDB/PostgreSQL).
   - Displays all introspected tables for the selected database with a filter input, **Select All** / **Clear All** toggles, and per-table checkboxes (all tables selected by default, mirroring phpMyAdmin).
   - Optional column-name filter (e.g., search all columns or only columns matching a pattern/type).
3. **phpMyAdmin-Style Search Options**:
   - Search input (`query` text).
   - Match mode selector:
     - **At least one of the words** (`any_word`)
     - **All of the words** (`all_words`)
     - **Exact phrase** (`exact_phrase` / `LIKE %phrase%` or exact equality toggle)
     - **Regular expression** (`regex`)
   - Case-sensitivity toggle (`case_sensitive`, default `false`).
   - Configurable per-table preview row limit (default `100`, bounded `1`–`1000`).
4. **Backend Cross-Table Search (`POST /api/query/magic-search`)**:
   - Opens a single `ConnectedDriver` session (preserving SSH tunnel and `database_name` override) and searches each selected table safely.
   - Uses `quote_ident` / `quote_qualified` and escaped string literals per `EngineKind` (`postgres`, `mysql`, `mariadb`, `sqlite`) to prevent SQL injection and syntax errors on `%`, `_`, `\`, and `'`.
   - Returns per-table match counts (`match_count`), `generated_sql` (`SELECT * FROM ... WHERE ... LIMIT ...`), and any per-table error without aborting the remaining tables.
5. **Results & Data Grid Integration**:
   - Displays a summary header (total matches, tables matched / searched, duration in ms) and a list of matched tables sorted by match count (with a toggle to show/hide 0-match tables).
   - Clicking any matched table executes its `generated_sql` via `POST /api/query/execute` and renders the matching rows in `DataGridPanel` (supporting sorting, filtering, inline PK-backed editing, and CSV/JSON export), plus an **Open in SQL Query** button that navigates to `/query?connectionId=...&database=...&sql=...`.
6. **Out of Scope**:
   - Cross-connection search (searching multiple connections simultaneously).
   - Global search-and-replace across tables (can be done per-table via `DataGridPanel` inline edit or SQL Query).

---

## 2. File & Component Matrix

| File | Action | Target Symbols / Purpose |
| :--- | :--- | :--- |
| `backend/src/query/mod.rs` | Modified | Export `pub mod magic_search;` |
| `backend/src/query/magic_search.rs` | Added | `MagicSearchRequest`, `MagicSearchMode`, `MagicSearchTableTarget`, `MagicSearchTableResult`, `MagicSearchResponse`, `run_magic_search`, dialect-safe `WHERE` builder (`postgres`, `mysql`, `mariadb`, `sqlite`) |
| `backend/src/api/query.rs` | Modified | Add `magic_search` Axum handler |
| `backend/src/api/mod.rs` | Modified | Register `POST /api/query/magic-search` route |
| `frontend/src/types/api.ts` | Modified | Add `MagicSearchMode`, `MagicSearchRequest`, `MagicSearchTableResult`, `MagicSearchResponse` types |
| `frontend/src/lib/apiClient.ts` | Modified | Add `api.magicSearch` client method |
| `frontend/src/components/layout/AppShell.tsx` | Modified | Insert **Magic Query** (`/magic-query`) in `navItems` directly below **SQL Query** |
| `frontend/src/main.tsx` | Modified | Register `<Route path="/magic-query" element={<MagicQueryPage />} />` |
| `frontend/src/features/query/MagicQueryPage.tsx` | Added | Full phpMyAdmin-style cross-table search UI, table checklist, match options, matched-table summary, and `DataGridPanel` integration |

---

## 3. Step-by-Step Execution Phases

### Phase 1: Backend Cross-Table Search Engine (`magic_search`)
1. Create `backend/src/query/magic_search.rs`:
   - Define `MagicSearchMode` (`AnyWord`, `AllWords`, `ExactPhrase`, `ExactMatch`, `Regex`), `MagicSearchRequest`, `MagicSearchTableTarget`, `MagicSearchTableResult`, and `MagicSearchResponse`.
   - Implement dialect-aware predicate generation using `quote_ident` and `quote_qualified`:
     - **PostgreSQL**: `CAST("col" AS TEXT) ILIKE '%...%' ESCAPE '\'` (or `LIKE` when `case_sensitive`), regex via `~*` / `~`.
     - **MySQL / MariaDB**: `LOWER(CAST(\`col\` AS CHAR)) LIKE LOWER('%...%') ESCAPE '\\'` (or `BINARY CAST(\`col\` AS CHAR) LIKE ...` when `case_sensitive`), regex via `REGEXP` / `REGEXP BINARY`.
     - **SQLite**: `LOWER(CAST("col" AS TEXT)) LIKE LOWER('%...%') ESCAPE '\'` (or `CAST("col" AS TEXT) GLOB '*...*'` / `INSTR` for case-sensitive), regex via `REGEXP` with graceful per-table error fallback if not loaded.
   - Skip binary/blob-only columns unless no text/scalar columns exist, or cast safely per engine so `COUNT(*)` does not fail on non-text types (integers, dates, UUIDs, booleans).
   - Connect once via `state.drivers.connect(&resolved)`, iterate through requested tables, run `SELECT COUNT(*) AS match_count FROM ... WHERE ...`, and collect `MagicSearchTableResult` entries (including `generated_sql` with `LIMIT`).
2. Export `magic_search` in `backend/src/query/mod.rs`.
3. Add `magic_search` handler in `backend/src/api/query.rs` and mount `POST /api/query/magic-search` in `backend/src/api/mod.rs`.

### Phase 2: Frontend API Contract & Navigation
1. Add TypeScript interfaces (`MagicSearchMode`, `MagicSearchRequest`, `MagicSearchTableResult`, `MagicSearchResponse`) to `frontend/src/types/api.ts`.
2. Add `api.magicSearch` to `frontend/src/lib/apiClient.ts`.
3. Add `{ to: "/magic-query", label: "Magic Query", shortLabel: "Magic", icon: Sparkles }` to `navItems` in `frontend/src/components/layout/AppShell.tsx` directly below **SQL Query**.
4. Register `/magic-query` route in `frontend/src/main.tsx`.

### Phase 3: Magic Query UI (`MagicQueryPage.tsx`)
1. Build `frontend/src/features/query/MagicQueryPage.tsx`:
   - Top toolbar: Connection selector, Database selector (when `available_databases` > 0), read-only badge, and **Open in SQL Query** button when a matched table is active.
   - Left/top search configuration panel:
     - Search term input + Enter-to-search shortcut.
     - Match mode radio/select (`At least one of the words`, `All of the words`, `Exact phrase`, `Exact match`, `Regular expression`), Case-sensitive checkbox, Row preview limit (`100` default).
     - Table checklist from `schema.namespaces` with quick search filter, **Select All** / **Clear All**, and column count badges.
   - Results workspace:
     - Matched tables list showing `table`, `schema`, `match_count` badge, and per-table error tooltip if any.
     - Auto-selects the first table with `match_count > 0` and loads its rows via `api.executeQuery` into `DataGridPanel` (with `editableTable`, CSV/JSON export, and DML preview/commit support).

### Phase 4: Verification & Documentation Sync
1. Run backend & frontend checks (`cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `npx tsc --noEmit`, `npm run lint`, `npm run build`).
2. Update `.agents/` documentation files and write completion summary to `docs/plans/20261209_magic_query_summary.md`.

---

## 4. Risk & Compatibility Analysis

- **SQL Injection / Special Characters**: User search terms containing `'`, `\`, `%`, or `_` could break queries or act as unintended wildcards. Mitigation: Escape `\`, `%`, `_` for `LIKE` with explicit `ESCAPE` clause, and escape `'` (`''`) in string literals.
- **Large Databases / Many Tables**: Searching 100+ tables sequentially could take several seconds. Mitigation: Run `COUNT(*)` only during the search phase, only fetch row data when a matched table is clicked, and enforce a reasonable table count / per-query row limit.
- **SQLite `REGEXP` Support**: SQLite does not register a `REGEXP` function by default unless loaded. Mitigation: Catch per-table errors gracefully in `MagicSearchTableResult.error` so other modes and tables continue unaffected, and note this in the UI if triggered.
- **Non-Text Columns (JSON, UUID, Integer, Timestamp)**: `LIKE` on non-text columns fails in PostgreSQL without `CAST(col AS TEXT)`. Mitigation: Always cast columns to `TEXT` (PostgreSQL/SQLite) or `CHAR` (MySQL/MariaDB) in generated predicates.

---

## 5. Verification Checklist

- **Backend**:
  - `cargo fmt --check` (in `backend/`)
  - `cargo clippy --all-targets` (in `backend/`)
  - `cargo test` (in `backend/`, including unit tests for `magic_search` predicate builder & escaping across all 4 engines)
- **Frontend**:
  - `npx tsc --noEmit` (in `frontend/`)
  - `npm run lint` (in `frontend/`)
  - `npm run build` (in `frontend/`)
- **Manual / UI**:
  - Verify **Magic Query** appears directly below **SQL Query** in the sidebar.
  - Select a database, search across multiple tables, inspect match counts, view matched rows in `DataGridPanel`, and click **Open in SQL Query**.
