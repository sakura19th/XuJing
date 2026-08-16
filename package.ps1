# 虚静免依赖打包：release 构建（静态 CRT）+ 组装 zip
# 用法：在仓库根目录运行  pwsh -File package.ps1
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root

# 读取 xujing-cli 版本号（workspace 版本）
$meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
$Version = ($meta.packages | Where-Object { $_.name -eq "xujing-cli" } | Select-Object -First 1).version

Write-Host "[xujing] building release (crt-static)..."

# 静态链接 MSVC CRT，目标机器无需安装 VC++ 运行库
# 单文件：xujing.exe 已内置 TUI / Web / init / 图形启动器（egui）
cargo build --release -p xujing-cli --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=+crt-static"]'
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$Stage = Join-Path $Root "dist\xujing-v$Version-windows-x64"
$Zip   = Join-Path $Root "dist\xujing-v$Version-windows-x64.zip"

if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Path $Stage -Force | Out-Null

Copy-Item (Join-Path $Root "target\release\xujing.exe") $Stage
Copy-Item (Join-Path $Root "packaging\安装说明.txt") $Stage

if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Zip -CompressionLevel Optimal

Write-Host "[xujing] done: $Zip"
