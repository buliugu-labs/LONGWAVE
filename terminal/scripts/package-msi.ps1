# 打 Windows MSI 安装包（WiX v3：heat 收割 static + candle + light）—— Longwave 终端
# 用法：powershell -ExecutionPolicy Bypass -File scripts\package-msi.ps1 [-OutDir <dir>] [-WixDir <dir>] [-PayloadDir <dir>]
# 产物（<OutDir> 默认 release\<ver>\）：
#   Longwave-<ver>-windows-x64.msi / .wixpdb（light -pdbout，与 msi 同名）
#   Longwave-<ver>-windows-x64.zip（免安装包，顶层 Longwave\ 目录）+ .sha256
#   Longwave\（免安装载荷目录，与 zip 内容一致）
# 载荷（默认从构建产物自动组装；-PayloadDir 可指向已备好同名文件的目录）：
#   Longwave.exe        <- src-tauri\target\release\lw-shell.exe（改名）
#   longwave-server.exe <- longwave\target\release\longwave-server.exe
#   static\             <- longwave\web-ui\build\client
# 完整构建顺序（MSI 之前）：
#   1. cd longwave\web-ui  && pnpm run build        （产 build\client）
#   2. cd longwave         && cargo build --release -p lw-server
#   3. cd src-tauri        && cargo build --release （产 lw-shell.exe）
#   4. powershell -ExecutionPolicy Bypass -File scripts\package-msi.ps1
# 依赖：WiX v3.11 独立二进制（%LOCALAPPDATA%\lw-build-tools\wix311，与
#       station\scripts\package-msi.ps1 同源；首次运行自动下载，或 -WixDir
#       指定已有目录，如 D:\dev\lw-wsl-scratch\wix311）
param(
    [string]$OutDir = "",
    [string]$WixDir = "",
    [string]$PayloadDir = "",
    [string]$Label = ""
)

$ErrorActionPreference = "Stop"
$terminal = Split-Path $PSScriptRoot -Parent   # terminal/
$repo = Split-Path $terminal -Parent           # LONGWAVE/

# --- 版本号（单一真源：longwave\Cargo.toml [workspace.package]） ---
$versionLine = Get-Content (Join-Path $terminal "longwave\Cargo.toml") |
    Select-String -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw "cannot read version from longwave\Cargo.toml" }
$version = $versionLine.Matches[0].Groups[1].Value

# 文件名/输出目录后缀（beta 包用，如 -Label "-beta" -> Longwave-1.8.14-beta-windows-x64.*；
# MSI 内部 Version 仍为纯数字 $version，WiX 不接受非数字段）
$fileTag = "$version$Label"

if (-not $OutDir) { $OutDir = Join-Path $repo "release\$fileTag" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# --- WiX 工具链（缓存 + 自动下载，同 station 脚本逻辑） ---
if (-not $WixDir) { $WixDir = Join-Path $env:LOCALAPPDATA "lw-build-tools\wix311" }
$candle = Join-Path $WixDir "candle.exe"
$light = Join-Path $WixDir "light.exe"
$heat = Join-Path $WixDir "heat.exe"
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
foreach ($t in @($candle, $light, $heat, $uiExt)) {
    if (-not (Test-Path $t)) { throw "missing WiX tool: $t" }
}

# --- staging（与免安装包 zip 内容一致；载荷统一放 <stage>\Longwave\，
#     与 zip 内顶层目录、安装目录布局三者同名） ---
$stage = Join-Path $OutDir ".msi-stage-$version"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
$payload = Join-Path $stage "Longwave"
New-Item -ItemType Directory -Force -Path $payload | Out-Null
# --- VC++ 运行时 DLL 随包携带：longwave-server.exe 动态链接 VCRUNTIME140.dll，
#     干净系统（无 VC++ redist）会弹「找不到 VCRUNTIME140.dll」系统错误；
#     从 System32 拷一份进载荷（MSI 与 zip 共用），加载器优先搜应用目录。 ---
$vcDll = Join-Path $env:SystemRoot "System32\VCRUNTIME140.dll"
if (-not (Test-Path $vcDll)) { throw "VCRUNTIME140.dll not found in $env:SystemRoot\System32" }
Copy-Item $vcDll (Join-Path $payload "VCRUNTIME140.dll") -Force
if (-not $PayloadDir) {
    $shellExe = Join-Path $terminal "src-tauri\target\release\lw-shell.exe"
    $serverExe = Join-Path $terminal "longwave\target\release\longwave-server.exe"
    $staticDir = Join-Path $terminal "longwave\web-ui\build\client"
    foreach ($p in @($shellExe, $serverExe, $staticDir)) {
        if (-not (Test-Path $p)) { throw "payload input missing: $p (run builds first)" }
    }
    Copy-Item $shellExe (Join-Path $payload "Longwave.exe")
    Copy-Item $serverExe (Join-Path $payload "longwave-server.exe")
    Copy-Item $staticDir (Join-Path $payload "static") -Recurse
} else {
    foreach ($n in @("Longwave.exe", "longwave-server.exe", "static")) {
        if (-not (Test-Path (Join-Path $PayloadDir $n))) { throw "payload missing $n in $PayloadDir" }
    }
    Copy-Item (Join-Path $PayloadDir "Longwave.exe") $payload
    Copy-Item (Join-Path $PayloadDir "longwave-server.exe") $payload
    Copy-Item (Join-Path $PayloadDir "static") (Join-Path $payload "static") -Recurse
}
$iconFile = Join-Path $terminal "src-tauri\icons\icon.ico"
if (-not (Test-Path $iconFile)) { throw "icon missing: $iconFile" }

# --- heat：static\ 收割为 ComponentGroup StaticFiles（文件名带哈希、逐次变化，不能枚举） ---
# 注意：-var 会把收割根路径整体替换为变量引用，static 片段必须用独立变量
# StaticDir（= <stage>\Longwave\static），不能与主 wxs 的 SrcDir（= <stage>\Longwave）混用。
$heatOut = Join-Path $stage "heat-static.wxs"
Write-Host "heat (static) ..." -ForegroundColor Cyan
& $heat dir (Join-Path $payload "static") -cg StaticFiles -dr INSTALLFOLDER -gg -sfrag -sreg -var var.StaticDir -out $heatOut
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "heat failed" }

