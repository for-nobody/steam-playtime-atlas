#Requires -Version 5.1
[CmdletBinding()]
param([switch]$PauseForMonitor)

$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'verify-m1.ps1') -IncludeCollection -PauseForMonitor:$PauseForMonitor
exit $LASTEXITCODE
