<#
.SYNOPSIS
  MJ Fast Get DM'ni Windows uchun to'liq yig'adi: testlar -> native host -> o'rnatuvchi (NSIS + MSI).
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1
#>
[CmdletBinding()]
param([switch]$SkipTests)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Need($cmd, $hint) {
    if (-not (Get-Command $cmd -ErrorAction SilentlyContinue)) { throw "$cmd topilmadi. $hint" }
}
Need cargo "Rust'ni o'rnating: https://rustup.rs"
if (-not (Get-Command cargo-tauri -ErrorAction SilentlyContinue)) {
    Write-Host "[..] tauri-cli o'rnatilmoqda (bir martalik)..."
    cargo install tauri-cli --version "^2" --locked
}

if (-not $SkipTests) {
    Write-Host "[1/4] Testlar..."
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "Testlar o'tmadi" }
}

Write-Host "[2/4] Native host (release)..."
cargo build --release -p mjfg-native-host
if ($LASTEXITCODE -ne 0) { throw "Native host yig'ilmadi" }

Write-Host "[3/4] Resurslarni tayyorlash..."
$res = Join-Path $root "app\src-tauri\resources"
New-Item -ItemType Directory -Force -Path $res | Out-Null
Copy-Item "target\release\mjfg-native-host.exe" $res -Force
Copy-Item "installer\install-native-host.ps1" $res -Force
Copy-Item "installer\uninstall-native-host.ps1" $res -Force

$trust = Get-Content -Raw -Path "config\license-trust.json" | ConvertFrom-Json
if (-not $trust.server_public_keys -or -not $trust.issuer_public_keys) {
    Write-Warning "config\license-trust.json da server kaliti yo'q - obuna aktivatsiyasi ishlamaydi (OBUNA_TIZIMI.md, 3-qadam)"
}
if (-not $env:MJFG_LICENSE_SERVER) {
    Write-Warning "MJFG_LICENSE_SERVER o'rnatilmagan - standart http://127.0.0.1:8080 ishlatiladi"
}

Write-Host "[4/4] O'rnatuvchi (cargo tauri build)..."
Push-Location "app\src-tauri"
cargo tauri build
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0) { throw "Tauri build xato" }

Write-Host ""
Write-Host "[OK] Tayyor fayllar:"
Get-ChildItem "target\release\bundle" -Recurse -Include *.exe, *.msi | ForEach-Object { Write-Host "   $($_.FullName)" }
