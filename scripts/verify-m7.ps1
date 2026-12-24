#Requires -Version 5.1
[CmdletBinding()]
param([switch]$PauseForMonitor)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$oldTarget=$env:CARGO_TARGET_DIR
try {
    $root=Split-Path -Parent $PSScriptRoot
    $temp=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    if (!$oldTarget) { $env:CARGO_TARGET_DIR=Join-Path $temp ('atlas-build-'+[guid]::NewGuid().ToString('N')) }
    foreach ($location in @($temp,$env:CARGO_TARGET_DIR,$env:CARGO_HOME,$env:ATLAS_RELEASE_TARGET_DIR)) {
        if (!$location) { continue }
        if ($location -notmatch '^[a-zA-Z]:\\' -or ([IO.Path]::GetFullPath($location)+'\').StartsWith(($root+'\'),[StringComparison]::OrdinalIgnoreCase)) {
            throw 'Build/cache/temp must be on a local drive outside the checkout'
        }
    }
    if (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'SteamPlaytimeAtlas')) {throw 'A clean, isolated account is required'}
    foreach ($name in 'cargo.exe','rustc.exe','cl.exe','dumpbin.exe','node.exe') {
        $null=Get-Command $name -CommandType Application -ErrorAction Stop
    }
    if (!$env:ATLAS_TEST_SQLITE3 -or !(Test-Path -LiteralPath $env:ATLAS_TEST_SQLITE3 -PathType Leaf)) { throw 'Missing SQLite control' }
    # All success paths supply explicit synthetic sources. Formal launches with
    # automatic discovery are rejected before discovery in the shared driver.
    & (Join-Path $PSScriptRoot 'verify-m1.ps1') -IncludeReport -BuildTimeoutSeconds 3600 -PauseForMonitor:$PauseForMonitor
    $code=$LASTEXITCODE
} catch {
    Write-Host "M7 BLOCKED preflight line=$($_.InvocationInfo.ScriptLineNumber) category=$($_.Exception.GetType().Name)"
    $code=1
} finally { $env:CARGO_TARGET_DIR=$oldTarget }
exit $code
