#Requires -Version 5.1
# Windows x64, local files only. The Node driver verifies the build and source
# fingerprints before staging, after extraction and on every later audit.
[CmdletBinding(DefaultParameterSetName='Package')]
param(
    [Parameter(Mandatory,ParameterSetName='Package')][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedExeSha,
    [Parameter(Mandatory,ParameterSetName='Package')][string]$NoticeFile,
    [Parameter(Mandatory,ParameterSetName='Inspect')][switch]$Inspect,
    [Parameter(Mandatory)][string]$OutDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($OutDir -notmatch '^[a-zA-Z]:\\') { throw 'Use an absolute local output path' }
$out = [IO.Path]::GetFullPath($OutDir)
$driver = Join-Path $PSScriptRoot 'm11-release.cjs'
$stage = Join-Path $out 'stage'
$zipName = 'SteamPlaytimeAtlas-v1.1.1-windows-x64.zip'
$zip = Join-Path $out $zipName
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Test-AtlasM11Archive {
    $names = @('LICENSE', 'PlaytimeAtlas.exe', 'QUICKSTART.md', 'THIRD-PARTY-NOTICES.txt')
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        if ($archive.Entries.Count -ne $names.Count) { throw 'Unexpected ZIP entry count' }
        foreach ($name in $names) {
            $entries = @($archive.Entries | Where-Object { $_.FullName -ceq $name })
            if ($entries.Count -ne 1) { throw "Missing, duplicate or unsafe ZIP entry for $name" }
            $file = Join-Path $stage $name
            $item = Get-Item -LiteralPath $file
            if ($entries[0].Length -ne $item.Length) { throw "Unexpected ZIP length for $name" }
            $stream = $entries[0].Open()
            try {
                $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
                if ($hash -cne (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash) {
                    throw "ZIP contents differ from stage for $name"
                }
            } finally {
                $stream.Dispose()
            }
        }
    } finally {
        $archive.Dispose()
    }
    Write-Output 'M11 ZIP members=4 byte_comparison=ok'
}

if ($Inspect) {
    Test-AtlasM11Archive
    exit 0
}

$notice = (Resolve-Path -LiteralPath $NoticeFile).Path
& node.exe $driver stage $out $ExpectedExeSha $notice
if ($LASTEXITCODE -ne 0) { throw 'M11 preflight or staging failed' }
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
Test-AtlasM11Archive
[IO.Compression.ZipFile]::ExtractToDirectory($zip, (Join-Path $out 'unpacked'))
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
$sum = Join-Path $out 'SHA256SUMS.txt'
[IO.File]::WriteAllText($sum, "$hash  $zipName`r`n", [Text.Encoding]::ASCII)
& node.exe $driver seal $out
if ($LASTEXITCODE -ne 0) { throw 'M11 distribution audit failed' }
Write-Output ('M11 ASSETS ' + $zipName + ' SHA256SUMS.txt')
