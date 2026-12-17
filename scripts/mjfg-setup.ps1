<#
.SYNOPSIS
  MJ Fast Get DM - obuna tizimini yig'ish, sozlash va sinash (Windows, PowerShell 5.1+).

.DESCRIPTION
  Odatda YIGISH_VA_SINASH.bat orqali ishga tushiriladi (menyu chiqadi).

  SINOV MUHITI (2-menyu) hammasini bitta bosishda tayyorlaydi:
    server + admin_cli yig'iladi -> admin vault yaratiladi -> server kaliti olinadi ->
    ishonchli kalitlar mijozga joylanib mijoz yig'iladi -> server ishga tushadi ->
    demo mijoz va demo kalit yaratiladi -> oynalar ochiladi.
  Barcha sinov sirlari .devdata\ papkasida (git'ga tushmaydi), EXE'lar dist\test\ da.

  PRODUCTION (5-menyu) haqiqiy config\license-trust.json va server manzili bilan
  tarqatiladigan EXE'larni dist\release\ ga yig'adi.

.PARAMETER Action
  Menyusiz ishga tushirish: check | test-setup | smoke | run | prod-build | tests | stop | clean | browser
.PARAMETER NoGui
  Oynalarni (mijoz, admin panel) ochmaydi.
.PARAMETER SkipTests
  Production yig'ishda cargo test'ni o'tkazib yuboradi.
.PARAMETER Yes
  Savollarga standart javob bilan davom etadi (avtomatlashtirish uchun).

.NOTES
  MJFG_PROFILE=debug  - tezroq (lekin sekin ishlaydigan) debug build; standart: release.
#>
[CmdletBinding()]
param(
    [string]$Action = "",
    [switch]$NoGui,
    [switch]$SkipTests,
    [switch]$Yes
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

# ------------------------------------------------------------------ sozlamalar
$IsWin = ($env:OS -eq "Windows_NT")
$Ext = ""
if ($IsWin) { $Ext = ".exe" }

$BuildProfile = "release"
if ($env:MJFG_PROFILE -eq "debug") { $BuildProfile = "debug" }
$ProfileArgs = @()
if ($BuildProfile -eq "release") { $ProfileArgs = @("--release") }

$TargetDir = Join-Path (Join-Path $Root "target") $BuildProfile
$DevDir = Join-Path $Root ".devdata"
$AdminDir = Join-Path $DevDir "admin"
$ServerDir = Join-Path $DevDir "server"
$StateFile = Join-Path $DevDir "state.json"
$InfoFile = Join-Path $DevDir "SINOV_MALUMOTLARI.txt"
$DistTest = Join-Path (Join-Path $Root "dist") "test"
$DistRel = Join-Path (Join-Path $Root "dist") "release"
$TrustFile = Join-Path (Join-Path $Root "config") "license-trust.json"

$TestPort = 8090
$TestUrl = "http://127.0.0.1:$TestPort"
$DemoPlanId = 2    # pro_month (1 qurilma, 30 kun)

# ------------------------------------------------------------------ chiqish yordamchilari
function Say([string]$m) { Write-Host "[..] $m" }
function Ok([string]$m) { Write-Host "[OK] $m" -ForegroundColor Green }
function Warn([string]$m) { Write-Host "[!!] $m" -ForegroundColor Yellow }
function Head([string]$m) { Write-Host ""; Write-Host "=== $m ===" -ForegroundColor Cyan }
function Step([int]$i, [int]$n, [string]$m) { Write-Host ""; Write-Host "[$i/$n] $m" -ForegroundColor Cyan }
function Fail([string]$m) { throw $m }

function Confirm-Yes([string]$Question, [bool]$Default = $false) {
    if ($Yes) { return $Default }
    $hint = "[h/Y]"
    if (-not $Default) { $hint = "[y/N]" }
    $a = (Read-Host "$Question $hint").Trim().ToLower()
    if ($a -eq "") { return $Default }
    return ($a -in @("h", "ha", "y", "yes"))
}

# ------------------------------------------------------------------ umumiy yordamchilar
function New-RandomBytes([int]$n) {
    $b = New-Object byte[] $n
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($b) } finally { $rng.Dispose() }
    return , $b
}

function New-RandomHex([int]$n) {
    $bytes = New-RandomBytes $n
    return (($bytes | ForEach-Object { $_.ToString("x2") }) -join "")
}

function New-TestPassword {
    # 4 ta guruh x 4 belgi; chalkash belgilar (0/O, 1/l/I) yo'q
    $alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789"
    $bytes = New-RandomBytes 16
    $chars = @()
    foreach ($x in $bytes) { $chars += $alphabet[$x % $alphabet.Length] }
    $s = -join $chars
    return ($s.Substring(0, 4) + "-" + $s.Substring(4, 4) + "-" + $s.Substring(8, 4) + "-" + $s.Substring(12, 4))
}

function Write-Utf8([string]$Path, [string]$Text) {
    # BOM'siz UTF-8 (Cargo/TOML/JSON uchun xavfsiz)
    [System.IO.File]::WriteAllText($Path, $Text)
}

function ConvertTo-Hash($o) {
    $h = @{}
    if ($null -ne $o) {
        foreach ($p in $o.PSObject.Properties) { $h[$p.Name] = $p.Value }
    }
    return $h
}

function Read-State {
    if (Test-Path $StateFile) {
        try { return (ConvertTo-Hash (Get-Content -Raw -Path $StateFile | ConvertFrom-Json)) } catch { return $null }
    }
    return $null
}

function Save-State($State) {
    New-Item -ItemType Directory -Force -Path $DevDir | Out-Null
    Write-Utf8 $StateFile ($State | ConvertTo-Json)
}

function Invoke-WithEnv([hashtable]$EnvVars, [scriptblock]$Block) {
    # Muhit o'zgaruvchilarini faqat shu blok uchun o'rnatadi (sirlar boshqa jarayonlarga sizib chiqmasin)
    $saved = @{}
    foreach ($k in @($EnvVars.Keys)) {
        $saved[$k] = [Environment]::GetEnvironmentVariable($k, "Process")
        [Environment]::SetEnvironmentVariable($k, [string]$EnvVars[$k], "Process")
    }
    try { & $Block }
    finally {
        foreach ($k in @($saved.Keys)) { [Environment]::SetEnvironmentVariable($k, $saved[$k], "Process") }
    }
}

function Start-WithEnv([string]$File, [string]$ArgText, [hashtable]$EnvVars) {
    $saved = @{}
    foreach ($k in @($EnvVars.Keys)) {
        $saved[$k] = [Environment]::GetEnvironmentVariable($k, "Process")
        [Environment]::SetEnvironmentVariable($k, [string]$EnvVars[$k], "Process")
    }
    try {
        $sp = @{ FilePath = $File; PassThru = $true; WorkingDirectory = $Root }
        if ($ArgText) { $sp.ArgumentList = $ArgText }
        return (Start-Process @sp)
    }
    finally {
        foreach ($k in @($saved.Keys)) { [Environment]::SetEnvironmentVariable($k, $saved[$k], "Process") }
    }
}

function Invoke-Cargo([string[]]$CargoArgs) {
    Say ("cargo " + ($CargoArgs -join " "))
    & cargo @CargoArgs | Out-Host
    if ($LASTEXITCODE -ne 0) { Fail "cargo muvaffaqiyatsiz tugadi (kod $LASTEXITCODE): cargo $($CargoArgs -join ' ')" }
}

function Copy-Safe([string]$Src, [string]$Dst) {
    if (-not (Test-Path $Src)) { Fail "Yig'ilgan fayl topilmadi: $Src" }
    try { Copy-Item -LiteralPath $Src -Destination $Dst -Force }
    catch { Fail "Nusxalab bo'lmadi: $Dst (fayl band: dasturni yoping va qayta urining)" }
}

function Require-Cargo {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Fail "cargo topilmadi. Rust'ni o'rnating (https://rustup.rs), so'ng terminal/PyCharm'ni qayta oching."
    }
}

