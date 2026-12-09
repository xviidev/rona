#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

VERSION="$(grep -m1 '^version = ' Cargo.toml | sed -E 's/version = "([^"]+)"/\1/')"
PKG_NAME="Rona-v${VERSION}-linux-x64"
APP_DIR="${REPO_ROOT}/dist/${PKG_NAME}"

echo "==> Building Rona v${VERSION} (release)..."
cargo build --release -p rona-app

rm -rf "$APP_DIR"
mkdir -p "$APP_DIR"
cp "${REPO_ROOT}/target/release/rona-app" "${APP_DIR}/rona"
chmod +x "${APP_DIR}/rona"

echo "==> Creating archive dist/${PKG_NAME}.tar.gz..."
tar -C "${REPO_ROOT}/dist" -czf "${REPO_ROOT}/dist/${PKG_NAME}.tar.gz" "$PKG_NAME"

echo "==> Done: ${APP_DIR}/rona"
