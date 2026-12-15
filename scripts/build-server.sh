#!/usr/bin/env bash
# Litsenziya serverini Linux uchun yig'adi: ./scripts/build-server.sh
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test -p mjfg-license -p mjfg-license-server
cargo build --release -p mjfg-license-server
echo "✅ target/release/mjfg-license-server"
