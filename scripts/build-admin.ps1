<#
.SYNOPSIS
  MJ Fast Get Admin (oflayn admin panel) o'rnatuvchisini yig'adi.
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-admin.ps1
#>
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
if (-not (Get-Command cargo-tauri -ErrorAction SilentlyContinue)) { cargo install tauri-cli --version "^2" --locked }
cargo test -p mjfg-license -p mjfg-admin
if ($LASTEXITCODE -ne 0) { throw "Testlar o'tmadi" }
Push-Location "admin\src-tauri"
cargo tauri build
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0) { throw "Tauri build xato" }
Write-Host "[OK] Admin panel o'rnatuvchisi:"
Get-ChildItem "target\release\bundle" -Recurse -Include "*Admin*.exe", "*Admin*.msi" | ForEach-Object { Write-Host "   $($_.FullName)" }