function Get-Bin([string]$Name) { return (Join-Path $TargetDir ($Name + $Ext)) }
function Get-CliPath { return (Join-Path (Join-Path $TargetDir "examples") ("admin_cli" + $Ext)) }

function Get-TrustCounts {
    $r = @{ Issuers = 0; Servers = 0 }
    if (Test-Path $TrustFile) {
        try {
            $j = Get-Content -Raw -Path $TrustFile | ConvertFrom-Json
            if ($j.issuer_public_keys) { $r.Issuers = @($j.issuer_public_keys).Count }
            if ($j.server_public_keys) { $r.Servers = @($j.server_public_keys).Count }
        }
        catch { }
    }
    return $r
}

# ------------------------------------------------------------------ HTTP (API sinovi uchun)
function Invoke-Api([string]$Method, [string]$Url, $Body = $null, [hashtable]$Headers = @{}) {
    $r = @{ Status = 0; Json = $null; Raw = "" }
    try {
        $p = @{ Uri = $Url; Method = $Method; UseBasicParsing = $true; TimeoutSec = 20; Headers = $Headers }
        if ($null -ne $Body) {
            $p.Body = ($Body | ConvertTo-Json -Compress)
            $p.ContentType = "application/json"
        }
        $resp = Invoke-WebRequest @p
        $r.Status = [int]$resp.StatusCode
        $r.Raw = [string]$resp.Content
    }
    catch {
        $ex = $_.Exception
        if ($ex.Response) {
            try { $r.Status = [int]$ex.Response.StatusCode } catch { $r.Status = -1 }
            if ($_.ErrorDetails -and $_.ErrorDetails.Message) {
                $r.Raw = $_.ErrorDetails.Message
            }
            else {
                try {
                    $sr = New-Object System.IO.StreamReader($ex.Response.GetResponseStream())
                    $r.Raw = $sr.ReadToEnd()
                    $sr.Close()
                }
                catch { }
            }
        }
        else { $r.Raw = $ex.Message }
    }
    if ($r.Raw) { try { $r.Json = $r.Raw | ConvertFrom-Json } catch { } }
    return $r
}

# ------------------------------------------------------------------ server boshqaruvi
function Get-ServerEnv($State) {
    $e = @{
        MJFG_BIND           = "127.0.0.1:$TestPort"
        MJFG_DATA_DIR       = $ServerDir
        MJFG_ADMIN_TOKEN    = [string]$State.token
        MJFG_ISSUER_PUBKEYS = [string]$State.issuer
        MJFG_LEASE_DAYS     = "7"
        MJFG_PAYMENT_INFO   = "SINOV: haqiqiy to'lov yo'q. Admin buyurtmani qo'lda tasdiqlaydi."
        RUST_LOG            = "info"
        TELEGRAM_BOT_TOKEN  = ""
        TELEGRAM_ADMIN_IDS  = ""
    }
    if ($State.telegramToken) {
        $e.TELEGRAM_BOT_TOKEN = [string]$State.telegramToken
        $e.TELEGRAM_ADMIN_IDS = [string]$State.telegramAdminId
    }
    return $e
}

function Stop-TestServer {
    $st = Read-State
    if ($st -and $st.serverPid) {
        $p = Get-Process -Id ([int]$st.serverPid) -ErrorAction SilentlyContinue
        if ($p -and $p.ProcessName -like "mjfg-license-server*") {
            Stop-Process -Id $p.Id -Force
            Ok "Sinov serveri to'xtatildi (PID $($p.Id))"
            Start-Sleep -Seconds 1
        }
        $st.serverPid = 0
        Save-State $st
    }
}

