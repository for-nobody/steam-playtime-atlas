#Requires -Version 5.1
[CmdletBinding()]
param([string]$Kit)
if (!$PSBoundParameters.ContainsKey('Kit')) { $Kit=$PSScriptRoot }
$ErrorActionPreference='Stop'
$base=[IO.Path]::GetFullPath($Kit).TrimEnd('\')+'\'
foreach ($item in $base,(Join-Path $Kit 'MANIFEST.sha256')) {
    if ([IO.File]::GetAttributes($item) -band [IO.FileAttributes]::ReparsePoint){throw 'Redirected kit or manifest'}
}
$seen=@{}
foreach($line in [IO.File]::ReadAllLines((Join-Path $Kit 'MANIFEST.sha256'))) {
    if($line -cnotmatch '^([A-F0-9]{64})  ([^:]+)$'){throw 'Invalid manifest line'}
    $expected=$Matches[1]
    $relative=$Matches[2]
    if($seen.ContainsKey($relative) -or $relative -match '(^|/)\.\.?(/|$)' -or $relative.Contains('\')){throw 'Invalid manifest name'}
    $path=[IO.Path]::GetFullPath((Join-Path $Kit $relative))
    if(!$path.StartsWith($base,[StringComparison]::OrdinalIgnoreCase)){throw 'Out of kit'}
    $cursor=$path
    while ($cursor.Length -ge $base.Length) {
        if ([IO.File]::GetAttributes($cursor) -band [IO.FileAttributes]::ReparsePoint){throw 'Redirected file'}
        $cursor=[IO.Path]::GetDirectoryName($cursor)
    }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -cne $expected) {throw "Checksum mismatch $relative"}
    $seen[$relative]=$true
}
foreach($required in 'source/Cargo.lock','source/scripts/verify-m7.ps1','source/tests/report/browser.cjs','samples/dashboard.html','source/docs/tasks/README.md','RECEIPT.md','Enter-Atlas.ps1') {
    if (!$seen.ContainsKey($required)){throw "Missing $required"}
}
$queue=[Collections.Generic.Queue[string]]::new()
$queue.Enqueue($base)
while($queue.Count){
    foreach($entry in [IO.Directory]::EnumerateFileSystemEntries($queue.Dequeue())){
        $meta=[IO.File]::GetAttributes($entry)
        if ($meta -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected link'}
        if ($meta -band [IO.FileAttributes]::Directory){$queue.Enqueue($entry);continue}
        $name=$entry.Substring($base.Length).Replace('\','/')
        if($name -cne 'MANIFEST.sha256' -and !$seen.ContainsKey($name)){throw 'Unknown file in sealed kit'}
    }
}
Write-Host "KIT PASS files=$($seen.Count) manifest=$((Get-FileHash -LiteralPath (Join-Path $Kit 'MANIFEST.sha256')).Hash)"
