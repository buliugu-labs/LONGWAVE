<#
.SYNOPSIS
    从姊妹仓库同步 lw-ai / lw-core / lw-server 源码快照到 vendor/。

.DESCRIPTION
    station 的 /v1 依赖 lw-ai，/api 账号引擎依赖 lw-core + lw-server。
    开发期上游位于 ../rikkahub_windows/longwave/crates。为了 CI 自包含，仓库保留
    三份只读快照；本脚本只覆盖 src/ 与 assets/，保留各目录下的 Cargo.toml/LICENSE
    （显式依赖版本，不依赖上游 workspace 继承）。

.PARAMETER Source
    上游 crates 目录；默认 ../rikkahub_windows/longwave/crates。

.EXAMPLE
    pwsh scripts/sync-engine.ps1

.EXAMPLE
    pwsh scripts/sync-engine.ps1 -Source D:\dev\rikkahub_windows\longwave\crates
#>
[CmdletBinding()]
param(
    [string]$Source = ''
)

$ErrorActionPreference = 'Stop'

$scriptPath = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Path }
$repoRoot = Split-Path -Parent $scriptPath
if (-not $Source) {
    $Source = Join-Path $repoRoot '..\rikkahub_windows\longwave\crates'
}
if (-not (Test-Path $Source)) {
    throw "engine sources not found: $Source`nPass -Source <path> if the sibling repo is elsewhere."
}
$Source = (Resolve-Path $Source).Path

$crates = @(
    @{ Name = 'lw-ai';     Dirs = @('src') },
    @{ Name = 'lw-core';   Dirs = @('src', 'assets') },
    @{ Name = 'lw-server'; Dirs = @('src', 'assets') }
)

foreach ($crate in $crates) {
    $sourceDir = Join-Path $Source $crate.Name
    $targetDir = Join-Path $repoRoot ('vendor\' + $crate.Name)
    if (-not (Test-Path $sourceDir)) {
        throw "missing upstream crate: $sourceDir"
    }
    if (-not (Test-Path (Join-Path $targetDir 'Cargo.toml'))) {
        throw "vendored manifest missing: $(Join-Path $targetDir 'Cargo.toml')"
    }
    foreach ($dir in $crate.Dirs) {
        $from = Join-Path $sourceDir $dir
        $to = Join-Path $targetDir $dir
        if (-not (Test-Path $from)) {
            throw "missing upstream directory: $from"
        }
        Write-Host "Syncing $($crate.Name)/$dir"
        if (Test-Path $to) {
            Remove-Item -Recurse -Force $to
        }
        Copy-Item -Recurse -Force $from $to
    }
}

Write-Host 'Vendored snapshots updated. Formatting and checking...'
# 上游不强制 rustfmt；vendor 是 path 依赖，会被 `cargo fmt --all` / CI 覆盖检查。
& cargo fmt --all
if ($LASTEXITCODE -ne 0) { throw "cargo fmt failed" }
Write-Host 'Run: cargo check --workspace'
