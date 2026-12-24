#Requires -Version 5.1
[CmdletBinding()]
param([switch]$PauseForMonitor)

& (Join-Path $PSScriptRoot 'verify-m1.ps1') -IncludeResident -BuildTimeoutSeconds 2700 -PauseForMonitor:$PauseForMonitor
exit $LASTEXITCODE
