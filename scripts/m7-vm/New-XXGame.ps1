#Requires -Version 5.1
# Create only synthetic files in a fresh directory. No registration or app launch.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Work)
$ErrorActionPreference='Stop'
$workRoot=[IO.Path]::GetFullPath($Work)
if ($workRoot -notmatch '^[a-zA-Z]:\\' -or !(Test-Path -LiteralPath $workRoot -PathType Container)){throw 'Local test work directory required'}
$dir=Join-Path $workRoot 'synthetic'
$steam=Join-Path $dir 'Steam'
$null=New-Item -ItemType Directory -Path $dir
$null=New-Item -ItemType Directory -Path "$steam\logs","$steam\steamapps"
$encoding=[Text.UTF8Encoding]::new($false)
function Write-AtlasSample([string]$Name,[string[]]$Rows){
    $stream=[IO.File]::Open((Join-Path $steam $Name),[IO.FileMode]::CreateNew)
    try {
        $bytes=$encoding.GetBytes(($Rows -join ([string][char]13+[char]10))+[char]13+[char]10)
        $stream.Write($bytes,0,$bytes.Length)
    } finally { $stream.Dispose() }
}
$prior=(Get-Date).Date.AddDays(-2).ToString('yyyy-MM-dd',[Globalization.CultureInfo]::InvariantCulture)
Write-AtlasSample 'logs\gameprocess_log.previous.txt' @(
    "[$prior 18:00:00] AppID 81000101 adding PID 4101",
    "[$prior 19:00:00] AppID 81000102 adding PID 4102")
Write-AtlasSample 'logs\gameprocess_log.txt' @(
    "[$prior 21:00:00] AppID 81000102 no longer tracking PID 4102",
    "[$prior 21:00:00] Remove 81000102 from running list",
    "[$prior 23:00:00] AppID 81000101 no longer tracking PID 4101",
    "[$prior 23:00:00] Remove 81000101 from running list")
Write-AtlasSample 'steamapps\libraryfolders.vdf' @('"libraryfolders"','{','"0"','{',('"path" "'+$steam.Replace('\','\\')+'"'),'}','}')
foreach($id in '81000101','81000102'){
    Write-AtlasSample "steamapps\appmanifest_$id.acf" @('"AppState"','{',('"appid" "'+$id+'"'),'"name" "XXGame"','}')
}
Write-Host 'XXGame created. Two logs, six lines, two distinct synthetic app IDs. No registry changes.'
