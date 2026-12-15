<#
.SYNOPSIS
  MJ Fast Get DM native host ro'yxatini brauzerlardan o'chiradi.
#>
$ErrorActionPreference = "SilentlyContinue"
$HostName = "uz.mjfastget.dm"
foreach ($browser in @("Software\Google\Chrome", "Software\Microsoft\Edge", "Software\BraveSoftware\Brave-Browser")) {
    Remove-Item -Path "HKCU:\$browser\NativeMessagingHosts\$HostName" -Recurse -Force
}
Remove-Item -Path (Join-Path $env:LOCALAPPDATA "MJ_Fast_Get_DM\$HostName.json") -Force
Write-Host "[OK] O'chirildi"
