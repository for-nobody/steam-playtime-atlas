#Requires -Version 5.1
# Optional rebuild only. Dot-source from a fresh x64 VS Developer PowerShell.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Kit,[Parameter(Mandatory=$true)][string]$Work)
$ErrorActionPreference='Stop'
$AtlasTools=$PSScriptRoot
$AtlasKit=(Resolve-Path -LiteralPath $Kit).Path.TrimEnd('\')
$AtlasWork=[IO.Path]::GetFullPath($Work).TrimEnd('\')
if(!$env:VCToolsInstallDir -or !(Get-Command cl.exe -ErrorAction SilentlyContinue) -or $env:VSCMD_ARG_TGT_ARCH -ne 'x64'){
    throw 'Use the x64 VS Developer PowerShell with the Windows SDK'
}
& "$AtlasTools\Verify-Kit.ps1" -BuildTools
& "$AtlasKit\Verify-Kit.ps1"
if((Get-Content -LiteralPath "$AtlasTools\BUILD.txt") -cnotcontains ('SOURCE '+(Get-FileHash -LiteralPath "$AtlasKit\CODE.sha256").Hash)){
    throw 'This source snapshot does not match the offline tool kit'
}
if($AtlasWork -notmatch '^[a-zA-Z]:\\' -or $AtlasWork.Length -gt 48 -or (Test-Path -LiteralPath $AtlasWork) -or
    $AtlasWork.StartsWith($AtlasKit+'\',[StringComparison]::OrdinalIgnoreCase) -or
    $AtlasWork.StartsWith($AtlasTools+'\',[StringComparison]::OrdinalIgnoreCase)){
    throw 'Choose a new, short local work directory outside both archives'
}
$AtlasSource=Join-Path $AtlasKit 'source'
$env:Path="$AtlasTools\tools\RustPortable\bin;$AtlasKit\tools\node;$env:Path"
$env:NODE_PATH="$AtlasKit\tools\node\node_modules"
$env:OPENSSL_DIR="$AtlasTools\tools\openssl"
$env:OPENSSL_NO_VENDOR='1'
$env:OPENSSL_STATIC='1'
$env:OPENSSL_SRC_PERL="$AtlasTools\tools\native-perl\perl\bin\perl.exe"
$env:OPENSSL_RUST_USE_NASM='0'
$env:ATLAS_M8_TEST_LAYOUT=$null
$env:CARGO_NET_OFFLINE='true'
$env:CARGO_HOME="$AtlasWork\cargo"
$env:CARGO_TARGET_DIR="$AtlasWork\target"
$env:TEMP="$AtlasWork\tmp"
$env:TMP=$env:TEMP
$env:CARGO_ENCODED_RUSTFLAGS=@("--remap-path-prefix=$env:USERPROFILE=/local","--remap-path-prefix=$AtlasWork=/build","--remap-path-prefix=$AtlasSource=/source") -join [char]31
$null=New-Item -ItemType Directory -Path $env:CARGO_HOME,$env:TEMP
Copy-Item -LiteralPath "$AtlasTools\cache\registry" -Destination $env:CARGO_HOME -Recurse
Set-Location -LiteralPath $AtlasSource
& cargo.exe metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | Out-Null
if($LASTEXITCODE){throw 'Missing offline dependency or tool'}
Write-Host 'Ready for an optional separate rebuild. The sealed VM run always uses the packaged candidate.'