function Stop-TestApps {
    # Oyna yopilganda dastur tray'ga yashirinadi va EXE faylni band qilib turadi.
    # Faqat dist\test papkasidagi (sinov) jarayonlar yopiladi, boshqalarga tegilmaydi.
    $dir = [System.IO.Path]::GetFullPath($DistTest).TrimEnd('\') + '\'
    $apps = @()
    foreach ($p in @(Get-Process -ErrorAction SilentlyContinue)) {
        $path = $null
        try { $path = $p.Path } catch { $path = $null }
        if ($path -and $path.StartsWith($dir, [System.StringComparison]::OrdinalIgnoreCase)) { $apps += $p }
    }
    if ($apps.Count -eq 0) { return }
    $names = ($apps | ForEach-Object { $_.ProcessName + " #" + $_.Id }) -join ", "
    Say "Eski sinov dasturlari ochiq (tray'da yashiringan bo'lishi mumkin): $names"
    if (-not (Confirm-Yes "Yig'ish uchun ularni yopaymi?" $true)) {
        Fail "Dasturlarni yoping (tray ikonkasi -> Chiqish) va 2-menyuni qayta bajaring."
    }
    foreach ($p in $apps) {
        try { Stop-Process -Id $p.Id -Force -ErrorAction Stop }
        catch { Warn "Yopilmadi: $($p.ProcessName) #$($p.Id)" }
    }
    Start-Sleep -Seconds 2
    Ok "Eski sinov dasturlari yopildi"
}

function Wait-Health([int]$Seconds, $Proc = $null) {
    for ($i = 0; $i -lt $Seconds; $i++) {
        if ($null -ne $Proc -and $Proc.HasExited) { return $false }
        $r = Invoke-Api "GET" "$TestUrl/api/v1/health"
        if ($r.Status -eq 200) { return $true }
        Start-Sleep -Seconds 1
    }
    return $false
}

function Start-TestServer($State) {
    $exe = Join-Path $DistTest ("mjfg-license-server" + $Ext)
    if (-not (Test-Path $exe)) { Fail "Server fayli yo'q ($exe). Avval 2-menyuni bajaring." }
    if ((Invoke-Api "GET" "$TestUrl/api/v1/health").Status -eq 200) {
        Ok "Server allaqachon ishlayapti: $TestUrl"
        return
    }
    Say "Server ishga tushirilmoqda (alohida oynada) ..."
    $p = Start-WithEnv $exe "serve" (Get-ServerEnv $State)
    $State.serverPid = $p.Id
    Save-State $State
    if (-not (Wait-Health 30 $p)) {
        Fail "Server ishga tushmadi. Server oynasidagi xabarni o'qing (port $TestPort band bo'lishi mumkin)."
    }
    Ok "Server ishlayapti: $TestUrl (PID $($p.Id))"
}

# ------------------------------------------------------------------ 1. tekshiruv
function Invoke-Check {
    Head "Muhitni tekshirish"
    $good = $true

    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        Ok ("Rust: " + ((& cargo --version) -join " "))
    }
    else {
        Warn "cargo topilmadi - Rust'ni o'rnating: https://rustup.rs"
        $good = $false
    }

    if ($IsWin) {
        $pf86 = ${env:ProgramFiles(x86)}
        $vsw = $null
        if ($pf86) { $vsw = Join-Path $pf86 "Microsoft Visual Studio\Installer\vswhere.exe" }
        if ($vsw -and (Test-Path $vsw)) {
            $vs = & $vsw -latest -products "*" -requires "Microsoft.VisualStudio.Component.VC.Tools.x86.x64" -property installationPath
            if ($vs) { Ok "Visual C++ Build Tools: topildi" }
            else { Warn "C++ Build Tools (x64) topilmadi: Visual Studio Installer'da 'Desktop development with C++' ni o'rnating"; $good = $false }
        }
        else {
            Warn "Visual Studio Build Tools topilmadi (link.exe kerak)"
            $good = $false
        }
        $wv = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
        if (Test-Path $wv) { Ok "WebView2 Runtime: o'rnatilgan" }
        else { Warn "WebView2 Runtime topilmadi (Windows 10 da kerak bo'lishi mumkin)" }
    }

    if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) { Ok "tauri-cli: bor (MSI/NSIS o'rnatuvchi yig'ish mumkin)" }
    else { Say "tauri-cli yo'q (shart emas: EXE'lar oddiy cargo bilan yig'iladi)" }

    $tc = Get-TrustCounts
    Say "config\license-trust.json: issuer=$($tc.Issuers), server=$($tc.Servers) (production uchun ikkalasi >= 1 bo'lishi kerak)"

    $st = Read-State
    if ($st) {
        $up = ((Invoke-Api "GET" "$TestUrl/api/v1/health").Status -eq 200)
        if ($up) { Ok "Sinov muhiti: tayyor, server ishlayapti ($TestUrl)" }
        else { Say "Sinov muhiti: tayyor, server o'chiq (4-menyu bilan yoqing)" }
    }
    else { Say "Sinov muhiti: hali tayyorlanmagan (2-menyu)" }

    if (-not $good) { Fail "Muhit to'liq emas: yuqoridagi [!!] qatorlarni bajaring." }
    Ok "Muhit tayyor."
}

# ------------------------------------------------------------------ 2. sinov muhiti
function Read-Telegram($State) {
    if ($env:TELEGRAM_BOT_TOKEN) {
        $State.telegramToken = $env:TELEGRAM_BOT_TOKEN
        $State.telegramAdminId = [string]$env:TELEGRAM_ADMIN_IDS
        Ok "Telegram bot tokeni muhit o'zgaruvchisidan olindi"
        return
    }
    if ($Yes) { return }
    Write-Host ""
    Write-Host "Telegram bot (ixtiyoriy). Hozir bot kerak bo'lmasa, Enter bosing:"
    Write-Host "bot o'chiq turadi, admin panel va mijoz sinovi baribir to'liq ishlaydi."
    $sec = Read-Host "Bot tokeni (@BotFather dan)" -AsSecureString
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    $tok = ""
    try { $tok = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
    $tok = $tok.Trim()
    if (-not $tok) { return }
    if ($tok -notmatch '^\d{6,}:[A-Za-z0-9_-]{30,}$') {
        Warn "Token formati noto'g'ri ko'rinadi - bot o'tkazib yuborildi."
        return
    }
    $ids = (Read-Host "Sizning Telegram ID raqamingiz (bilmasangiz: Telegram'da @userinfobot ga yozing)").Trim()
    if ($ids -notmatch '^\d+(,\d+)*$') {
        Warn "Telegram ID faqat raqam bo'lishi kerak (vergul bilan bir nechta). Bot o'tkazib yuborildi."
        return
    }
    $State.telegramToken = $tok
    $State.telegramAdminId = $ids
}

function Resolve-BotUrl($State) {
    # Mijozdagi "Telegram bot orqali olish" tugmasi shu havolaga ochiladi (build vaqtida joylanadi).
    if ($env:MJFG_BOT_URL -match '^https://t\.me/[A-Za-z0-9_]{4,}$') {
        $State.botUrl = [string]$env:MJFG_BOT_URL
        Ok "Bot havolasi (MJFG_BOT_URL): $($State.botUrl)"
        return
    }
    if (-not $State.telegramToken) { return }
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $me = Invoke-RestMethod -Uri ("https://api.telegram.org/bot" + $State.telegramToken + "/getMe") -TimeoutSec 20
        if ($me.ok -and $me.result.username) {
            $State.botUrl = "https://t.me/" + [string]$me.result.username
            Ok "Bot topildi: $($State.botUrl)"
            return
        }
    }
    catch { }
    Warn "Bot nomi aniqlanmadi (token noto'g'ri yoki internet yo'q). Mijozdagi bot tugmasi umumiy t.me ga ochiladi."
    Warn "Qo'lda: `$env:MJFG_BOT_URL = 'https://t.me/BotUsername' qilib 2-menyuni qayta bajaring."
}

