<div align="center">
  <img src="assets/image/icon.png" alt="OTDB — One Tool Database Icon" width="96" />
  <h1>OTDB — One Tool Database</h1>
</div>

> **Self-hosted, open-core visual database management, SQL client, schema diff, and cross-engine migration platform** — built with **Rust (Axum)** and **React 19 (TypeScript)**.  
> A modern, lightweight, self-hosted alternative to phpMyAdmin, Adminer, and heavy desktop database GUIs for **PostgreSQL**, **MySQL**, **MariaDB**, and **SQLite**.

[![License](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](LICENSE)
[![Backend](https://img.shields.io/badge/Backend-Rust%20%2B%20Axum-orange.svg)](backend/Cargo.toml)
[![Frontend](https://img.shields.io/badge/Frontend-React%2019%20%2B%20TypeScript-61dafb.svg)](frontend/package.json)
[![Databases](https://img.shields.io/badge/Engines-PostgreSQL%20%7C%20MySQL%20%7C%20MariaDB%20%7C%20SQLite-4169e1.svg)](#supported-database-engines)
[![PRs Welcome](https://img.shields.io/badge/PRs-Welcome-brightgreen.svg)](#contributing)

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
Or with auto-reload on Rust file changes (install once via `cargo install cargo-watch`):
```bash
cd backend
cargo watch -x run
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
