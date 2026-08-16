@echo off
setlocal EnableExtensions
cd /d "%~dp0"

echo ===== 虚静免依赖打包（.bat）=====
echo 用法：在仓库根目录运行 package.bat

REM 1) 读取 workspace 版本号（Cargo.toml [workspace.package] version）
set "VERSION="
for /f "tokens=3 delims= " %%V in ('findstr /b /c:"version = " Cargo.toml') do set "VERSION=%%~V"
if "%VERSION%"=="" (
  echo [xujing] 读取版本失败，请确认 Cargo.toml 有 workspace 的 version 字段。
  exit /b 1
)
echo [xujing] version = %VERSION%

REM 2) release 编译（静态 CRT，目标机器无需 VC++ 运行库）
echo [xujing] building release (crt-static)...
set "STATIC_CFG=%TEMP%\xujing-static-%RANDOM%.toml"
> "%STATIC_CFG%" echo [target.x86_64-pc-windows-msvc]
>> "%STATIC_CFG%" echo rustflags = ["-C", "target-feature=+crt-static"]
cargo build --release -p xujing-cli --config "%STATIC_CFG%"
set "BUILD_ERR=%ERRORLEVEL%"
del /q "%STATIC_CFG%" 2>nul
if not "%BUILD_ERR%"=="0" (
  echo [xujing] cargo build --release failed.
  exit /b 1
)

REM 3) 组装 dist 目录（exe + 安装说明）
set "STAGE=dist\xujing-v%VERSION%-windows-x64"
set "ZIP=dist\xujing-v%VERSION%-windows-x64.zip"
if exist "%STAGE%" rmdir /s /q "%STAGE%"
mkdir "%STAGE%" 2>nul
copy /Y "target\release\xujing.exe" "%STAGE%\" >nul
if errorlevel 1 goto :fail
copy /Y "packaging\安装说明.txt" "%STAGE%\" >nul

REM 4) 打包 zip
if exist "%ZIP%" del /q "%ZIP%"
powershell -NoProfile -Command "Compress-Archive -Path '%STAGE%\*' -DestinationPath '%ZIP%' -CompressionLevel Optimal"
if errorlevel 1 goto :fail

echo [xujing] done: %ZIP%
echo 产物在 dist\ 目录，zip 内含 xujing.exe 与安装说明.txt。
exit /b 0

:fail
echo [xujing] 打包失败。
exit /b 1
