<#
.SYNOPSIS
  MJ Fast Get DM brauzer ko'prigini (Native Messaging host) Chrome va Edge'ga ro'yxatdan o'tkazadi.
.DESCRIPTION
  Faqat joriy foydalanuvchi (HKCU) uchun yozadi - administrator huquqi kerak emas.
.PARAMETER ExtensionId
  Kengaytma ID (32 ta a-p harfi). Standart: repodagi kengaytmaning qat'iy ID'si.
.PARAMETER HostPath
  mjfg-native-host.exe yo'li. Standart: shu skript yonidagi fayl.
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File install-native-host.ps1
#>
[CmdletBinding()]
param(
    [string]$ExtensionId = "cikgjbnlmhfejcbaaapbhdcknmocfhba",
    [string]$HostPath = (Join-Path $PSScriptRoot "mjfg-native-host.exe")
)
$ErrorActionPreference = "Stop"
$HostName = "uz.mjfastget.dm"

if ($ExtensionId -notmatch '^[a-p]{32}$') { throw "Noto'g'ri ExtensionId: $ExtensionId" }
$HostPath = (Resolve-Path $HostPath).Path
if (-not (Test-Path $HostPath)) { throw "Host topilmadi: $HostPath" }

$dir = Join-Path $env:LOCALAPPDATA "MJ_Fast_Get_DM"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$manifestPath = Join-Path $dir "$HostName.json"

$manifest = [ordered]@{
    name            = $HostName
    description     = "MJ Fast Get DM native messaging host"
    path            = $HostPath
    type            = "stdio"
    allowed_origins = @("chrome-extension://$ExtensionId/")
}
$json = $manifest | ConvertTo-Json -Depth 3
# BOM'siz UTF-8 (Chrome BOM'li JSON'ni o'qimaydi)
[System.IO.File]::WriteAllText($manifestPath, $json, (New-Object System.Text.UTF8Encoding $false))

foreach ($browser in @("Software\Google\Chrome", "Software\Microsoft\Edge", "Software\BraveSoftware\Brave-Browser")) {
    $key = "HKCU:\$browser\NativeMessagingHosts\$HostName"
    New-Item -Path $key -Force | Out-Null
    Set-ItemProperty -Path $key -Name "(default)" -Value $manifestPath
    Write-Host "[OK] Ro'yxatdan o'tdi: $browser"
}
Write-Host "Tayyor. Manifest: $manifestPath"