function Invoke-TestSetup {
    Require-Cargo
    Head "SINOV MUHITINI TAYYORLASH"
    Say "Profil: $BuildProfile  |  Server: $TestUrl  |  Sirlar: $DevDir"

    $State = Read-State
    if ($State -and (Test-Path (Join-Path $AdminDir "vault.json"))) {
        Say "Avvalgi sinov muhiti topildi."
        if (Confirm-Yes "Tozalab, noldan boshlaymizmi? (yo'q = mavjudidan foydalanish)" $false) {
            Invoke-Clean $true
            $State = $null
        }
    }
    Stop-TestServer
    Stop-TestApps
    if ($null -ne $State) { $State.serverPid = 0 }

    $total = 9
    New-Item -ItemType Directory -Force -Path $AdminDir | Out-Null
    New-Item -ItemType Directory -Force -Path $ServerDir | Out-Null
    New-Item -ItemType Directory -Force -Path $DistTest | Out-Null

    # --- 1. server
    Step 1 $total "Litsenziya serverini yig'ish"
    Invoke-Cargo (@("build") + $ProfileArgs + @("-p", "mjfg-license-server"))
    $srvExe = Join-Path $DistTest ("mjfg-license-server" + $Ext)
    Copy-Safe (Get-Bin "mjfg-license-server") $srvExe

    # --- 2. admin_cli
    Step 2 $total "Admin yadrosi (admin_cli) ni yig'ish"
    Invoke-Cargo (@("build") + $ProfileArgs + @("-p", "mjfg-admin", "--example", "admin_cli"))
    $cli = Join-Path $DistTest ("admin_cli" + $Ext)
    Copy-Safe (Get-CliPath) $cli

    # --- 3. vault
    Step 3 $total "Admin vault (imzolash kaliti) yaratish"
    if ($null -eq $State) {
        $State = @{
            password = (New-TestPassword); token = (New-RandomHex 32); issuer = ""
            serverPid = 0; customerId = 0; demoKey = ""; demoKeyId = ""
            telegramToken = ""; telegramAdminId = ""
        }
    }
    if (-not (Test-Path (Join-Path $AdminDir "vault.json"))) {
        $out = & $cli $AdminDir $State.password init
        if ($LASTEXITCODE -ne 0) { Fail "Vault yaratilmadi" }
        $line = ($out | Where-Object { $_ -like "MJFG_ISSUER_PUBKEYS=*" } | Select-Object -First 1)
        if (-not $line) { Fail "Ochiq kalit olinmadi" }
        $State.issuer = ([string]$line).Substring("MJFG_ISSUER_PUBKEYS=".Length).Trim()
        Ok "Vault yaratildi"
    }
    else {
        Ok "Mavjud vault ishlatilmoqda"
        Confirm-AdminPassword $State $cli
    }
    if (-not $State.issuer) { Fail "state.json buzilgan: .devdata ni tozalab (8-menyu) qayta urining" }
    Save-State $State

    # --- 4. telegram
    Step 4 $total "Telegram bot sozlamasi"
    if (-not $State.telegramToken) { Read-Telegram $State; Save-State $State }
    if ($State.telegramToken) { Ok "Bot yoqiladi (admin ID: $($State.telegramAdminId))" }
    else { Say "Bot o'chiq (token kiritilmadi) - keyin 2-menyuni qayta bajarib qo'shishingiz mumkin" }
    Resolve-BotUrl $State
    Save-State $State

    # --- 5. trust
    Step 5 $total "Server kaliti va ishonchli kalitlar (trust)"
    $trustLines = Invoke-WithEnv (Get-ServerEnv $State) { & $srvExe trust }
    if ($LASTEXITCODE -ne 0) { Fail "Server 'trust' buyrug'i xato berdi" }
    $trustJson = ($trustLines -join "`n")
    $tj = $null
    try { $tj = $trustJson | ConvertFrom-Json } catch { Fail "Trust JSON o'qilmadi: $trustJson" }
    if (-not $tj.issuer_public_keys -or -not $tj.server_public_keys) { Fail "Trust JSON to'liq emas" }
    Ok "Trust: issuer=$(@($tj.issuer_public_keys).Count), server=$(@($tj.server_public_keys).Count)"

    # --- 6. mijoz + admin GUI
    Step 6 $total "Mijoz dasturi va admin panelni yig'ish (birinchi marta 5-15 daqiqa)"
    Build-ClientWithTrust $trustJson $TestUrl ([string]$State.botUrl)
    Invoke-Cargo (@("build") + $ProfileArgs + @("-p", "mjfg-admin"))
    Copy-Safe (Get-Bin "mj-fast-get-dm") (Join-Path $DistTest ("MJ_Fast_Get_DM" + $Ext))
    Copy-Safe (Get-Bin "mjfg-native-host") (Join-Path $DistTest ("mjfg-native-host" + $Ext))
    Copy-Safe (Get-Bin "mjfg-admin") (Join-Path $DistTest ("MJ_Fast_Get_Admin" + $Ext))
    Write-Utf8 (Join-Path $DistTest "SINOV_BUILD.txt") ("Bu SINOV build: faqat lokal sinov kalitlariga ishonadi.`r`nTarqatmang! Tarqatish uchun YIGISH_VA_SINASH.bat -> 5 (PRODUCTION).`r`n")
    Ok "EXE'lar tayyor: $DistTest"

    # --- 7. server
    Step 7 $total "Sinov serverini ishga tushirish"
    Start-TestServer $State

    # --- 8. admin sozlash + demo kalit
    Step 8 $total "Admin panelni serverga ulash, demo mijoz va demo kalit"
    $o = & $cli $AdminDir $State.password server $TestUrl $State.token
    if ($LASTEXITCODE -ne 0) { Fail "Server sozlamasi saqlanmadi" }
    if (-not $State.demoKey) {
        if ($State.telegramAdminId) {
            $firstId = ([string]$State.telegramAdminId).Split(",")[0]
            $cid = & $cli $AdminDir $State.password customer "Demo Mijoz" $firstId
        }
        else { $cid = & $cli $AdminDir $State.password customer "Demo Mijoz" }
        if ($LASTEXITCODE -ne 0) { Fail "Demo mijoz yaratilmadi" }
        $State.customerId = [int](([string]$cid).Trim())
        $kout = & $cli $AdminDir $State.password keygen $State.customerId $DemoPlanId 1 30
        if ($LASTEXITCODE -ne 0) { Fail "Demo kalit yaratilmadi" }
        $kl = ($kout | Where-Object { $_ -match 'MJFG1-' } | Select-Object -First 1)
        $State.demoKeyId = ([string]$kl).Split(" ")[0]
        $State.demoKey = [regex]::Match([string]$kl, 'MJFG1-\S+').Value
        if (-not $State.demoKey) { Fail "Demo kalit o'qilmadi" }
        Save-State $State
    }
    $sync = & $cli $AdminDir $State.password sync
    if ($LASTEXITCODE -ne 0) { Fail "Sinxronlash xato berdi: $sync" }
    Ok "Sinxronlash: $sync"

    # --- 9. ma'lumotlar fayli + oynalar
    Step 9 $total "Yakun"
    Save-State $State
    Write-SinovInfo $State
    Start-Gui $State
    Show-SetupSummary $State
}

function Build-ClientWithTrust([string]$TrustJson, [string]$ServerUrl, [string]$BotUrl) {
    # config\license-trust.json vaqtincha almashtiriladi va DOIM asl holiga qaytariladi
    # (aks holda sinov kalitlari tasodifan git'ga tushib qolishi mumkin).
    $orig = [System.IO.File]::ReadAllBytes($TrustFile)
    try {
        Write-Utf8 $TrustFile $TrustJson
        $envs = @{ MJFG_LICENSE_SERVER = $ServerUrl }
        if ($BotUrl) { $envs.MJFG_BOT_URL = $BotUrl }
        Invoke-WithEnv $envs {
            Invoke-Cargo (@("build") + $ProfileArgs + @("-p", "mj-fast-get-dm", "-p", "mjfg-native-host"))
        }
    }
    finally {
        [System.IO.File]::WriteAllBytes($TrustFile, $orig)
    }
}