# --- candle（编译 .wxs -> .wixobj；-d 参数整体加引号防 PS 5.1 拆坏） ---
$objMain = Join-Path $stage "longwave.wixobj"
$objStatic = Join-Path $stage "heat-static.wixobj"
Write-Host "candle ..." -ForegroundColor Cyan
& $candle -arch x64 "-dVersion=$version" "-dSrcDir=$payload" "-dIconFile=$iconFile" -ext $uiExt -out $objMain (Join-Path $PSScriptRoot "..\installer\longwave.wxs")
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "candle (main) failed" }
& $candle -arch x64 "-dStaticDir=$(Join-Path $payload 'static')" -ext $uiExt -out $objStatic $heatOut
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "candle (static) failed" }

# --- light（链接 .wixobj -> .msi；-pdbout 显式钉住 .wixpdb 输出——light 默认
#     就会在 msi 旁产同名 .wixpdb，历史正式包的 .wixpdb 即此产物，非手工打造） ---
$msi = Join-Path $OutDir "Longwave-$fileTag-windows-x64.msi"
$pdb = Join-Path $OutDir "Longwave-$fileTag-windows-x64.wixpdb"
if (Test-Path $msi) { Remove-Item -Force $msi }
if (Test-Path $pdb) { Remove-Item -Force $pdb }
Write-Host "light ..." -ForegroundColor Cyan
& $light -ext $uiExt -pdbout $pdb $objMain $objStatic -out $msi
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "light failed" }

# --- 免安装包 zip（与 MSI 载荷一致；用 bsdtar：条目名以 / 分隔，与历史包一致。
#     PS 5.1 自带 Compress-Archive 条目名用 \ 分隔，不可用） ---
$zip = Join-Path $OutDir "Longwave-$fileTag-windows-x64.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
$tar = Join-Path $env:SystemRoot "System32\tar.exe"
if (-not (Test-Path $tar)) { throw "tar.exe (bsdtar, Win10+ 自带) not found" }
Write-Host "zip ..." -ForegroundColor Cyan
& $tar -a -cf $zip -C $stage Longwave
if ($LASTEXITCODE -ne 0) { Remove-Item -Recurse -Force $stage; throw "zip failed" }

# --- 免安装载荷目录（与 zip 内容一致，直接拷去即用） ---
$payloadOut = Join-Path $OutDir "Longwave"
if (Test-Path $payloadOut) { Remove-Item -Recurse -Force $payloadOut }
Copy-Item $payload $payloadOut -Recurse

# --- sha256 sidecar + 清理 staging ---
foreach ($f in @($msi, $zip)) {
    $hash = (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
    Set-Content -Path "$f.sha256" -Value "$hash  $(Split-Path $f -Leaf)" -Encoding ascii
    Write-Host "sha256 $(Split-Path $f -Leaf): $hash" -ForegroundColor Green
}
Remove-Item -Recurse -Force $stage

Write-Host "done: $msi / $zip / $payloadOut" -ForegroundColor Green
