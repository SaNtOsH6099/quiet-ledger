@echo off
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust is not installed. Install it from https://rustup.rs then run this again.
  pause
  exit /b 1
)
cargo build --release
if errorlevel 1 ( pause & exit /b 1 )
echo Built. Starting Raven...
start "" target\release\raven.exe
