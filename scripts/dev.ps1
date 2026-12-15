# Ishlab chiqish rejimi (hot reload UI): powershell -File scripts\dev.ps1
$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)
cargo build -p mjfg-native-host
Push-Location "app\src-tauri"; cargo tauri dev; Pop-Location
