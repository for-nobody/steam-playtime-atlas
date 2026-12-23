[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('AppFault', 'WriterLoss', 'Restart', 'PowerLoss', 'SleepResume')]
    [string]$Case,
    [Parameter(Mandatory)][ValidateSet('Preflight', 'Prepare', 'Arm', 'Verify', 'Cleanup')]
    [string]$Phase,
    [string]$Binary,
    [string]$ProductBinary,
    [switch]$DedicatedGuest
)

$ErrorActionPreference = 'Stop'
$Case = @('AppFault','WriterLoss','Restart','PowerLoss','SleepResume') | Where-Object { $_ -ieq $Case }
$Phase = @('Preflight','Prepare','Arm','Verify','Cleanup') | Where-Object { $_ -ieq $Phase }
Set-StrictMode -Version Latest
if (-not $Binary) { $Binary = Join-Path $PSScriptRoot 'recovery_scenarios.exe' }
if (-not $ProductBinary) { $ProductBinary = Join-Path $PSScriptRoot 'PlaytimeAtlas.exe' }

function Assert-PlainPath([string]$Path) {
    $current = Get-Item -LiteralPath $Path -Force
    while ($null -ne $current) {
        if (($current.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw 'M5H reparse path rejected'
        }
        $current = if ($current -is [IO.FileInfo]) { $current.Directory } else { $current.Parent }
    }
}
function Write-NewText([string]$Path, [string]$Text) {
    $writer = [IO.StreamWriter]::new([IO.File]::Open($Path, [IO.FileMode]::CreateNew))
    try { $writer.Write($Text) } finally { $writer.Dispose() }
}
function Invoke-FormalVerification([string]$Path, [string]$LocalData, [string]$Directory) {
    $process = [Diagnostics.Process]::new()
    $process.StartInfo.FileName = $Path
    $process.StartInfo.Arguments = '--verify'
    $process.StartInfo.WorkingDirectory = $Directory
    $process.StartInfo.UseShellExecute = $false
    $process.StartInfo.CreateNoWindow = $true
    $process.StartInfo.RedirectStandardOutput = $true
    $process.StartInfo.RedirectStandardError = $true
    $process.StartInfo.StandardOutputEncoding = [Text.Encoding]::UTF8
    $process.StartInfo.StandardErrorEncoding = [Text.Encoding]::UTF8
    $process.StartInfo.EnvironmentVariables['LOCALAPPDATA'] = $LocalData
    $started = $false
    try {
        $started = $process.Start()
        if (-not $started) { throw 'M5H formal verify failed to start' }
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (-not $process.WaitForExit(15000)) { throw 'M5H formal verify exceeded its deadline' }
        if (-not $stdout.Wait(5000) -or -not $stderr.Wait(5000)) { throw 'M5H formal verify output was incomplete' }
        return @{ ExitCode=$process.ExitCode; Stdout=$stdout.Result; Stderr=$stderr.Result }
    } finally {
        try {
            if ($started -and -not $process.HasExited) {
                $process.Kill()
                $null = $process.WaitForExit(5000)
            }
        } finally { $process.Dispose() }
    }
}

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'M5H requires Windows x64'
}
if ($Phase -eq 'Preflight') {
    & (Join-Path $env:SystemRoot 'System32\powercfg.exe') /a
    if ($LASTEXITCODE -ne 0) { throw 'M5H powercfg preflight failed' }
    Write-Host "M5H preflight case=$Case os_build=$([Environment]::OSVersion.Version.Build)"
    if (Test-Path -LiteralPath $Binary -PathType Leaf) {
        Assert-PlainPath $Binary
        Write-Host "M5H driver_sha256=$((Get-FileHash -Algorithm SHA256 -LiteralPath $Binary).Hash)"
        $oldPhase = $env:ATLAS_M5_PHASE
        $oldCase = $env:ATLAS_M5_CASE
        try {
            $env:ATLAS_M5_PHASE = 'Preflight'
            $env:ATLAS_M5_CASE = $Case
            & $Binary --exact exercise_manual --nocapture
            if ($LASTEXITCODE -ne 0) { throw 'M5H runtime preflight failed' }
        } finally {
            $env:ATLAS_M5_PHASE = $oldPhase
            $env:ATLAS_M5_CASE = $oldCase
        }
    }
    exit 0
}
if (-not $DedicatedGuest) {
    throw 'M5H requires explicit confirmation of the dedicated, disposable guest'
}
$Binary = (Get-Item -LiteralPath $Binary -Force).FullName
Assert-PlainPath $Binary
$candidate = (Get-FileHash -Algorithm SHA256 -LiteralPath $Binary).Hash
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
if ($temp -notmatch '^[A-Za-z]:\\') { throw 'M5H requires a local test drive' }
Assert-PlainPath $temp
$root = Join-Path $temp ('atlas-fixture-m5h-' + $Case.ToLowerInvariant() + '-' + $candidate.Substring(0, 12))
$profile = Join-Path $root ([string][char]0x9694 + [char]0x79BB + ' case')
$local = Join-Path $profile 'LocalAppData'
$source = Join-Path $profile 'Steam Root'
$logs = Join-Path $source 'logs'
$work = Join-Path $profile 'work'
$db = Join-Path $local 'SteamPlaytimeAtlas'
$sentinel = Join-Path $root 'sentinel'
$claim = Join-Path $root 'candidate.txt'
$ready = Join-Path $root 'ready.txt'
$report = Join-Path $root 'verified.txt'
$formal = Join-Path $root 'formal.txt'
$wake = Join-Path $root 'wake.txt'
$armed = Join-Path $root 'armed.txt'
if ($Phase -eq 'Prepare') {
    if (Test-Path -LiteralPath $root) { throw 'M5H fixture already exists' }
    foreach ($directory in @($root, $profile, $local, $source, $logs, $work)) {
        $null = New-Item -ItemType Directory -Path $directory
    }
    Write-NewText $sentinel ("outside the case root" + [char]13 + [char]10)
    Write-NewText $claim ($Case + ' ' + $candidate)
} else {
    Assert-PlainPath $claim
    if ([IO.File]::ReadAllText($claim) -cne ($Case + ' ' + $candidate)) { throw 'M5H candidate mismatch' }
}
if ($Phase -in @('Arm','Verify','Cleanup')) {
    foreach ($name in @('playtime.db','playtime.key')) {
        $path = Join-Path $db $name
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw 'M5H original store missing' }
        Assert-PlainPath $path
    }
}
if ($Phase -in @('Verify','Cleanup') -and -not (Test-Path -LiteralPath $ready -PathType Leaf)) {
    throw 'M5H READY missing'
}
if ($Phase -eq 'Arm') {
    Write-NewText $armed ([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds().ToString())
}
if ($Phase -eq 'Verify' -and $Case -eq 'SleepResume' -and -not (Test-Path -LiteralPath $report)) {
    Assert-PlainPath $armed
    [long]$sinceValue = 0
    if (-not [long]::TryParse([IO.File]::ReadAllText($armed), [ref]$sinceValue)) { throw 'M5H invalid arm time' }
    $since = [DateTimeOffset]::FromUnixTimeMilliseconds($sinceValue).LocalDateTime
    $samples = @(Get-WinEvent -FilterHashtable @{
        LogName='System'; ProviderName='Microsoft-Windows-Kernel-Power'; Id=@(42,107,506,507)
        StartTime=$since
    } -MaxEvents 24 -ErrorAction SilentlyContinue)
    $resumeSamples = @(Get-WinEvent -FilterHashtable @{
        LogName='System'; ProviderName='Microsoft-Windows-Power-Troubleshooter'; Id=1; StartTime=$since
    } -MaxEvents 12 -ErrorAction SilentlyContinue)
    $pair = $false
    foreach ($sleep in @($samples | Where-Object { $_.Id -in @(42,506) })) {
        $resumeId = if ($sleep.Id -eq 42) { 107 } else { 507 }
        if (@($samples | Where-Object { $_.Id -eq $resumeId -and $_.TimeCreated -gt $sleep.TimeCreated }).Count -gt 0 -or
            @($resumeSamples | Where-Object { $_.TimeCreated -gt $sleep.TimeCreated }).Count -gt 0) {
            $pair = $true
        }
    }
    if (-not $pair) { throw 'M5H BLOCKED case=SleepResume native sleep and wake records were not observed' }
    if (-not (Test-Path -LiteralPath $wake)) { Write-NewText $wake 'native-wake-pair' }
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    while (-not (Test-Path -LiteralPath $report) -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 100
    }
}
if ($Phase -eq 'Cleanup' -and (-not (Test-Path -LiteralPath $report -PathType Leaf) -or
    -not (Test-Path -LiteralPath $formal -PathType Leaf))) {
    throw 'M5H cleanup requires verified results'
}

$variables = @{
    ATLAS_M5_CASE=$Case
    ATLAS_M5_PHASE=$Phase
    ATLAS_M5_ROOT=$root
    ATLAS_M5_CANDIDATE=$candidate
}
$old = @{}
try {
    foreach ($name in $variables.Keys) {
        $old[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        [Environment]::SetEnvironmentVariable($name, $variables[$name], 'Process')
    }
    & $Binary --exact exercise_manual --nocapture
    if ($LASTEXITCODE -ne 0) { throw "M5H case=$Case phase=$Phase driver_exit=$LASTEXITCODE" }
    if ($Phase -eq 'Verify') {
        $ProductBinary = (Get-Item -LiteralPath $ProductBinary -Force).FullName
        Assert-PlainPath $ProductBinary
        $files = @((Join-Path $db 'playtime.db'), (Join-Path $db 'playtime.key'))
        $before = @($files | ForEach-Object { (Get-FileHash -Algorithm SHA256 -LiteralPath $_).Hash })
        $verification = Invoke-FormalVerification $ProductBinary $local $work
        if ($verification.ExitCode -ne 0 -or $verification.Stdout -cnotmatch '^VERIFY_OK\r?\n$' -or $verification.Stderr) {
            $category = if ($verification.Stderr -cmatch '^(VERIFY_(?:NOT_INITIALIZED|ACCESS_FAILED|BUSY|RECOVERY_REQUIRED|UNSUPPORTED|INCONSISTENT|FAILED))\r?\n$') {
                $Matches[1]
            } else { 'unexpected-output' }
            throw "M5H formal verify exit=$($verification.ExitCode) category=$category"
        }
        $after = @($files | ForEach-Object { (Get-FileHash -Algorithm SHA256 -LiteralPath $_).Hash })
        if (($before -join ' ') -cne ($after -join ' ')) { throw 'M5H read-only verification changed the store' }
        if (-not (Test-Path -LiteralPath $formal)) { Write-NewText $formal 'VERIFY_OK' }
        Write-Host "M5H CLI case=$Case verify_read_only=1 unchanged_store=1"
    }
} finally {
    foreach ($name in $old.Keys) { [Environment]::SetEnvironmentVariable($name, $old[$name], 'Process') }
}
exit 0
