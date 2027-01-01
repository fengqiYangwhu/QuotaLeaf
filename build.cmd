@echo off
cd /d "%~dp0"
pushd frontend
if not exist node_modules\.bin\tsc.cmd (
    call npm ci --ignore-scripts --no-audit --no-fund
    if errorlevel 1 exit /b 1
)
call npm run build
if errorlevel 1 exit /b 1
popd
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%TEMP%\quotaleaf-build"
cargo build --release --locked
if errorlevel 1 exit /b 1
if not exist bin mkdir bin
copy /y "%CARGO_TARGET_DIR%\release\QuotaLeaf.exe" "bin\QuotaLeaf.exe"
