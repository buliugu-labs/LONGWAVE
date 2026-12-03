<#
.SYNOPSIS
    从姊妹仓库同步 lw-ai 源码快照到 vendor/lw-ai。

.DESCRIPTION
    station 的 /v1 依赖 lw-ai。开发期上游位于
    ../rikkahub_windows/longwave/crates/lw-ai。为了 CI 自包含，仓库保留一份
    只读快照；本脚本把上游 src/ 复制过来，并保留 vendor/lw-ai/Cargo.toml
    （含显式依赖版本，不依赖上游 workspace 继承）。

.PARAMETER Source
    上游 lw-ai 目录；默认 ../rikkahub_windows/longwave/crates/lw-ai。

.EXAMPLE
    pwsh scripts/sync-lw-ai.ps1
#>
[CmdletBinding()]
param(
    [string]$Source = (Join-Path (Split-Path -Parent $PSScriptRoot) '..\rikkahub_windows\longwave\crates\lw-ai')
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$target = Join-Path $repoRoot 'vendor\lw-ai'
$sourceSrc = Join-Path $Source 'src'
$targetSrc = Join-Path $target 'src'

if (-not (Test-Path $sourceSrc)) {
    throw "lw-ai source not found: $sourceSrc`nPass -Source <path> if the sibling repo is elsewhere."
}
if (-not (Test-Path (Join-Path $target 'Cargo.toml'))) {
    throw "vendored manifest missing: $(Join-Path $target 'Cargo.toml')"
}

Write-Host "Syncing lw-ai from $sourceSrc"
if (Test-Path $targetSrc) {
    Remove-Item -Recurse -Force $targetSrc
}
Copy-Item -Recurse -Force $sourceSrc $targetSrc

Write-Host "Vendored snapshot updated. Run: cargo check --workspace"
