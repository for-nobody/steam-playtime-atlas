#Requires -Version 5.1
# Local packaging only. Supply the separately reviewed third-party notices.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedExeSha,
    [Parameter(Mandatory)][string]$NoticeFile,
    [Parameter(Mandatory)][string]$OutDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$driver = Join-Path $PSScriptRoot 'm10-release.cjs'
if (!$env:CARGO_TARGET_DIR) { throw 'Set the final CARGO_TARGET_DIR' }
$exe = (Resolve-Path -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'release\PlaytimeAtlas.exe')).Path
$notice = (Resolve-Path -LiteralPath $NoticeFile).Path
if ($OutDir -notmatch '^[a-zA-Z]:\\') { throw 'Use an absolute local output directory' }
$out = [IO.Path]::GetFullPath($OutDir)
if (($out+'\').StartsWith(($root+'\'),[StringComparison]::OrdinalIgnoreCase) -or
    (Test-Path -LiteralPath $out)) { throw 'Use a NEW directory outside the repository' }
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $ExpectedExeSha) {
    throw 'Final executable hash mismatch'
}
$terms = [IO.File]::ReadAllText($notice)
if ($terms -notmatch 'SQLCipher' -or $terms -notmatch 'OpenSSL' -or
    $terms -match '(?i)\b(TODO|FIXME|PLACEHOLDER)\b') { throw 'Review third-party notices' }
$null = New-Item -ItemType Directory -Path $out
$stage = Join-Path $out 'stage'
$verify = Join-Path $out 'unpacked'
$null = New-Item -ItemType Directory -Path $stage
$zipName = 'SteamPlaytimeAtlas-v1.1.0-windows-x64.zip'
$zip = Join-Path $out $zipName
Copy-Item -LiteralPath $exe -Destination (Join-Path $stage 'PlaytimeAtlas.exe')
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE')
Copy-Item -LiteralPath (Join-Path $root 'docs\design\M10\QUICKSTART.md') -Destination (Join-Path $stage 'QUICKSTART.md')
Copy-Item -LiteralPath $notice -Destination (Join-Path $stage 'THIRD-PARTY-NOTICES.txt')
function Test-AtlasDistribution([string]$Folder) {
    & node.exe $driver audit $Folder $ExpectedExeSha $notice
    if ($LASTEXITCODE -ne 0) { throw 'Distribution audit failed' }
}
Test-AtlasDistribution $stage
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $verify)
Test-AtlasDistribution $verify
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
$sum = Join-Path $out 'SHA256SUMS.txt'
[IO.File]::WriteAllText($sum, "$hash  $zipName" + [Environment]::NewLine, [Text.Encoding]::ASCII)
Write-Output ("M10 PACKAGE zip_bytes={0} sha256={1}" -f (Get-Item -LiteralPath $zip).Length,$hash)
Write-Output ('M10 ASSETS ' + $zipName + ' SHA256SUMS.txt')
