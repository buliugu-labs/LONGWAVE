# 打 Windows MSI 安装包（WiX v3：candle + light）
# 用法：powershell -ExecutionPolicy Bypass -File scripts\package-msi.ps1
# 产物：dist\longwave-station-<ver>-windows-x64.msi + .sha256 sidecar
# 依赖：WiX v3.11 独立二进制（首次运行自动下载缓存到 %LOCALAPPDATA%\lw-build-tools\wix311，
#       或用 -WixDir 指定已有目录，如 D:\dev\lw-wsl-scratch\wix311）
param(
    [string]$OutDir = "dist",
    [string]$WixDir = ""
)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

# --- 版本号（单一真源：Cargo.toml，与 package-windows.ps1 一致） ---
$versionLine = Get-Content Cargo.toml | Select-String -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw "cannot read version from Cargo.toml" }
$version = $versionLine.Matches[0].Groups[1].Value

# --- 构建 release 二进制 ---
Write-Host "building LongwaveStation $version (release)..." -ForegroundColor Cyan
# 注意：Windows PowerShell 下原生进程的 stderr 输出会被 ErrorActionPreference=Stop
# 提升为错误记录；上游引擎的编译警告不应中断打包，这里构建期间放宽为首选退出码判定。
$ErrorActionPreference = "Continue"
cargo build --release --locked
$buildExit = $LASTEXITCODE
$ErrorActionPreference = "Stop"
if ($buildExit -ne 0) { throw "cargo build failed" }

# --- WiX 工具链（缓存 + 自动下载） ---
if (-not $WixDir) { $WixDir = Join-Path $env:LOCALAPPDATA "lw-build-tools\wix311" }
$candle = Join-Path $WixDir "candle.exe"
$uiExt = Join-Path $WixDir "WixUIExtension.dll"
if (-not (Test-Path $candle)) {
    New-Item -ItemType Directory -Force -Path $WixDir | Out-Null
    $zip = Join-Path $WixDir "wix311-binaries.zip"
    Write-Host "downloading WiX v3.11 binaries -> $WixDir ..." -ForegroundColor Cyan
    curl.exe -sL --retry 5 --retry-all-errors --retry-delay 2 --max-time 600 -o $zip "https://github.com/wixtoolset/wix3/releases/download/wix3112rtm/wix311-binaries.zip"
    if (-not (Test-Path $zip) -or (Get-Item $zip).Length -lt 30000000) {
        throw "wix311-binaries.zip download incomplete (expected ~34.7MB); check network / proxy"
    }
    Expand-Archive -Path $zip -DestinationPath $WixDir -Force
    Remove-Item $zip -Force
}
if (-not (Test-Path $candle)) { throw "candle.exe not found in $WixDir" }
if (-not (Test-Path $uiExt)) { throw "WixUIExtension.dll not found in $WixDir" }

# --- staging（与免安装包 zip 内容一致） ---
$stage = Join-Path $OutDir ".msi-stage-$version"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item "target\release\LongwaveStation.exe" $stage
Copy-Item "station.example.json" $stage
Copy-Item "README.md" $stage
Copy-Item "LICENSE" $stage
Copy-Item "NOTICE" $stage

# --- candle（编译 .wxs -> .wixobj） ---
# 注意：PS 5.1 向原生进程传参时，未加引号的 -dName=值 会被拆坏
# （值含点号时被截断、$变量 不展开），所以 -d 参数必须整体用双引号包住。
$obj = Join-Path $stage "longwave-station.wixobj"
Write-Host "candle ..." -ForegroundColor Cyan
& $candle -arch x64 "-dVersion=$version" "-dSrcDir=$stage" -ext $uiExt -out $obj "installer\longwave-station.wxs"
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "candle failed" }

# --- light（链接 .wixobj -> .msi） ---
$light = Join-Path $WixDir "light.exe"
$msi = Join-Path $OutDir "longwave-station-$version-windows-x64.msi"
if (Test-Path $msi) { Remove-Item -Force $msi }
Write-Host "light ..." -ForegroundColor Cyan
& $light -ext $uiExt $obj -out $msi
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "light failed" }

# --- sha256 sidecar + 清理 staging ---
$hash = (Get-FileHash $msi -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$msi.sha256" -Value "$hash  $(Split-Path $msi -Leaf)" -Encoding ascii
Remove-Item -Recurse -Force $stage

Write-Host "done: $msi" -ForegroundColor Green
Write-Host "sha256: $hash" -ForegroundColor Green
