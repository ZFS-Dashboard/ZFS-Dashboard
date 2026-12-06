# ZFS Dashboard — single container with the Rust backend and the Rust/WASM frontend.
#
# Build stages (all Rust, no Node.js):
#   chef            rust toolchain + cargo-chef (dependency caching)
#   planner         computes the dependency recipe of the Cargo workspace
#   backend-builder builds the axum backend (musl, static)
#   web-builder     builds the Leptos frontend to WebAssembly (wasm-bindgen)
#   runtime         alpine:3.20 with the ZFS userland tools

# ── Stage 1: toolchain + cargo-chef ──────────────────────────────────────────
FROM rust:1.97-alpine AS chef
RUN apk add --no-cache musl-dev gcc perl make
RUN cargo install cargo-chef --version 0.1.78 --locked
WORKDIR /app

# ── Stage 2: dependency recipe ───────────────────────────────────────────────
FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY rust-backend ./rust-backend
COPY web ./web
RUN cargo chef prepare --recipe-path recipe.json

# ── Stage 3: backend ─────────────────────────────────────────────────────────
FROM chef AS backend-builder
COPY --from=planner /app/recipe.json recipe.json
# Cached layer: only rebuilt when Cargo.toml / Cargo.lock change.
RUN cargo chef cook --release --locked -p zfs-dashboard --recipe-path recipe.json

# ARG CACHEBUST: pass a new value (e.g. git commit hash) to force recompile
ARG CACHEBUST=1
RUN echo "Cache bust: $CACHEBUST"

COPY Cargo.toml Cargo.lock ./
COPY rust-backend ./rust-backend
COPY web ./web
RUN cargo build --release --locked -p zfs-dashboard

# ── Stage 4: frontend (Rust → WebAssembly) ───────────────────────────────────
FROM chef AS web-builder
RUN rustup target add wasm32-unknown-unknown
# Must match the exact `wasm-bindgen` crate version pinned in web/Cargo.toml.
RUN cargo install wasm-bindgen-cli --version 0.2.130 --locked
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --profile wasm-release --locked -p zfs-dashboard-web \
    --target wasm32-unknown-unknown --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY rust-backend ./rust-backend
COPY web ./web
RUN CARGO_TARGET_DIR=/app/target ./web/build.sh

# ── Stage 5: runtime ─────────────────────────────────────────────────────────
# alpine:3.20 ships ZFS 2.2.5 which is ABI-compatible with the 2.2.x kernel module.
# alpine:latest/edge ships ZFS 2.4.x which breaks scrub against older kernel modules.
#
# The container intentionally runs as root: the backend executes zpool/zfs/
# smartctl against /dev/zfs and the raw disks (the compose service is
# privileged), and the entrypoint migrates data from legacy host paths.
FROM alpine:3.20

RUN apk add --no-cache zfs util-linux smartmontools hdparm

COPY --from=backend-builder /app/target/release/zfs-dashboard /usr/local/bin/zfs-dashboard
COPY --from=web-builder /app/web/dist /usr/share/zfs-dashboard/web
COPY rust-backend/entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod +x /usr/local/bin/entrypoint.sh

# Data directory is /app. The legacy paths are kept around only so the
# entrypoint migration can detect and move old data on existing installations
# that upgrade to this image.
RUN mkdir -p /app /home/docker/zfs-manager /home/zfs-manager

EXPOSE 3000

ENV ZFS_API_PORT=3000
ENV RUST_LOG=info
ENV ZFS_STATIC_DIR=/usr/share/zfs-dashboard/web

WORKDIR /app

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
