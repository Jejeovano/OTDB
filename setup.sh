#!/usr/bin/env bash
# OTDB (One Tool DB) - Linux / macOS Setup & Dependency Installer
# Usage:
#   ./setup.sh            # Check & install languages, dependencies, .env, and build
#   ./setup.sh --check    # Check only (no installs or file modifications)
#   ./setup.sh --skip-build

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CHECK_ONLY=false
SKIP_BUILD=false

for arg in "$@"; do
  case "$arg" in
    --check)
      CHECK_ONLY=true
      ;;
    --skip-build)
      SKIP_BUILD=true
      ;;
    -h|--help)
      echo "Usage: ./setup.sh [--check] [--skip-build]"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

step() { printf "\n==> %s\n" "$1"; }
ok()   { printf "  [OK] %s\n" "$1"; }
warn() { printf "  [WARN] %s\n" "$1"; }
err()  { printf "  [MISSING] %s\n" "$1"; }

has_cmd() { command -v "$1" >/dev/null 2>&1; }

generate_hex_key() {
  if has_cmd openssl; then
    openssl rand -hex 32
  elif has_cmd python3; then
    python3 -c 'import secrets; print(secrets.token_hex(32))'
  else
    head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n'
  fi
}

MISSING_COUNT=0

# ---------------------------------------------------------------------------
# 1. Check & Install Languages / Toolchains
# ---------------------------------------------------------------------------
step "Checking required languages and toolchains"

# Rust (rustc & cargo)
if has_cmd rustc && has_cmd cargo; then
  ok "Rust installed: $(rustc --version) | $(cargo --version)"
else
  err "Rust toolchain (rustc / cargo) not found."
  if [ "$CHECK_ONLY" = true ]; then
    MISSING_COUNT=$((MISSING_COUNT + 1))
  else
    echo "  Installing Rust via rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
    # shellcheck disable=SC1091
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    if has_cmd rustc && has_cmd cargo; then
      ok "Rust installed: $(rustc --version)"
    else
      echo "Rust installed, but rustc/cargo not in PATH. Run: source \"\$HOME/.cargo/env\"" >&2
      exit 1
    fi
  fi
fi

# Node.js & npm
if has_cmd node && has_cmd npm; then
  NODE_VER="$(node --version)"
  NODE_MAJOR="$(printf '%s' "$NODE_VER" | sed 's/^v//' | cut -d. -f1)"
  if [ "$NODE_MAJOR" -ge 18 ]; then
    ok "Node.js installed: $NODE_VER | npm v$(npm --version)"
  else
    warn "Node.js $NODE_VER found, but >= v18 is recommended."
  fi
else
  err "Node.js / npm not found."
  if [ "$CHECK_ONLY" = true ]; then
    MISSING_COUNT=$((MISSING_COUNT + 1))
  else
    OS_NAME="$(uname -s)"
    if [ "$OS_NAME" = "Darwin" ] && has_cmd brew; then
      echo "  Installing Node.js via Homebrew..."
      brew install node
    elif has_cmd apt-get; then
      echo "  Installing Node.js & npm via apt-get..."
      sudo apt-get update -y && sudo apt-get install -y nodejs npm
    elif has_cmd dnf; then
      echo "  Installing Node.js & npm via dnf..."
      sudo dnf install -y nodejs npm
    elif has_cmd pacman; then
      echo "  Installing Node.js & npm via pacman..."
      sudo pacman -Sy --noconfirm nodejs npm
    else
      echo "Node.js >= 18 is required. Install it from https://nodejs.org/ and re-run ./setup.sh." >&2
      exit 1
    fi
    ok "Node.js installed: $(node --version) | npm v$(npm --version)"
  fi
fi

# ---------------------------------------------------------------------------
# 2. Create Local Configuration & Directories
# ---------------------------------------------------------------------------
step "Checking local configuration and directories"

ENV_EXAMPLE="$REPO_ROOT/.env.example"
ENV_FILE="$REPO_ROOT/.env"

if [ -f "$ENV_FILE" ]; then
  ok ".env already exists"
elif [ "$CHECK_ONLY" = true ]; then
  err ".env not found (will be created from .env.example)"
  MISSING_COUNT=$((MISSING_COUNT + 1))
else
  if [ ! -f "$ENV_EXAMPLE" ]; then
    echo "Missing .env.example at $ENV_EXAMPLE" >&2
    exit 1
  fi
  GENERATED_KEY="$(generate_hex_key)"
  sed "s|OTDB_SECRET_KEY=\*\*\*|OTDB_SECRET_KEY=$GENERATED_KEY|" "$ENV_EXAMPLE" > "$ENV_FILE"
  ok "Created .env with a generated 256-bit OTDB_SECRET_KEY"
fi

for dir in "backend/data" "backups"; do
  FULL_DIR="$REPO_ROOT/$dir"
  if [ -d "$FULL_DIR" ]; then
    ok "Directory exists: $dir"
  elif [ "$CHECK_ONLY" = true ]; then
    warn "Directory not created yet: $dir"
  else
    mkdir -p "$FULL_DIR"
    ok "Created directory: $dir"
  fi
done

# ---------------------------------------------------------------------------
# 3. Check & Install Project Dependencies
# ---------------------------------------------------------------------------
step "Checking project dependencies"

FRONTEND_DIR="$REPO_ROOT/frontend"
if [ -d "$FRONTEND_DIR/node_modules" ]; then
  ok "Frontend node_modules already present"
elif [ "$CHECK_ONLY" = true ]; then
  err "Frontend dependencies not installed (frontend/node_modules missing)"
  MISSING_COUNT=$((MISSING_COUNT + 1))
fi

if [ "$CHECK_ONLY" = false ]; then
  (
    cd "$FRONTEND_DIR"
    if [ ! -d node_modules ]; then
      echo "  Installing frontend npm dependencies..."
      if [ -f package-lock.json ]; then
        npm ci --no-audit --no-fund
      else
        npm install --no-audit --no-fund
      fi
      ok "Frontend dependencies installed"
    else
      echo "  Verifying frontend npm dependencies..."
      npm install --no-audit --no-fund
      ok "Frontend dependencies verified"
    fi

    if [ "$SKIP_BUILD" = false ]; then
      echo "  Building frontend bundle (frontend/dist)..."
      npm run build
      ok "Frontend built successfully"
    fi
  )

  (
    cd "$REPO_ROOT/backend"
    echo "  Fetching Rust crate dependencies..."
    cargo fetch
    ok "Backend crates fetched"

    if [ "$SKIP_BUILD" = false ]; then
      echo "  Building Rust backend (cargo build)..."
      cargo build
      ok "Backend built successfully"
    fi
  )
fi

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------
step "Setup Summary"
if [ "$CHECK_ONLY" = true ]; then
  if [ "$MISSING_COUNT" -eq 0 ]; then
    ok "All checked prerequisites and files are present."
  else
    warn "$MISSING_COUNT item(s) missing. Run ./setup.sh to install and initialize."
    exit 1
  fi
else
  ok "OTDB setup complete!"
  cat <<'EOF'

  Next steps:
  1. Load .env variables and start the backend:
     set -a && . ./.env && set +a
     cd backend && cargo run

  2. (Optional dev mode) Start the frontend dev server in another terminal:
     cd frontend && npm run dev

  3. Single-server mode serves the built UI on http://localhost:8080
EOF
fi
