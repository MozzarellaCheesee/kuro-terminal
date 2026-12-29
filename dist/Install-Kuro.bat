@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Install-Kuro.ps1" %*
echo.
pause
