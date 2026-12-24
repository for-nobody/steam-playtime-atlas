#Requires -Version 5.1
$ErrorActionPreference='Stop'
$expected=[ordered]@{
    target='report-group-count'
    empty='report-group-count'
    assertion='node-analytics'
    browser='node-browser'
    timeout='timeout'
    cleanup='cleanup-errors-1'
}
$bad=0
foreach($name in $expected.Keys) {
    $out=& "$PSHOME\powershell.exe" -NoProfile -File (Join-Path $PSScriptRoot 'verify-m1.ps1') -ProbeFailure $name
    $status=$LASTEXITCODE
    $text=$out -join [char]10
    if ($status -ne 1 -or !$text.Contains("FAIL negative/$name category=$($expected[$name]) ") -or
        !$text.Contains('PASS negative/subsequent-check')) {
        $bad++
        Write-Host "FAIL negative $name exit=$status"
    } else { Write-Host "PASS negative $name rejected=$status" }
}
if ($bad) { exit 1 }
exit 0