function Write-SinovInfo($State) {
    $t = @(
        "MJ Fast Get DM - SINOV MUHITI (faqat shu kompyuter uchun, hech kimga bermang)",
        "",
        "Admin panel master paroli : $($State.password)",
        "Admin token (server)      : $($State.token)",
        "Server manzili            : $TestUrl",
        "Demo mijoz kaliti         : $($State.demoKey)",
        "Demo kalit ID             : $($State.demoKeyId)",
        "Admin ma'lumotlari        : $AdminDir",
        "Server ma'lumotlari       : $ServerDir",
        "EXE'lar                   : $DistTest"
    )
    Write-Utf8 $InfoFile (($t -join "`r`n") + "`r`n")
}

# Vault paroli state.json dagi bilan mosligini tekshiradi (faqat o'qish: 'keys' buyrug'i).
# Mos kelmasa (masalan admin panelda Sozlamalar -> parol o'zgartirilgan bo'lsa), hozirgi
# parolni so'raydi va state.json ni yangilaydi. Aks holda keyingi qadamlar tushunarsiz yiqiladi.
function Confirm-AdminPassword($State, [string]$Cli) {
    $null = & $Cli $AdminDir $State.password keys
    if ($LASTEXITCODE -eq 0) { return }
    Warn "Admin vault paroli state.json dagi bilan mos emas."
    Warn "Ehtimoliy sabab: admin panelda Sozlamalar -> 'Master parolni o'zgartirish' bosilgan."
    if ($Yes) { Fail "Admin parol mos emas. 8-menyu (tozalash), so'ng 2-menyu." }
    $sec = Read-Host "Admin panelning HOZIRGI master parolini kiriting (bilmasangiz Enter)" -AsSecureString
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    try { $plain = [Runtime.InteropServices.Marshal]::PtrToStringAuto($bstr) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
    if (-not $plain) {
        Fail "Parol mos emas. Yechim: 8-menyu (sinov ma'lumotlarini tozalash), so'ng 2-menyu. Diqqat: sinov kalitlari va mijozlari o'chadi."
    }
    $null = & $Cli $AdminDir $plain keys
    if ($LASTEXITCODE -ne 0) {
        Fail "Kiritilgan parol ham mos kelmadi. Yechim: 8-menyu (tozalash), so'ng 2-menyu."
    }
    $State.password = $plain
    Save-State $State
    Write-SinovInfo $State
    Ok "Parol yangilandi (state.json va SINOV_MALUMOTLARI.txt)."
}

function Start-Gui($State) {
    if ($NoGui) { return }
    $admin = Join-Path $DistTest ("MJ_Fast_Get_Admin" + $Ext)
    $client = Join-Path $DistTest ("MJ_Fast_Get_DM" + $Ext)
    $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -in @("MJ_Fast_Get_DM", "mj-fast-get-dm") })
    if ($running.Count -gt 0) {
        Warn "MJ Fast Get DM allaqachon ochiq: yangi (sinov) oyna ochilmaydi. Eski oynani yoping va 4-menyuni bajaring."
    }
    else {
        Start-WithEnv $client "" @{ MJFG_LICENSE_SERVER = $TestUrl } | Out-Null
        Ok "Mijoz dasturi ochildi"
    }
    $runningAdmin = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -in @("MJ_Fast_Get_Admin", "mjfg-admin") })
    if ($runningAdmin.Count -gt 0) {
        Warn "Admin panel allaqachon ochiq: uni yoping va 4-menyuni bajaring."
    }
    else {
        Start-WithEnv $admin "" @{ MJFG_ADMIN_DATA_DIR = $AdminDir } | Out-Null
        Ok "Admin panel ochildi (master parol: $($State.password))"
    }
}

function Show-SetupSummary($State) {
    Head "TAYYOR"
    Write-Host "  Server              : $TestUrl  (alohida oynada ishlayapti)"
    Write-Host "  Admin master paroli : $($State.password)"
    Write-Host "  Demo kalit          : $($State.demoKey)"
    Write-Host ""
    Write-Host "  Endi shuni qiling:"
    Write-Host "   1) MJ Fast Get DM oynasida: 'Obuna' -> kalitni joylang -> 'Faollashtirish'"
    Write-Host "      Natija: nishon BEPUL dan PRO - 1 OY ga o'zgaradi."
    Write-Host "   2) Admin panelda (parolni kiriting): 'Kalitlar' -> kalit qurilma bilan ko'rinadi."
    Write-Host "   3) Admin panelda kalitni 'Bekor' qiling -> 'Sinxronlash' -> mijozda 'Tekshirish'"
    Write-Host "      -> nishon BEKOR bo'ladi."
    Write-Host "  Barcha ma'lumotlar: $InfoFile"
    Write-Host "  Avtomatik API sinovi: menyudan 3."
    if ($State.telegramToken) {
        Write-Host ""
        Write-Host "  Telegram: botingizga /start yozing; admin buyruqlari uchun /admin."
        if ($State.botUrl) { Write-Host "  Bot havolasi        : $($State.botUrl)  (mijozdagi bot tugmasi shunga ochiladi)" }
        else { Write-Host "  Bot havolasi        : aniqlanmadi - mijozdagi bot tugmasi umumiy t.me ga ochiladi" }
    }
}

# ------------------------------------------------------------------ 3. avtomatik sinov
$script:SmokeResults = New-Object System.Collections.ArrayList

function Add-Check([string]$Name, [bool]$Pass, [string]$Detail = "") {
    [void]$script:SmokeResults.Add(@{ Name = $Name; Pass = $Pass; Detail = $Detail })
    if ($Pass) { Write-Host ("  [PASS] " + $Name) -ForegroundColor Green }
    else { Write-Host ("  [FAIL] " + $Name + "  " + $Detail) -ForegroundColor Red }
}

