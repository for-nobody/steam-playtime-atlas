#Requires -Version 5.1
# Dot-source in a disposable x64 VS Developer PowerShell. No machine changes.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Work,[ValidateSet('chrome','msedge')][string]$Browser='msedge')
$ErrorActionPreference='Stop'
$AtlasKit=$PSScriptRoot
& (Join-Path $AtlasKit 'Verify-Kit.ps1')
if (!$env:VCToolsInstallDir -or !(Get-Command cl.exe -ErrorAction SilentlyContinue)) {throw 'Use an x64 MSVC Developer PowerShell'}
$AtlasWork=[IO.Path]::GetFullPath($Work)
if($AtlasWork -notmatch '^[A-Za-z]:\\' -or $AtlasWork.Length -gt 48 -or $AtlasWork.StartsWith($AtlasKit,[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $AtlasWork)) {throw 'Choose a new short local work path outside the kit'}
if ((Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'SteamPlaytimeAtlas')) -or
    (Test-Path -LiteralPath 'HKCU:\Software\Valve\Steam') -or
    (Test-Path -LiteralPath 'HKLM:\Software\Valve\Steam') -or
    (Test-Path -LiteralPath 'HKLM:\Software\WOW6432Node\Valve\Steam') -or
    (Test-Path -LiteralPath (Join-Path $env:ProgramFiles Steam)) -or
    (Get-Process -Name PlaytimeAtlas,steam -ErrorAction SilentlyContinue)) { throw 'Use a clean, dedicated account and VM' }
$pf86=[Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
if ($pf86 -and (Test-Path -LiteralPath (Join-Path $pf86 Steam))) {throw 'Steam found'}
$AtlasSource=Join-Path $AtlasKit 'source'
$tools=Join-Path $AtlasKit 'tools'
$env:Path="$tools\RustPortable\bin;$tools\node;$env:Path"
$env:OPENSSL_SRC_PERL="$tools\native-perl\perl\bin\perl.exe"
$env:OPENSSL_RUST_USE_NASM='0'
$env:ATLAS_TEST_SQLITE3="$tools\sqlite3.exe"
$env:NODE_PATH="$tools\node\node_modules"
$env:ATLAS_TEST_BROWSER=$Browser
$env:CARGO_HOME="$AtlasWork\cargo"
$env:CARGO_TARGET_DIR="$AtlasWork\target"
$env:ATLAS_RELEASE_TARGET_DIR=$null
$env:CARGO_NET_OFFLINE='true'
$null=New-Item -ItemType Directory -Path "$AtlasWork\cargo"
Copy-Item -LiteralPath "$AtlasKit\cache\registry" -Destination $env:CARGO_HOME -Recurse
$null=New-Item -ItemType Directory -Path "$AtlasWork\tmp"
$env:TEMP="$AtlasWork\tmp"
$env:TMP=$env:TEMP
Copy-Item -LiteralPath "$AtlasKit\RECEIPT.md" -Destination "$AtlasWork\RECEIPT.md"
Set-Location -LiteralPath $AtlasWork
foreach($program in 'rustc.exe','cargo.exe','rustfmt.exe','clippy-driver.exe','node.exe') {
    & $program --version
    if($LASTEXITCODE) {throw 'Toolchain unavailable'}
}
& node.exe -p "require('playwright/package.json').version"
if ($LASTEXITCODE){throw 'Missing browser driver'}
& cargo.exe metadata --filter-platform x86_64-pc-windows-msvc --format-version 1 --offline --locked --manifest-path "$AtlasSource\Cargo.toml" | Out-Null
if ($LASTEXITCODE) {throw 'Metadata preflight failed'}
Write-Host 'PREFLIGHT ONLY. Verify the browser and network isolation. Follow START-HERE.md.'
