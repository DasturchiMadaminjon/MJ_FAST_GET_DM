#!/usr/bin/env bash
# Ishlab chiqish rejimi: ./scripts/dev.sh
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p mjfg-native-host
cd app/src-tauri && cargo tauri dev