function Invoke-Smoke {
    Head "Obuna zanjirini avtomatik sinash (server API + admin yadrosi)"
    $State = Read-State
    if (-not $State) { Fail "Sinov muhiti yo'q. Avval 2-menyuni bajaring." }
    Start-TestServer $State
    $cli = Join-Path $DistTest ("admin_cli" + $Ext)
    if (-not (Test-Path $cli)) { Fail "admin_cli yo'q. Avval 2-menyuni bajaring." }

    Confirm-AdminPassword $State $cli
    $script:SmokeResults.Clear()
    $ver = "0.2.0"
    $devA = New-RandomHex 32
    $devB = New-RandomHex 32
    $admHdr = @{ Authorization = "Bearer $($State.token)" }

    # yangi mijoz + yangi kalit (1 qurilmali tarif)
    $cid = ([string](& $cli $AdminDir $State.password customer ("Smoke " + (New-RandomHex 3)))).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $cid) { Fail "Admin yadrosi sinov mijozini yarata olmadi (yuqoridagi xatoga qarang)" }
    $kout = & $cli $AdminDir $State.password keygen $cid $DemoPlanId 1 30
    if ($LASTEXITCODE -ne 0) { Fail "Admin yadrosi sinov kalitini yarata olmadi" }
    $kl = ($kout | Where-Object { $_ -match 'MJFG1-' } | Select-Object -First 1)
    $kid = ([string]$kl).Split(" ")[0]
    $key = [regex]::Match([string]$kl, 'MJFG1-\S+').Value
    Add-Check "Admin yadrosi kalit yaratdi (MJFG1-...)" ($key.Length -gt 40) "kalit: $kl"
    if ($key.Length -le 40) { Fail "Kalit yaratilmadi - keyingi sinovlar mumkin emas" }
    [void](& $cli $AdminDir $State.password sync)

    $r = Invoke-Api "GET" "$TestUrl/api/v1/health"
    Add-Check "Server health 200" ($r.Status -eq 200) "status=$($r.Status)"

    $act = @{ key = $key; device_hash = $devA; device_name = "SMOKE-A"; app_version = $ver }
    $r = Invoke-Api "POST" "$TestUrl/api/v1/activate" $act
    Add-Check "Qurilma A aktivatsiyasi -> lease" (($r.Status -eq 200) -and ($null -ne $r.Json.lease)) "status=$($r.Status) $($r.Raw)"

    $r = Invoke-Api "POST" "$TestUrl/api/v1/activate" $act
    Add-Check "Qurilma A qayta aktivatsiyasi (o'sha qurilma) ruxsat" ($r.Status -eq 200) "status=$($r.Status)"

    $r = Invoke-Api "POST" "$TestUrl/api/v1/activate" @{ key = $key; device_hash = $devB; device_name = "SMOKE-B"; app_version = $ver }
    Add-Check "Qurilma B rad etiladi (device_limit)" (($r.Status -eq 403) -and ($r.Json.code -eq "device_limit")) "status=$($r.Status) $($r.Raw)"

    $r = Invoke-Api "POST" "$TestUrl/api/v1/validate" @{ key_id = $kid; device_hash = $devA; app_version = $ver }
    Add-Check "Heartbeat (validate) yangi lease beradi" (($r.Status -eq 200) -and ($null -ne $r.Json.lease)) "status=$($r.Status)"

    $parts = $key.Split("-")
    $g = [string]$parts[2]
    $flip = "A"
    if ($g.EndsWith("A")) { $flip = "B" }
    $parts[2] = $g.Substring(0, $g.Length - 1) + $flip
    $forged = $parts -join "-"
    $r = Invoke-Api "POST" "$TestUrl/api/v1/activate" @{ key = $forged; device_hash = $devA; device_name = "SMOKE-A"; app_version = $ver }
    Add-Check "Soxta kalit (1 belgisi o'zgargan) rad etiladi (bad_key)" (($r.Status -eq 400) -and ($r.Json.code -eq "bad_key")) "status=$($r.Status) $($r.Raw)"

    $r = Invoke-Api "GET" "$TestUrl/admin/v1/stats"
    Add-Check "Admin API tokensiz yopiq (401)" ($r.Status -eq 401) "status=$($r.Status)"

    $r = Invoke-Api "GET" "$TestUrl/admin/v1/stats" $null $admHdr
    Add-Check "Admin API token bilan ochiq (200)" ($r.Status -eq 200) "status=$($r.Status)"

    $uid = 900000 + [int]([Convert]::ToInt32((New-RandomHex 2), 16) % 90000)
    $r = Invoke-Api "POST" "$TestUrl/admin/v1/keys/issue" @{ user_id = $uid; plan_code = "pro_month"; note = "smoke" } $admHdr
    $okIssue = (($r.Status -eq 200) -and ($r.Json.key -like "MJFG1-*"))
    Add-Check "Server/bot kaliti chiqarish (admin API issue)" $okIssue "status=$($r.Status) $($r.Raw)"
    if ($okIssue) {
        $r2 = Invoke-Api "POST" "$TestUrl/api/v1/activate" @{ key = $r.Json.key; device_hash = (New-RandomHex 32); device_name = "SMOKE-C"; app_version = $ver }
        Add-Check "Server kaliti bilan aktivatsiya" (($r2.Status -eq 200) -and ($null -ne $r2.Json.lease)) "status=$($r2.Status) $($r2.Raw)"
    }

    [void](& $cli $AdminDir $State.password revoke $kid "smoke test")
    [void](& $cli $AdminDir $State.password sync)
    $r = Invoke-Api "POST" "$TestUrl/api/v1/validate" @{ key_id = $kid; device_hash = $devA; app_version = $ver }
    Add-Check "Admin bekor qildi + sinxron -> mijoz 'revoked' oladi" (($r.Status -eq 403) -and ($r.Json.code -eq "revoked")) "status=$($r.Status) $($r.Raw)"

    $r = Invoke-Api "POST" "$TestUrl/api/v1/activate" @{ key = $key; device_hash = $devB; device_name = "SMOKE-B"; app_version = $ver }
    Add-Check "Bekor qilingan kalit yangi qurilmada ham rad etiladi" (($r.Status -eq 403) -and ($r.Json.code -eq "revoked")) "status=$($r.Status)"

    $bad = @($script:SmokeResults | Where-Object { -not $_.Pass }).Count
    $all = $script:SmokeResults.Count
    Write-Host ""
    if ($bad -eq 0) { Ok "Hammasi o'tdi: $all/$all" }
    else { Fail "$bad ta tekshiruv muvaffaqiyatsiz ($all tadan). Server oynasidagi loglarni ko'ring." }
}

# ------------------------------------------------------------------ 4. ishga tushirish
function Invoke-Run {
    Head "Sinov muhitini ishga tushirish"
    $State = Read-State
    if (-not $State) { Fail "Sinov muhiti yo'q. Avval 2-menyuni bajaring." }
    Start-TestServer $State
    Start-Gui $State
    Ok "Tayyor. Admin master paroli: $($State.password)   |   Demo kalit: $($State.demoKey)"
}

