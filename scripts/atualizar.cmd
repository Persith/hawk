@echo off
rem Double-click: brings this PC up to date with GitHub and installs the new Hawk (scripts\atualizar.ps1).
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0atualizar.ps1"
echo.
pause
