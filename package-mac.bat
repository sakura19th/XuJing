@echo off
setlocal EnableExtensions
cd /d "%~dp0"

echo ===== xujing macOS package =====
echo.
echo [xujing] Cannot cross-compile macOS binaries on Windows.
echo          Copy this repo to a Mac (or macos CI), then run:
echo.
echo   chmod +x package-mac.sh
echo   ./package-mac.sh
echo.
echo Output example:
echo   dist\xujing-vVERSION-macos-arm64.zip   Apple Silicon
echo   dist\xujing-vVERSION-macos-x64.zip     Intel Mac
echo.
echo Or push a v* tag / run Actions workflow "Package" on GitHub.
echo For Windows release zip, run: package.bat
echo.
exit /b 1