# ------------------------------------------------------------------ 5. production
function Invoke-ProdBuild {
    Require-Cargo
    Head "PRODUCTION yig'ish (tarqatish uchun)"

    $tc = Get-TrustCounts
    Say "config\license-trust.json: issuer=$($tc.Issuers), server=$($tc.Servers)"
    # Faqat admin (issuer) kaliti bor, server kaliti yo'q: serversiz OFLAYN (MJFG2) versiya
    $offlineOnly = $false
    if ($tc.Issuers -ge 1 -and $tc.Servers -lt 1) {
        Say "Server kaliti yo'q: FAQAT OFLAYN (MJFG2) versiya yig'ish mumkin."
        Say "Bu versiyada onlayn obuna (MJFG1) va Telegram bot tugmasi bo'lmaydi; server va domen shart emas."
        Say "Keyin onlayn obunaga o'tish: trust'ga server kalitini qo'shib, shu menyuni qayta bajaring (admin kaliti o'zgarmasin)."
        if (Confirm-Yes "Faqat oflayn versiyani yig'amizmi?" $true) { $offlineOnly = $true }
    }
    if (-not $offlineOnly -and ($tc.Issuers -lt 1 -or $tc.Servers -lt 1)) {
        Warn "Trust fayli bo'sh yoki to'liq emas: bunday mijoz hech qanday kalitni qabul qilmaydi (faqat BEPUL rejim)."
        Warn "To'ldirish: OBUNA_YORIQNOMASI.md, 6-bo'lim (admin ochiq kaliti + server 'trust' buyrug'i)."
        if (-not (Confirm-Yes "Baribir davom etamizmi?" $false)) { Fail "To'xtatildi: avval config\license-trust.json ni to'ldiring." }
    }

    $url = ""
    $bot = ""
    if (-not $offlineOnly) {
        $url = $env:MJFG_LICENSE_SERVER
        if (-not $url -and -not $Yes) { $url = Read-Host "Server manzili (masalan https://license.sizning-domen.uz)" }
        $url = ([string]$url).Trim().TrimEnd("/")
        if (-not $url) { Fail "Server manzili kerak: MJFG_LICENSE_SERVER o'zgaruvchisi yoki savolga javob." }
        if ($url -notmatch '^https://[^\s/]+$' -and $url -notmatch '^http://(127\.0\.0\.1|localhost)(:\d+)?$') {
            Fail "Server manzili https://... ko'rinishida bo'lishi kerak (kiritilgan: $url)"
        }

        $bot = $env:MJFG_BOT_URL
        if (-not $bot -and -not $Yes) { $bot = Read-Host "Telegram bot havolasi (masalan https://t.me/MeningBot_bot; bo'sh = o'tkazib yuborish)" }
        $bot = ([string]$bot).Trim()
        if ($bot -and $bot -notmatch '^https://t\.me/[A-Za-z0-9_]+$') {
            Fail "Bot havolasi https://t.me/<nom> ko'rinishida bo'lishi kerak (kiritilgan: $bot)"
        }
    }

    $total = 4
    if (-not $SkipTests) {
        Step 1 $total "Testlar"
        Invoke-Cargo @("test", "--workspace")
    }
    else { Step 1 $total "Testlar o'tkazib yuborildi (-SkipTests)" }

    Step 2 $total "Release yig'ish (mijoz, native host, admin panel)"
    $envs = @{}
    if ($url) { $envs.MJFG_LICENSE_SERVER = $url }
    if ($bot) { $envs.MJFG_BOT_URL = $bot }
    Invoke-WithEnv $envs {
        Invoke-Cargo @("build", "--release", "-p", "mj-fast-get-dm", "-p", "mjfg-native-host", "-p", "mjfg-admin")
    }

    Step 3 $total "dist\release\ ga nusxalash"
    New-Item -ItemType Directory -Force -Path $DistRel | Out-Null
    $rel = Join-Path (Join-Path $Root "target") "release"
    Copy-Safe (Join-Path $rel ("mj-fast-get-dm" + $Ext)) (Join-Path $DistRel ("MJ_Fast_Get_DM" + $Ext))
    Copy-Safe (Join-Path $rel ("mjfg-native-host" + $Ext)) (Join-Path $DistRel ("mjfg-native-host" + $Ext))
    Copy-Safe (Join-Path $rel ("mjfg-admin" + $Ext)) (Join-Path $DistRel ("MJ_Fast_Get_Admin" + $Ext))
    # Brauzer kengaytmasi: mijoz dasturdagi "Brauzerni ulash" tugmasidan keyin shu papkani Chrome'ga qo'shadi
    $extSrc = Join-Path $Root "extension"
    $extDst = Join-Path $DistRel "extension"
    if (Test-Path $extSrc) {
        if (Test-Path $extDst) { Remove-Item -LiteralPath $extDst -Recurse -Force }
        Copy-Item -LiteralPath $extSrc -Destination $extDst -Recurse -Force
    }
    else { Warn "extension\ papkasi topilmadi: mijozga brauzer kengaytmasi berilmaydi." }
    $sums = @()
    foreach ($f in (Get-ChildItem -Path $DistRel -Filter "*$Ext" -File)) {
        $h = (Get-FileHash -Algorithm SHA256 -Path $f.FullName).Hash.ToLower()
        $sums += "$h  $($f.Name)"
    }
    Write-Utf8 (Join-Path $DistRel "SHA256SUMS.txt") (($sums -join "`r`n") + "`r`n")

    Step 4 $total "O'rnatuvchi paketlar (ixtiyoriy)"
    if (Get-Command cargo-tauri -ErrorAction SilentlyContinue) {
        if (Confirm-Yes "MSI/NSIS o'rnatuvchilar ham yig'ilsinmi?" $false) {
            Invoke-WithEnv $envs {
                & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "build-windows.ps1") -SkipTests
                if ($LASTEXITCODE -ne 0) { Fail "build-windows.ps1 xato berdi" }
                & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "build-admin.ps1")
                if ($LASTEXITCODE -ne 0) { Fail "build-admin.ps1 xato berdi" }
            }
        }
    }
    else {
        Say "O'rnatuvchi (MSI/NSIS) kerak bo'lsa: cargo install tauri-cli --version ""^2"" --locked, so'ng shu menyuni qayta bajaring."
    }

    Head "PRODUCTION TAYYOR"
    Write-Host "  Fayllar        : $DistRel"
    if ($offlineOnly) {
        Write-Host "  Rejim          : FAQAT OFLAYN (MJFG2). Server va bot shart emas."
        Write-Host "  Eslatma        : kalit admin panelda 'Oflayn kalit' tugmasi orqali yaratiladi (OBUNA_YORIQNOMASI.md, 6.1-bo'lim)."
    }
    else {
        Write-Host "  Server manzili : $url (EXE ichiga joylangan)"
        Write-Host "  Eslatma        : litsenziya serverini VPS'da ishga tushiring (OBUNA_YORIQNOMASI.md, 6-bo'lim)."
    }
    Write-Host "  SHA-256        : $(Join-Path $DistRel 'SHA256SUMS.txt')"
    Write-Host "  Mijozga        : MJ_Fast_Get_DM.exe + mjfg-native-host.exe + extension\ (bir papkada). MJ_Fast_Get_Admin.exe BERILMAYDI."
    Write-Host "  Brauzer        : mijoz dasturda Obuna -> 'Brauzerni ulash' tugmasini bosadi, so'ng extension\ ni Chrome'ga qo'shadi."
}

# ------------------------------------------------------------------ 6-8
function Invoke-Tests {
    Require-Cargo
    Head "Barcha testlar"
    Invoke-Cargo @("test", "--workspace")
    Ok "Testlar o'tdi"
}

