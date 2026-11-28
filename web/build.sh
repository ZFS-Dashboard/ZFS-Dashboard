#!/bin/sh
# Build the ZFS Dashboard frontend (Rust → WebAssembly) into web/dist.
#
# Requirements: the wasm32-unknown-unknown target and wasm-bindgen-cli in the
# exact version of the `wasm-bindgen` crate (see web/Cargo.toml):
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.130 --locked
#
# Output (served by the backend from ZFS_STATIC_DIR):
#   dist/index.html
#   dist/assets/<name>-<hash>.{js,wasm,css}
set -eu

cd "$(dirname "$0")"
WORKSPACE_ROOT=$(cd .. && pwd)
TARGET_DIR=${CARGO_TARGET_DIR:-$WORKSPACE_ROOT/target}

# PROFILE=dev gives a fast, unoptimized build for local development.
PROFILE=${PROFILE:-release}
if [ "$PROFILE" = "release" ]; then
  cargo build --profile wasm-release -p zfs-dashboard-web --bin zfs-dashboard-web --target wasm32-unknown-unknown
  WASM_DIR=wasm-release
else
  cargo build -p zfs-dashboard-web --bin zfs-dashboard-web --target wasm32-unknown-unknown
  WASM_DIR=debug
fi

rm -rf dist
mkdir -p dist/assets
wasm-bindgen --target web --no-typescript --out-dir dist/pkg \
  "$TARGET_DIR/wasm32-unknown-unknown/$WASM_DIR/zfs-dashboard-web.wasm"

# Content hash (first 8 hex chars) for cache busting, like the old Vite build.
hash() { sha256sum "$1" | cut -c1-8; }

WASM="zfs-dashboard-web-$(hash dist/pkg/zfs-dashboard-web_bg.wasm).wasm"
mv dist/pkg/zfs-dashboard-web_bg.wasm "dist/assets/$WASM"
JS="zfs-dashboard-web-$(hash dist/pkg/zfs-dashboard-web.js).js"
mv dist/pkg/zfs-dashboard-web.js "dist/assets/$JS"
rm -rf dist/pkg

APP_CSS="app-$(hash style/app.css).css"
cp style/app.css "dist/assets/$APP_CSS"
MOTION_CSS="motion-$(hash style/motion.css).css"
cp style/motion.css "dist/assets/$MOTION_CSS"

sed -e "s/{{JS}}/$JS/g" -e "s/{{WASM}}/$WASM/g" \
    -e "s/{{APP_CSS}}/$APP_CSS/g" -e "s/{{MOTION_CSS}}/$MOTION_CSS/g" \
    index.html > dist/index.html

echo "Frontend built into $(pwd)/dist"
ls -la dist/assets
