# 打 Windows 免安装包：target\release\LongwaveStation.exe + 示例配置 + 许可证
# 用法：powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
param(
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$versionLine = Get-Content Cargo.toml | Select-String -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw "cannot read version from Cargo.toml" }
$version = $versionLine.Matches[0].Groups[1].Value

Write-Host "building LongwaveStation $version (release)..." -ForegroundColor Cyan
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$stage = Join-Path $OutDir "longwave-station-$version-windows-x64"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item "target\release\LongwaveStation.exe" $stage
Copy-Item "station.example.json" $stage
Copy-Item "README.md" $stage
Copy-Item "LICENSE" $stage
Copy-Item "NOTICE" $stage

$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip

Write-Host "done: $zip" -ForegroundColor Green
