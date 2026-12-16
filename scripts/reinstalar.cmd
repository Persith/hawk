@echo off
rem Installs the freshly built "Instalação Hawk.exe" silently over the installed Hawk and starts it.
rem (Run by double-click or through Explorer.) Log: scripts\reinstalar.log
chcp 65001 >nul
cd /d "%~dp0.."
set "LOG=%~dp0reinstalar.log"
echo %date% %time% start > "%LOG%"
taskkill /IM hawk.exe /F >> "%LOG%" 2>&1
rem hawk.exe needs a moment to let go of its files, or the installer leaves the old one in place
timeout /t 4 /nobreak >nul
for %%f in ("Instala*Hawk.exe") do (
  echo installer: %%~ff >> "%LOG%"
  start "" /wait "%%~ff" /S
  echo exit %errorlevel% >> "%LOG%"
)
timeout /t 1 /nobreak >nul
start "" "%LOCALAPPDATA%\Hawk\hawk.exe"
echo %date% %time% done >> "%LOG%"
