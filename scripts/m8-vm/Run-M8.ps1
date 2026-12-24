#Requires -Version 5.1
# Use a fresh ordinary PowerShell process. No global configuration is changed.
[CmdletBinding()]
param(
    [ValidateSet('Check','Auto','Desktop','Failure','T30Offline','T30Isolated')][string]$Mode='Check',
    [string]$Work,
    [switch]$ConfirmCleanVM,
    [switch]$ConfirmObserver,
    [switch]$ConfirmIsolatedNetwork
)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$ErrorView='CategoryView'
$start=Get-Date
$kit=[IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
& "$kit\Verify-Kit.ps1"
$hash=(Get-FileHash -Algorithm SHA256 -LiteralPath "$kit\candidate\release\PlaytimeAtlas.exe").Hash
$manifest=(Get-FileHash -Algorithm SHA256 -LiteralPath "$kit\MANIFEST.sha256").Hash
Write-Host "M8 Release SHA256 $hash"
if($Mode -eq 'Check'){exit 0}
if(![Environment]::Is64BitProcess -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64' -or [Environment]::OSVersion.Version.Build -lt 22000){
    throw 'Requires Windows 11 x64 and native x64 Windows PowerShell'
}
$observing=$Mode -in @('T30Offline','T30Isolated')
$interactive=$observing -or ($Mode -in @('Desktop','Failure'))
if($interactive){
    if(!$ConfirmCleanVM){throw 'Read START-HERE.md and confirm an offline, clean, disposable guest first'}
    $principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){
        throw 'Use an ordinary non-elevated account'
    }
    $up=@([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | Where-Object {
        $_.NetworkInterfaceType -ne 'Loopback' -and $_.OperationalStatus -eq 'Up'
    })
    if($observing -and !$ConfirmObserver){throw 'An independent observer with a positive control is required'}
    if($Mode -eq 'T30Isolated'){
        if(!$ConfirmIsolatedNetwork -or !$up.Count){throw 'Use an isolated switch with no egress only'}
        foreach($adapter in $up){
            if($adapter.GetIPProperties().GatewayAddresses.Count){throw 'Remove routing at the guest lab boundary first'}
        }
    }elseif($up.Count){throw 'Disconnect guest network adapters before desktop tests'}
    if((Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'SteamPlaytimeAtlas')) -or
        (Test-Path -LiteralPath 'HKCU:\Software\Valve\Steam') -or
        (Test-Path -LiteralPath 'HKLM:\Software\Valve\Steam') -or
        (Test-Path -LiteralPath 'HKLM:\Software\WOW6432Node\Valve\Steam') -or
        (Test-Path -LiteralPath (Join-Path $env:ProgramFiles 'Steam')) -or
        (Test-Path -LiteralPath (Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Steam')) -or
        (Get-Process -Name steam,PlaytimeAtlas -ErrorAction SilentlyContinue)){
        throw 'Existing app or Steam state. Use a clean guest. Do not remove user data.'
    }
}
if(!$Work){$Work=Join-Path ([IO.Path]::GetTempPath()) ('Atlas-M8-'+[guid]::NewGuid().ToString('N').Substring(0,10))}
$workDir=[IO.Path]::GetFullPath($Work).TrimEnd('\')
if($workDir -notmatch '^[a-zA-Z]:\\' -or $workDir.Length -gt 100 -or
    $workDir.StartsWith($kit+'\',[StringComparison]::OrdinalIgnoreCase) -or (Test-Path -LiteralPath $workDir)){
    throw 'Choose a fresh short local work path outside this kit'
}
$drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($workDir))
if($drive.DriveType -ne 'Fixed' -or $drive.DriveFormat -ne 'NTFS'){throw 'Use a fixed local NTFS disk'}
foreach($top in @($kit,[IO.Path]::GetDirectoryName($workDir))){
    $current=[IO.DirectoryInfo]::new($top)
    while($current){
        if(!$current.Exists -or ($current.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Missing or redirected parent'}
        $current=$current.Parent
    }
}
$null=New-Item -ItemType Directory -Path $workDir
Copy-Item -LiteralPath "$kit\RECEIPT.md" -Destination $workDir
$null=New-Item -ItemType Directory -Path "$workDir\tmp"
$env:TEMP="$workDir\tmp"
$env:TMP=$env:TEMP
$nodeDir=Join-Path $kit 'tools\node'
foreach($name in [Environment]::GetEnvironmentVariables().Keys){
    if($name -match '^(ATLAS_|PW_|PLAYWRIGHT_|NODE_|DEBUG$|RUST_LOG$|RUST_BACKTRACE$)'){
        [Environment]::SetEnvironmentVariable($name,$null,'Process')
    }
}
$env:NODE_PATH="$nodeDir\node_modules"
$env:PATH="$nodeDir;$env:SystemRoot\System32;$env:SystemRoot"
$env:ATLAS_M8_WORK=$workDir
$env:ATLAS_M8_KIT_MODE='kit-'+$Mode.ToLowerInvariant()
$env:PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD='1'
$env:CARGO_NET_OFFLINE='true'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
Write-Host "Local receipt folder (do not share this path): $workDir"
if($observing){
    . "$kit\Observe.ps1"
    & "$kit\Verify-Kit.ps1"
    if((Get-FileHash -Algorithm SHA256 -LiteralPath "$kit\MANIFEST.sha256").Hash -ne $manifest){throw 'Manifest changed'}
    exit 0
}
$code=1
try {
    & "$nodeDir\node.exe" "$kit\source\scripts\m8-verify.cjs" Candidate $env:ATLAS_M8_KIT_MODE
    $code=$LASTEXITCODE
    if(!(Test-Path -LiteralPath "$workDir\summary.json" -PathType Leaf)){throw 'No receipt from guest runner'}
    $row=Get-Content -LiteralPath "$workDir\summary.json" -Raw -Encoding UTF8 | ConvertFrom-Json
    if($row.release -ne $hash -or $code -ne $row.exit){throw 'Receipt and candidate mismatch'}
    & "$kit\Verify-Kit.ps1"
    if((Get-FileHash -Algorithm SHA256 -LiteralPath "$kit\MANIFEST.sha256").Hash -ne $manifest){throw 'Manifest changed during observation'}
    [IO.Directory]::Delete("$workDir\tmp",$false)
    $ms=[int]((Get-Date)-$start).TotalMilliseconds
    $meta=@("mode=$Mode", "start=$($start.ToString('o'))", "os=$([Environment]::OSVersion.Version)", "manifest=$manifest",
        "release=$hash","elapsed_ms=$ms","exit=$code","post_check=ok")
    [IO.File]::WriteAllLines("$workDir\run.txt",$meta,[Text.UTF8Encoding]::new($false))
    Write-Host "Verified guest run ms=$ms exit=$code"
} catch {
    Write-Host 'Guest check incomplete. Keep work isolated. Inspect the local work folder before retrying.'
    $code=1
}
exit $code
