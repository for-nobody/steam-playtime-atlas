[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][ValidateSet('Quick','Candidate')][string]$Mode,
    [switch]$Desktop,
    [ValidateSet('Missing','Duplicate','Empty','Child')][string]$Fault
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$opt='auto'
if($Desktop) {
    if($Mode -ne 'Candidate' -or $Fault) {throw 'Desktop needs Candidate'}
    # This explicit switch attests a clean disposable guest and permission to use the default browser.
    $identity=[Security.Principal.WindowsIdentity]::GetCurrent()
    if(([Security.Principal.WindowsPrincipal]::new($identity)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){
        throw 'Use an ordinary guest account'
    }
    if(@(Get-NetAdapter -ErrorAction Stop | Where-Object Status -eq 'Up').Count -ne 0){throw 'Disconnect guest networking first'}
    if([Environment]::OSVersion.Version.Build -lt 22000 -or ![Environment]::Is64BitOperatingSystem){throw 'Windows 11 x64 required'}
    $opt='desktop'
}
Push-Location -LiteralPath $root
try {
    $node=(Get-Command node.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    & $node (Join-Path $PSScriptRoot 'm8-verify.cjs') $Mode $opt $Fault
    $code=$LASTEXITCODE
} finally { Pop-Location }
exit $code
