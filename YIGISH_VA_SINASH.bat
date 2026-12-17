@echo off
rem ==========================================================================
rem  MJ Fast Get DM - obuna tizimini yig'ish va sinash (menyu)
rem
rem  Ikki marta bosing - menyu ochiladi. Yoki bevosita:
rem     YIGISH_VA_SINASH.bat 2          (sinov muhitini tayyorlash)
rem     YIGISH_VA_SINASH.bat 5          (production yig'ish)
rem  Qo'shimcha kalitlar: -NoGui  -SkipTests  -Yes
rem  Batafsil: OBUNA_YORIQNOMASI.md
rem ==========================================================================
setlocal
cd /d "%~dp0"
title MJ Fast Get DM - yig'ish va sinash

where powershell >nul 2>nul
if errorlevel 1 (
    echo [XATO] PowerShell topilmadi. Windows 7 yoki undan eski tizimda ishlamaydi.
    if not defined MJFG_NOPAUSE pause
    exit /b 1
)

if not exist "%~dp0scripts\mjfg-setup.ps1" (
    echo [XATO] scripts\mjfg-setup.ps1 topilmadi. Bu faylni loyiha ildiz papkasida ishga tushiring.
    if not defined MJFG_NOPAUSE pause
    exit /b 1
)

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\mjfg-setup.ps1" %*
set "RC=%ERRORLEVEL%"

echo.
if not "%RC%"=="0" echo [XATO] Skript %RC% kodi bilan tugadi.
if not defined MJFG_NOPAUSE pause
exit /b %RC%
