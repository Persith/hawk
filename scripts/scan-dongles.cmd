@echo off
rem Double-click: scan of the 2.4 GHz dongles (read only) -> scripts\scan-dongles-resultado.txt
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scan-dongles.ps1"
echo.
echo Pronto. Agora faca git push (ou mande o arquivo scripts\scan-dongles-resultado.txt) e peca ao Claude para adicionar os aparelhos.
pause
