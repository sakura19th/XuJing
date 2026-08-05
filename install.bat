@echo off
setlocal EnableExtensions
cd /d "%~dp0"

REM 虚静安装：优先用 workspace 已缓存依赖（避免 cargo install 强刷 crates.io 超时）
REM 1) release 编译  2) 复制到 %%USERPROFILE%%\.cargo\bin  3) 失败再尝试 --offline install

echo [xujing] building release...
cargo build --release -p xujing-cli
if errorlevel 1 (
  echo [xujing] cargo build --release failed.
  exit /b 1
)

set "DEST=%USERPROFILE%\.cargo\bin"
if not exist "%DEST%" mkdir "%DEST%"

echo [xujing] copying target\release\xujing.exe -^> "%DEST%\xujing.exe"
copy /Y "target\release\xujing.exe" "%DEST%\xujing.exe" >nul
if errorlevel 1 (
  echo [xujing] copy failed, trying cargo install --offline...
  cargo install --path crates/xujing-cli --force --offline
  if errorlevel 1 (
    echo [xujing] offline install failed. If deps missing, run once online:
    echo   cargo build --release -p xujing-cli
    echo then re-run this script.
    exit /b 1
  )
)

echo [xujing] installed.
where xujing
xujing --version
exit /b 0
