<#
.SYNOPSIS
    已更名为 sync-engine.ps1（现在同时同步 lw-ai / lw-core / lw-server）。

.DESCRIPTION
    保留本文件只为兼容旧文档/习惯；实际工作委托给同目录的 sync-engine.ps1。

.EXAMPLE
    pwsh scripts/sync-lw-ai.ps1
#>
[CmdletBinding()]
param(
    [string]$Source = ''
)

$ErrorActionPreference = 'Stop'
$scriptDir = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Path }
Write-Warning 'sync-lw-ai.ps1 is deprecated; use scripts/sync-engine.ps1'
& (Join-Path $scriptDir 'sync-engine.ps1') -Source $Source
