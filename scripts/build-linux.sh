#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

VERSION="$(grep -m1 '^version = ' Cargo.toml | sed -E 's/version = "([^"]+)"/\1/')"
PKG_NAME="EvetryStudio-v${VERSION}-linux-x64"
APP_DIR="${REPO_ROOT}/dist/${PKG_NAME}"

echo "==> Building Evetry Studio frontend..."
(cd "${REPO_ROOT}/apps/evetry-studio" && bun install --frozen-lockfile && bun run build)

echo "==> Building Evetry Studio v${VERSION} (release)..."
cargo build --release --manifest-path "${REPO_ROOT}/apps/evetry-studio/src-tauri/Cargo.toml"

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR"
cp "${REPO_ROOT}/apps/evetry-studio/src-tauri/target/release/evetry-studio" "${APP_DIR}/evetry-studio"
chmod +x "${APP_DIR}/evetry-studio"

echo "==> Creating archive dist/${PKG_NAME}.tar.gz..."
tar -C "${REPO_ROOT}/dist" -czf "${REPO_ROOT}/dist/${PKG_NAME}.tar.gz" "$PKG_NAME"

echo "==> Done: ${APP_DIR}/evetry-studio"
