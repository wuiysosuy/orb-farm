@echo off
setlocal
set "EXE=%~dp0dist\OrbFarm.exe"
if not exist "%EXE%" (
  echo Chua build. Chay: powershell -ExecutionPolicy Bypass -File "%~dp0build.ps1"
  pause
  exit /b 1
)
start "" "%EXE%"
