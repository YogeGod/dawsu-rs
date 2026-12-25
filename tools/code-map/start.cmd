@echo off
title dawsu! code map (close this window to stop it)
cd /d "%~dp0"
where node >nul 2>nul
if errorlevel 1 (
  echo Node.js is missing on this PC. Install it from https://nodejs.org and start this again.
  pause
  exit /b 1
)
node server.mjs --open
if errorlevel 1 pause
