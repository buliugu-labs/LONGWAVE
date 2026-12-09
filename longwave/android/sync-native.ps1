# Rebuild liblw_android.so (arm64-v8a) and sync it into jniLibs/.
# jniLibs is gitignored (build artifact); run this after any lw-* Rust change.
# Requires: rustup target aarch64-linux-android, cargo-ndk, NDK r28b.
$ErrorActionPreference = 'Stop'
if (-not $env:ANDROID_NDK_HOME) {
    $env:ANDROID_NDK_HOME = 'D:\dev\android-sdk\ndk\28.1.13356709'
}
$workspace = Split-Path $PSScriptRoot -Parent   # longwave/ (Rust workspace root)
$staging = Join-Path $workspace 'target\ndk-staging'
Push-Location $workspace
try {
    cargo ndk -t arm64-v8a -o $staging build --release -p lw-android
    if ($LASTEXITCODE -ne 0) { throw "cargo-ndk failed with exit $LASTEXITCODE" }
} finally {
    Pop-Location
}
$abi = 'arm64-v8a'
$dstDir = Join-Path $PSScriptRoot "app\src\main\jniLibs\$abi"
New-Item -ItemType Directory -Force -Path $dstDir | Out-Null
Copy-Item (Join-Path $staging "$abi\liblw_android.so") $dstDir -Force
Write-Host "synced liblw_android.so -> $dstDir"
