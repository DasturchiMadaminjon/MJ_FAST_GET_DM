#!/usr/bin/env bash
# Commit/push oldidan to'liq tekshiruv: format, lint, testlar, sirlar.
set -euo pipefail
cd "$(dirname "$0")/.."
echo "[1/4] Format..."; cargo fmt --all -- --check
echo "[2/4] Clippy...";  cargo clippy --workspace --all-targets -- -D warnings
echo "[3/4] Testlar..."; cargo test --workspace
echo "[4/4] Sirlar...";  ./scripts/check-secrets.sh
echo "✅ Hammasi joyida"
