#Requires -Version 5.1
# Run only after checking the original archive SHA-256 out of band.
[CmdletBinding()]
param([switch]$BuildTools)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$base=[IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')+'\'
$list=$base+'MANIFEST.sha256'
foreach($item in @($base,$list)){
    if([IO.File]::GetAttributes($item) -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected link'}
}
$expected=@{}
foreach($line in [IO.File]::ReadAllLines($list)){
    if($line -cnotmatch '^([0-9A-F]{64})  ([^:\x00-\x1f\\]+)$'){throw 'Invalid manifest entry'}
    $name=$Matches[2]
    if($name -match '(^/|//|(^|/)\.{1,2}(/|$)|[. ](/|$))' -or $expected.ContainsKey($name) -or $name -eq 'MANIFEST.sha256'){
        throw 'Unsafe or duplicate path'
    }
    $expected[$name]=$line.Substring(0,64)
}
$required=if($BuildTools){
    'BUILD.txt','Enter-Build.ps1','tools/RustPortable/bin/cargo.exe','tools/native-perl/perl/bin/perl.exe',
    'tools/openssl/lib/libcrypto.lib','tools/openssl/lib/libssl.lib'
}else{
    'START-HERE.md','CODEX-PROMPT.txt','BUILD.txt','CODE.sha256','CHANGES.txt','Run-M8.ps1','RECEIPT.md',
    'source/Cargo.lock','source/scripts/m8-verify.cjs',
    'tools/node/node.exe','tools/node/node_modules/playwright/package.json',
    'candidate/release/PlaytimeAtlas.exe','runner/timing_snapshot.exe','runner/resident_product.exe'
}
if(!$BuildTools){
    # The sealed R14 snapshot predates the maintainer's M8 archive decision.
    $active=$expected.ContainsKey('source/docs/tasks/M8D_PRODUCT_AND_ACCEPTANCE.md')
    $archived=$expected.ContainsKey('source/docs/tasks/complete_tasks/M8D_PRODUCT_AND_ACCEPTANCE.md')
    if($active -eq $archived){throw 'Expected exactly one M8D task card'}
}
foreach($name in ($required+@('Verify-Kit.ps1'))){
    if(!$expected.ContainsKey($name)){throw "Missing required file $name"}
}
$count=$expected.Count
$queue=[Collections.Generic.Queue[string]]::new()
$queue.Enqueue($base)
while($queue.Count){
    foreach($item in [IO.Directory]::EnumerateFileSystemEntries($queue.Dequeue())){
        $meta=[IO.File]::GetAttributes($item)
        if($meta -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected reparse point'}
        if($meta -band [IO.FileAttributes]::Directory){$queue.Enqueue($item);continue}
        $name=$item.Substring($base.Length).Replace('\','/')
        if($name -ceq 'MANIFEST.sha256'){continue}
        if(!$expected.ContainsKey($name)){throw 'Unlisted file in sealed kit'}
        if((Get-FileHash -LiteralPath $item -Algorithm SHA256).Hash -cne $expected[$name]){throw "File mismatch $name"}
        $expected.Remove($name)
    }
}
if($expected.Count){throw "Missing files $($expected.Count)"}
Write-Host "KIT PASS files=$count manifest=$((Get-FileHash -LiteralPath $list -Algorithm SHA256).Hash)"