function Invoke-Clean([bool]$Silent = $false) {
    Head "Sinov ma'lumotlarini tozalash"
    Stop-TestServer
    if (-not $Silent) {
        if (-not (Confirm-Yes ".devdata\ va dist\test\ o'chirilsinmi? (sinov vault, kalitlar, baza)" $false)) { Say "Bekor qilindi."; return }
    }
    foreach ($d in @($DevDir, $DistTest)) {
        if (Test-Path $d) {
            try { Remove-Item -LiteralPath $d -Recurse -Force }
            catch { Fail "O'chirib bo'lmadi: $d (ochiq dasturlarni yoping)" }
        }
    }
    Ok "Sinov ma'lumotlari o'chirildi."
    if (-not $Silent -and $IsWin) {
        $lic = Join-Path (Join-Path ([Environment]::GetFolderPath("ApplicationData")) "MJ_Fast_Get_DM") "license.json"
        if (Test-Path $lic) {
            Warn "Mijoz dasturida sinov obunasi saqlangan bo'lishi mumkin: $lic"
            if (Confirm-Yes "Shu faylni o'chiraymi? (faqat sinov kaliti kiritgan bo'lsangiz)" $false) {
                Remove-Item -LiteralPath $lic -Force
                Ok "license.json o'chirildi."
            }
        }
    }
}

# ------------------------------------------------------------------ 9. brauzer integratsiyasi
function Invoke-InstallBrowser {
    Head "Brauzer integratsiyasi (Chrome / Edge / Brave)"
    if (-not $IsWin) { Fail "Bu qadam faqat Windows uchun." }

    $relHost = Join-Path $DistRel "mjfg-native-host.exe"
    $testHost = Join-Path $DistTest "mjfg-native-host.exe"
    $hostExe = $null
    if ((Test-Path $relHost) -and (Test-Path $testHost)) {
        if (Confirm-Yes "Ikkala build ham bor. PRODUCTION (dist\release) ishlatilsinmi? (yo'q = sinov)" $true) { $hostExe = $relHost } else { $hostExe = $testHost }
    }
    elseif (Test-Path $relHost) { $hostExe = $relHost }
    elseif (Test-Path $testHost) { $hostExe = $testHost }
    else { Fail "mjfg-native-host.exe topilmadi. Avval 2 (sinov) yoki 5 (production) menyuni bajaring." }

    $folder = Split-Path -Parent $hostExe
    if (-not (Test-Path (Join-Path $folder "MJ_Fast_Get_DM.exe"))) {
        Warn "MJ_Fast_Get_DM.exe ko'prik yonida yo'q: kengaytma dasturni o'zi ishga tushira olmaydi."
    }
    Say "Ko'prik: $hostExe"

    $installer = Join-Path (Join-Path $Root "installer") "install-native-host.ps1"
    & powershell -NoProfile -ExecutionPolicy Bypass -File $installer -HostPath $hostExe | Out-Host
    if ($LASTEXITCODE -ne 0) { Fail "install-native-host.ps1 xato berdi (kod $LASTEXITCODE)" }
    Ok "Ko'prik Chrome, Edge va Brave uchun ro'yxatdan o'tdi."

    $extDir = Join-Path $Root "extension"
    Write-Host ""
    Write-Host "  Endi kengaytmani Chrome'ga qo'shing (bir marta):"
    Write-Host "   1) Chrome'da manzil qatoriga yozing: chrome://extensions"
    Write-Host "   2) O'ng yuqorida 'Developer mode' (Dasturchi rejimi) ni yoqing"
    Write-Host "   3) 'Load unpacked' (Paketsiz yuklash) -> shu papkani tanlang:"
    Write-Host "      $extDir"
    Write-Host "   4) Kengaytma ikonkasini bosing: 'Ulangan' yozuvi chiqishi kerak"
    Write-Host "  Eslatma: obuna faol bo'lishi kerak (BEPUL rejimda brauzer integratsiyasi yopiq)."
    if (Confirm-Yes "Kengaytma papkasini va Chrome sahifasini hozir ochaymi?" $true) {
        try { Start-Process explorer.exe -ArgumentList "`"$extDir`"" } catch { Warn "Papka ochilmadi: $extDir" }
        try { Start-Process chrome.exe -ArgumentList "chrome://extensions" } catch { Warn "Chrome ochilmadi: chrome://extensions manzilini qo'lda oching." }
    }
}

# ------------------------------------------------------------------ menyu
function Show-Menu {
    Write-Host ""
    Write-Host "============================================================"
    Write-Host "   MJ Fast Get DM - obuna tizimi: yig'ish va sinash"
    Write-Host "============================================================"
    Write-Host "   1  Muhitni tekshirish"
    Write-Host "   2  SINOV MUHITINI TAYYORLASH (yig'ish + sozlash + server + oynalar)"
    Write-Host "   3  Obuna zanjirini avtomatik sinash (server API)"
    Write-Host "   4  Sinov muhitini ishga tushirish (server + admin panel + mijoz)"
    Write-Host "   5  PRODUCTION yig'ish (tarqatish uchun, haqiqiy kalitlar bilan)"
    Write-Host "   6  Barcha testlar (cargo test)"
    Write-Host "   7  Sinov serverini to'xtatish"
    Write-Host "   8  Sinov ma'lumotlarini tozalash"
    Write-Host "   9  Brauzer integratsiyasini o'rnatish (Chrome/Edge yuklashlarini ushlash)"
    Write-Host "   0  Chiqish"
    Write-Host "------------------------------------------------------------"
}

function Invoke-Action([string]$a) {
    switch ($a.Trim().ToLower()) {
        { $_ -in @("1", "check") } { Invoke-Check; break }
        { $_ -in @("2", "test-setup") } { Invoke-TestSetup; break }
        { $_ -in @("3", "smoke") } { Invoke-Smoke; break }
        { $_ -in @("4", "run") } { Invoke-Run; break }
        { $_ -in @("5", "prod-build") } { Invoke-ProdBuild; break }
        { $_ -in @("6", "tests") } { Invoke-Tests; break }
        { $_ -in @("7", "stop") } { Stop-TestServer; break }
        { $_ -in @("8", "clean") } { Invoke-Clean $false; break }
        { $_ -in @("9", "browser") } { Invoke-InstallBrowser; break }
        default { Warn "Noma'lum tanlov: $a" }
    }
}

if ($Action) {
    try { Invoke-Action $Action; exit 0 }
    catch { Write-Host "[XATO] $($_.Exception.Message)" -ForegroundColor Red; exit 1 }
}

while ($true) {
    Show-Menu
    $c = (Read-Host "Tanlang").Trim()
    if ($c -eq "0" -or $c -eq "") { break }
    try { Invoke-Action $c }
    catch { Write-Host "[XATO] $($_.Exception.Message)" -ForegroundColor Red }
}
exit 0
