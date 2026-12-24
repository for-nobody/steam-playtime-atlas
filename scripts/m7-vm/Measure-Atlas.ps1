#Requires -Version 5.1
# Run from a separate local PowerShell after the tray is ready.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][int]$ProcessId,
    [Parameter(Mandatory=$true)][string]$Image,
    [switch]$Smoke
)
$ErrorActionPreference='Stop'
$proc=Get-Process -Id $ProcessId
if (!$proc.Path -or ![string]::Equals($proc.Path,[IO.Path]::GetFullPath($Image),[StringComparison]::OrdinalIgnoreCase)) {throw 'Wrong image'}
if (!$Smoke -and $proc.ProcessName -ne 'PlaytimeAtlas') {throw 'Wrong application'}
$born=$proc.StartTime
$logical=[Environment]::ProcessorCount
$warm=300
$duration=1800
$interval=15
if ($Smoke) {$warm=0;$duration=2;$interval=1}
Write-Output "SMOKE=$([bool]$Smoke) warm_s=$warm sample_s=$duration cpu_count=$logical sha256=$((Get-FileHash -LiteralPath $Image).Hash)"
function Read-AtlasSample {
    $proc.Refresh()
    if ($proc.HasExited -or $proc.StartTime -ne $born) {throw 'Process changed during observation'}
    $counter=Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$ProcessId"
    if ($null -eq $counter -or $null -eq $counter.WorkingSetPrivate) { throw 'Private working set is unavailable' }
    [pscustomobject]@{
        cpu_s=$proc.TotalProcessorTime.TotalSeconds
        private_ws_bytes=[int64]$counter.WorkingSetPrivate
        private_commit_bytes=$proc.PrivateMemorySize64
        peak_ws_bytes=$proc.PeakWorkingSet64
        handles=$proc.HandleCount
        io_writes_per_s=$counter.IOWriteOperationsPersec
    }
}
Start-Sleep -Seconds $warm
$samples=[Collections.Generic.List[object]]::new()
$samples.Add((Read-AtlasSample))
$timer=[Diagnostics.Stopwatch]::StartNew()
while($timer.Elapsed.TotalSeconds -lt $duration){
    Start-Sleep -Seconds ([Math]::Min($interval,[Math]::Ceiling($duration-$timer.Elapsed.TotalSeconds)))
    $row=Read-AtlasSample
    $samples.Add($row)
    Write-Output ($row|ConvertTo-Json -Compress)
}
$timer.Stop()
$cpu=100.0*($samples[-1].cpu_s-$samples[0].cpu_s)/$logical/$timer.Elapsed.TotalSeconds
$memory=$samples | Measure-Object private_ws_bytes -Average -Maximum
Write-Output "raw_samples=$($samples.Count) elapsed_s=$($timer.Elapsed.TotalSeconds) cpu_percent=$cpu private_ws_mean_bytes=$($memory.Average) private_ws_max_bytes=$($memory.Maximum)"
Write-Output 'Check disk attribution, GPU activity, browser processes and network independently.'
