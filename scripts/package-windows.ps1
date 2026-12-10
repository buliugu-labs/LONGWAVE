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
# 注意：Windows PowerShell 下原生进程的 stderr 输出会被 ErrorActionPreference=Stop
# 提升为错误记录；上游引擎的编译警告（如 lw-core 的 private_interfaces）不应中断
# 打包，这里构建期间放宽为首选退出码判定。
$ErrorActionPreference = "Continue"
cargo build --release --locked
$buildExit = $LASTEXITCODE
$ErrorActionPreference = "Stop"
if ($buildExit -ne 0) { throw "cargo build failed" }

$stage = Join-Path $OutDir "longwave-station-$version-windows-x64"
# exe 可以直接在 staging 目录里就地运行，运行期数据（webdav-data/engine-data/
# users.json/tokens.json 等）会写在旁边。重新 staging 时先把这些挪走、打包完
# 再还原，既避免清掉用户在线数据，也避免 SQLite 文件锁导致删除失败。
# 注意：就地实例仍在运行时移动会因文件锁失败——先停掉它再打包。
$runtimeNames = @(
    'webdav-data', 'engine-data',
    'users.json', 'tokens.json', 'providers.json', 'provider-secrets.json',
    'station.json', 'station.log'
)
$stash = $null
if (Test-Path $stage) {
    $runtime = @($runtimeNames | Where-Object { Test-Path (Join-Path $stage $_) })
    if ($runtime.Count -gt 0) {
        $stash = Join-Path $OutDir ('.restage-stash-' + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Force -Path $stash | Out-Null
        foreach ($name in $runtime) {
            Move-Item (Join-Path $stage $name) $stash
        }
    }
    Remove-Item -Recurse -Force $stage
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item "target\release\LongwaveStation.exe" $stage
Copy-Item "station.example.json" $stage
Copy-Item "README.md" $stage
Copy-Item "LICENSE" $stage
Copy-Item "NOTICE" $stage

$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip

if ($stash) {
    Get-ChildItem $stash -Force | ForEach-Object { Move-Item $_.FullName $stage }
    Remove-Item -Recurse -Force $stash
}

Write-Host "done: $zip" -ForegroundColor Green
