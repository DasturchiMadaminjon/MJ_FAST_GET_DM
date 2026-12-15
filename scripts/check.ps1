# Commit/push oldidan to'liq tekshiruv (Windows).
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
cargo fmt --all -- --check;                          if ($LASTEXITCODE) { throw "format" }
cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE) { throw "clippy" }
cargo test --workspace;                               if ($LASTEXITCODE) { throw "test" }
Write-Host "[OK] Hammasi joyida (sirlar skani uchun: git bash'da scripts/check-secrets.sh)"
