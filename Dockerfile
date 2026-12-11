# Stage 1: Build React + TypeScript SPA
FROM node:22-alpine AS frontend-builder
WORKDIR /app/frontend
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

# Stage 2: Build Rust Axum Server
FROM rust:1.85-bookworm AS backend-builder
WORKDIR /app/backend
COPY backend/Cargo.toml backend/Cargo.lock ./
RUN mkdir src && echo "fn main() {}" > src/main.rs && cargo build --release && rm -rf src
COPY backend/ ./
RUN cargo build --release --locked

# Stage 3: Minimal Non-Root Runtime
FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
RUN groupadd -r otdb && useradd -r -g otdb -m -d /home/otdb otdb

WORKDIR /app
COPY --from=backend-builder /app/backend/target/release/otdb-server /usr/local/bin/otdb-server
COPY --from=frontend-builder /app/frontend/dist /app/static

RUN mkdir -p /data/backups && chown -R otdb:otdb /data /app
USER otdb

ENV OTDB_BIND_ADDR=0.0.0.0:8080 \
    OTDB_DATA_DIR=/data \
    OTDB_STATIC_DIR=/app/static \
    RUST_LOG=info

EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

ENTRYPOINT ["/usr/local/bin/otdb-server"]
