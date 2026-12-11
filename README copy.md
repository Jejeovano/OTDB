# OTDB — One Tool DB

> **Self-hosted, open-core visual database management, SQL client, schema diff, and cross-engine migration platform** — built with **Rust (Axum)** and **React 19 (TypeScript)**.  
> A modern, lightweight, self-hosted alternative to phpMyAdmin, Adminer, and heavy desktop database GUIs for **PostgreSQL**, **MySQL**, **MariaDB**, and **SQLite**.

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)
[![Backend](https://img.shields.io/badge/Backend-Rust%20%2B%20Axum-orange.svg)](backend/Cargo.toml)
[![Frontend](https://img.shields.io/badge/Frontend-React%2019%20%2B%20TypeScript-61dafb.svg)](frontend/package.json)
[![Databases](https://img.shields.io/badge/Engines-PostgreSQL%20%7C%20MySQL%20%7C%20MariaDB%20%7C%20SQLite-4169e1.svg)](#supported-database-engines)
[![PRs Welcome](https://img.shields.io/badge/PRs-Welcome-brightgreen.svg)](#contributing)

---

## Why OTDB?

Database teams often juggle separate tools for querying, schema inspection, cross-table search, and engine-to-engine migrations. **OTDB** unifies them into a single, fast, self-hosted web workbench:

- **Cross-Engine Intelligence** — Migrate schemas and data between PostgreSQL, MySQL, MariaDB, and SQLite with topological FK ordering, 3-tier type mapping, column transforms, and charset narrowing detection.
- **Zero-Trust Credential Vault** — Connection secrets and SSH keys are encrypted at rest with **AES-256-GCM** and zeroized in memory (`zeroize`).
- **Safe by Default** — Per-connection `is_read_only` guards, SQL AST inspection (`sqlparser`), and destructive-statement confirmation gates protect production databases.
- **Real-Time Observability** — Background migration and clone jobs stream live progress over **Server-Sent Events (SSE)** with resumable keyset checkpoints.
- **Zero External Infrastructure** — Embedded SQLite (`otdb_meta.db` in WAL mode) stores connections, snippets, query history, presets, and job checkpoints.

---

## Vision, Mission & Goals

### Vision
To become the unified, zero-bloat, self-hosted control plane for every database workflow—replacing fragmented desktop GUIs, ad-hoc CLI migration scripts, and legacy web admin panels.

### Mission
Empower developers, DBAs, and data teams with a fast, memory-safe (**Rust**), and intuitive (**React**) open-core workbench that makes cross-engine database management, schema diffing, querying, and data migration safe and accessible from any browser.

### Project Goals
- **One Tool for All Workflows**: Unify SQL querying, inline grid editing, cross-table search, schema diffing, and cross-engine migration into a single self-hosted server.
- **Security & Safety First**: Protect production data by default with AES-256-GCM secret encryption, SSH/TLS tunneling, read-only session locks, and SQL AST guardrails.
- **Frictionless Cross-Engine Migration**: Remove manual guesswork from PostgreSQL ↔ MySQL ↔ MariaDB ↔ SQLite migrations using visual type mapping, column transforms, and resumable checkpoints.
- **Modular & Extensible**: Keep driver and migration traits clean so contributors can easily add new database engines, dialect rules, and integrations.

---

## Core Features

### Connections & Object Explorer
- **Multi-Engine Support**: Connect to **PostgreSQL**, **MySQL**, **MariaDB**, and **SQLite** from one unified workspace.
- **Secure Connectivity**: Built-in **SSH tunneling** (`russh`) and **SSL/TLS** (`rustls`) support.
- **Schema & Object Management**: Inspect databases, schemas, tables, columns, indexes, and foreign keys; create, drop, truncate, or empty databases and rename/truncate/drop tables or reset auto-increment counters.
- **Read-Only Locks**: Toggle read-only mode per connection to block mutating queries at both the API and session levels.

### Cross-Engine Migration
- **Selective Filtering**: Pick specific tables, columns, and custom `WHERE` row filters.
- **3-Tier Type Mapper & Transforms**: Automatic cross-engine type mapping with reusable presets and per-column overrides, plus column splitting (Delimiter, UTF-8 Slice, Regex) and data transforms (`trim`, `lower`, `upper`, zero-date to `NULL`, NUL-byte stripping).
- **Dependency-Safe Execution**: Topological foreign-key ordering, post-load index/FK creation, and resumable batched keyset checkpoints.

### Same-Engine Copy & Schema Diff
- **Clone Wizard**: Duplicate databases within the same engine (`SCHEMA_AND_DATA`, `SCHEMA_ONLY`, `DATA_ONLY`) with configurable target strategies (`FAIL_IF_EXISTS`, `DROP_AND_RECREATE`, `TRUNCATE_AND_LOAD`).
- **Side-by-Side Schema Diff**: Compare two schemas and generate `CREATE` / `ALTER` DDL scripts.

### SQL Workspace & Inline Data Grid
- **Multi-Tab Editor**: Powered by **CodeMirror 6** with SQL syntax highlighting, saved snippets, and persistent query history.
- **Virtualized Data Grid**: Smoothly browse large result sets (`@tanstack/react-table` + `@tanstack/react-virtual`), edit primary-key-backed rows inline with live **DML SQL preview**, and export results to `.csv` or `.json`.
- **Destructive Action Gate**: Explicit confirmation modal before running `DROP`, `TRUNCATE`, `DELETE`, or `ALTER` statements.

### Magic Query (Cross-Table Search)
- Search across **any or all tables** in a database simultaneously (inspired by phpMyAdmin's database search).
- Supports `any_word`, `all_words`, `exact_phrase`, `exact_match`, and `regex` modes, case-sensitivity toggles, column-name filters, per-table match counts, and interactive result previews.

### Advanced SQL Query Builder
- Visual **foreign-key-guided** multi-table query builder with automatic join discovery and `UNION` / `INTERSECT` / `EXCEPT` query blocks.

### Jobs & History
- Monitor active and historical migration/clone jobs in real time via SSE, with support for cancelling and resuming from checkpoints.

---

## Architecture & Tech Stack

```mermaid
flowchart LR
    Browser["Browser UI (React 19 + Vite)"] -->|REST + SSE| Axum["Axum Backend (Rust / Tokio)"]
    Axum --> Security["Security Layer (AES-256-GCM, SSH Tunnel, SQL Guard)"]
    Axum --> Engine["Migration, Clone, Diff & Query Engines"]
    Axum --> MetaDB[("Embedded SQLite: otdb_meta.db")]
    Engine --> Targets[("PostgreSQL / MySQL / MariaDB / SQLite")]
```

| Layer | Technologies |
| :--- | :--- |
| **Backend** | Rust 2021, `axum` 0.8, `tokio` 1.43, `tower` / `tower-http` (CORS, compression, static serving, tracing) |
| **Database Drivers** | `sqlx` 0.8 (PostgreSQL, MySQL/MariaDB, SQLite with `rustls`), `csv`, `serde_json` |
| **SQL & Data Engine** | `sqlparser` 0.53 (AST inspection & guardrails), `regex`, `chrono`, `rust_decimal`, `uuid` |
| **Security & Crypto** | `aes-gcm` 0.10, `sha2`, `hmac`, `zeroize`, `russh` / `russh-keys` 0.49 (SSH tunnels) |
| **Frontend** | React 19, TypeScript 5.7, Vite 6, Tailwind CSS v4, `react-router` v7, `lucide-react` |
| **Data & Editor UI** | `@tanstack/react-query` v5, `@tanstack/react-table` v8, `@tanstack/react-virtual` v3, CodeMirror 6 (`@uiw/react-codemirror`) |
| **Metadata Store** | Embedded SQLite (`otdb_meta.db`) in WAL mode |

---

## Supported Database Engines

| Engine | Query & Grid | Schema Introspection | Cross-Engine Migration | Same-Engine Clone & Diff |
| :--- | :---: | :---: | :---: | :---: |
| **PostgreSQL** | ✅ | ✅ | ✅ | ✅ |
| **MySQL** | ✅ | ✅ | ✅ | ✅ |
| **MariaDB** | ✅ | ✅ | ✅ | ✅ |
| **SQLite** | ✅ | ✅ | ✅ | ✅ |

---

## Step-by-Step Installation & Running

### Prerequisites

- **Rust toolchain** (`rustc` and `cargo` — stable)
- **Node.js** (`>= 18`) and **npm**
- **Git**

---

### Option A: Automated Setup (Recommended)

The repository includes OS-specific setup scripts that verify/install Rust and Node.js, generate a random 32-byte `OTDB_SECRET_KEY` in `.env`, create `./data`, and install backend & frontend dependencies.

1. **Clone the repository:**
   ```bash
   git clone https://github.com/Jejeovano/OTDB.git
   cd OTDB
   ```

2. **Run the setup script for your OS:**
   - **Windows (PowerShell):**
     ```powershell
     .\setup.ps1
     ```
   - **Linux / macOS:**
     ```bash
     chmod +x setup.sh && ./setup.sh
     ```

   > **Useful flags:**
   > - Check prerequisites without modifying files: `.\setup.ps1 -CheckOnly` (Windows) or `./setup.sh --check` (Linux/macOS)
   > - Skip building release/production bundles: `.\setup.ps1 -SkipBuild` or `./setup.sh --skip-build`

---

### Option B: Manual Step-by-Step Setup

1. **Clone the repository:**
   ```bash
   git clone https://github.com/Jejeovano/OTDB.git
   cd OTDB
   ```

2. **Create and configure `.env`:**
   ```bash
   # Linux / macOS
   cp .env.example .env

   # Windows PowerShell
   Copy-Item .env.example .env
   ```
   Open `.env` and set `OTDB_SECRET_KEY` to a 64-character hex string or 32-byte base64 key. You can generate one with:
   ```bash
   # OpenSSL (Linux/macOS/Git Bash)
   openssl rand -hex 32
   ```
   ```powershell
   # PowerShell
   -join ((1..32) | ForEach-Object { '{0:x2}' -f (Get-Random -Maximum 256) })
   ```

3. **Install frontend dependencies:**
   ```bash
   cd frontend
   npm install
   ```

4. **Run the application** using either **Development Mode** or **Single-Server Mode** below.

---

### Running the Application

#### Mode 1: Development Mode (Hot Reload)

Run the backend and frontend in two separate terminals:

**Terminal 1 — Backend API (`http://127.0.0.1:8080`):**
```bash
cd backend
cargo run
```

**Terminal 2 — Frontend Vite Dev Server (`http://localhost:5173`):**
```bash
cd frontend
npm run dev
```
Vite automatically proxies `/api/*` requests to `http://127.0.0.1:8080`. Open **http://localhost:5173** in your browser.

#### Mode 2: Single-Server Mode (Production Bundle)

Build the frontend static bundle and let the Rust backend serve both the API and UI on port `8080`:

```bash
# 1. Build frontend assets into frontend/dist
cd frontend
npm run build

# 2. Start the backend server (from backend/)
cd ../backend
cargo run --release
```
Open **http://localhost:8080** in your browser.

---

## Environment Variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `OTDB_SECRET_KEY` | Ephemeral dev key (warned) | 64-char hex, 32-byte base64, or `>=16`-char passphrase for **AES-256-GCM** credential encryption. **Always set in production.** |
| `OTDB_DATA_DIR` | `./data` | Directory where `otdb_meta.db` and local metadata files are stored. |
| `OTDB_BIND_ADDR` | `0.0.0.0:8080` | Host and port the Axum server binds to. |
| `OTDB_STATIC_DIR` | `../frontend/dist` | Path to built frontend assets served in single-server mode. |
| `RUST_LOG` | `info,otdb_server=debug` | Log level filter for `tracing-subscriber`. |

---

## Project Structure

```text
OTDB/
├── backend/
│   ├── Cargo.toml              # Rust dependencies & release profile
│   └── src/
│       ├── api/                # Axum REST & SSE route handlers
│       ├── copy/               # Same-engine cloner & schema diff generator
│       ├── core/               # NormalizedSchema IR, CanonicalValue, identifiers
│       ├── db/                 # SQLite metadata store & repositories
│       ├── drivers/            # PostgreSQL, MySQL/MariaDB, SQLite drivers
│       ├── jobs/               # Background job manager & SSE event hub
│       ├── migration/          # Planner, topo sort, type mapper, transforms, worker
│       ├── query/              # SQL executor, exporter, Magic Query search
│       └── security/           # AES-256-GCM crypto, SSH tunnel, read-only & SQL guards
├── frontend/
│   ├── package.json            # React 19, Vite, Tailwind CSS v4, TanStack, CodeMirror 6
│   └── src/
│       ├── components/         # AppShell & shared layout components
│       ├── features/           # Connections, Copy, Jobs, Migrate, SQL/Magic/Advanced Query
│       ├── hooks/              # SSE job event hooks
│       └── lib/                # API client & utilities
├── .env.example                # Environment variable template
├── setup.ps1                   # Windows automated setup script
├── setup.sh                    # Linux / macOS automated setup script
├── NOTICE                      # Attribution & copyright notice (Apache 2.0 §4d)
└── LICENSE                     # Apache License 2.0
```

---

## Verification & Quality Checks

Run these commands to verify the backend and frontend builds:

```bash
# Backend checks
cd backend
cargo check
cargo test

# Frontend checks
cd ../frontend
npm run typecheck
npm run lint
npm run build
```

---

## Current Status, Limitations & Possible Bugs

> **Early-Stage Notice (`v0.1.0`):** OTDB is under active development. Always **back up production databases** before running cross-engine migrations, schema diffs, or destructive DDL operations.

- **4 Supported Engines (For Now):** OTDB currently supports **PostgreSQL**, **MySQL**, **MariaDB**, and **SQLite**. Other databases are not yet supported.
- **Edge Cases & Possible Bugs:**
  - **Exotic / Vendor-Specific Types:** Custom types (e.g., PostgreSQL arrays/enums/PostGIS types, MySQL `SET`/`ENUM`, or vendor-specific collations) may require manual type overrides during cross-engine migration.
  - **Complex Database Objects:** Views, stored procedures, triggers, and complex check constraints are not automatically translated across different SQL dialects.
  - **Large Datasets & Network/SSH Edge Cases:** Long-running migrations over unstable SSH tunnels or unusual cloud SSL/TLS setups may encounter timeouts or driver-specific quirks.
  - **SQL Parser Dialect Quirks:** Some engine-specific SQL syntax extensions may behave differently under `sqlparser` AST inspection.

Found a bug or edge case? Please [open an issue](https://github.com/Jejeovano/OTDB/issues) with your OS, database engine + version, steps to reproduce, and any relevant logs.

---

## Roadmap

We plan to grow OTDB well beyond its initial 4 engines:

- **More Database Engines:** Planned support for **Microsoft SQL Server (MSSQL)**, **ClickHouse**, **DuckDB**, **CockroachDB**, **Oracle**, and **NoSQL** adapters (e.g., **Redis**, **MongoDB**).
- **Backup & Restore Engine:** Scheduled compressed backups (`.sql.gz` and `.otdb.tar.gz`), retention policies, and manifest-verified live restores.
- **Data Integrity Rechecks:** Chunked BLAKE3 checksum verification between source and target tables after migration.
- **Container & Cloud Packaging:** Official **Docker** / **Docker Compose** images and single-binary release artifacts.

---

## Contributing

Contributions of all kinds are welcome—whether you write **Rust**, **TypeScript/React**, design UI/UX, test against different database versions, or improve documentation!

### Ways You Can Help
- **Add a Database Driver:** Help expand OTDB beyond PostgreSQL, MySQL, MariaDB, and SQLite.
- **Report Bugs & Edge Cases:** Test migrations, Magic Query, and SQL editing on real-world schemas and share feedback.
- **Improve Type Mapping & SQL Dialect Support:** Refine cross-engine DDL generation and edge-case transforms.
- **Enhance UI/UX & Docs:** Improve accessibility, keyboard shortcuts, and guides.

### Quick Contribution Flow
1. **Fork** the repository and create a feature branch (`git checkout -b feat/your-feature`).
2. Make your changes and run the [verification checks](#verification--quality-checks) (`cargo check`, `cargo test`, `npm run typecheck`, `npm run lint`, `npm run build`).
3. **Open a Pull Request** describing what changed and how you tested it.

If you find OTDB useful, consider giving the repository a **Star** ⭐ on GitHub to help more developers discover the project!

---

## License & Attribution

Licensed under the [Apache License, Version 2.0](LICENSE) — see [NOTICE](NOTICE) for required attribution notices.

> **Community Note:** If you fork, self-host, or build upon this project, please keep attribution to **OTDB (One Tool DB)** and avoid simply rebranding the project as your own.
