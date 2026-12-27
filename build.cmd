@echo off
cd /d "%~dp0"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%TEMP%\quotaleaf-build"
cargo build --release --locked
if errorlevel 1 exit /b 1
if not exist bin mkdir bin
copy /y "%CARGO_TARGET_DIR%\release\QuotaLeaf.exe" "bin\QuotaLeaf.exe"
