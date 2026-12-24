#Requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$ProcessId,
    [ValidateRange(0, 3600)][int]$WarmupSeconds = 15,
    [ValidateRange(1, 86400)][int]$DurationSeconds = 60,
    [ValidateRange(1, 60)][int]$SampleSeconds = 5
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$candidate = Get-Process -Id $ProcessId
# Same counters and decimal MB as M6. This measures the synthetic resident worker.
if ($candidate.ProcessName -notmatch '^resident_product-[0-9a-f]+$') { throw 'Expected Cargo resident_product test host' }
$workerName = $candidate.ProcessName
$started = $candidate.StartTime
$logical = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
if ($logical -lt 1) { throw 'Logical processor count unavailable' }

function Get-Measurement {
    $process = Get-Process -Id $ProcessId
    if ($process.StartTime -ne $started -or $process.ProcessName -cne $workerName) {
        throw 'Process identity changed'
    }
    $readings = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$ProcessId")
    if ($readings.Count -ne 1) { throw 'Private working set counter unavailable' }
    $readout = $readings[0]
    [pscustomobject]@{
        Cpu = $process.TotalProcessorTime.TotalSeconds
        PrivateWorking = [double]$readout.WorkingSetPrivate
        PrivateCommit = [double]$process.PrivateMemorySize64
        Writes = [double]$readout.IOWriteBytesPersec
        Handles = $process.HandleCount
        Threads = $process.Threads.Count
    }
}

if ($WarmupSeconds) { Start-Sleep -Seconds $WarmupSeconds }
$first = Get-Measurement
$timer = [Diagnostics.Stopwatch]::StartNew()
$last = $first
$privateSamples = [Collections.Generic.List[double]]::new()
$privateSamples.Add($first.PrivateWorking)
$peakCommit = $first.PrivateCommit
while ($timer.Elapsed.TotalSeconds -lt $DurationSeconds) {
    $remaining = $DurationSeconds - $timer.Elapsed.TotalSeconds
    Start-Sleep -Milliseconds ([int][Math]::Max(1, [Math]::Ceiling(1000 * [Math]::Min($SampleSeconds, $remaining))))
    $last = Get-Measurement
    $privateSamples.Add($last.PrivateWorking)
    $peakCommit = [Math]::Max($peakCommit, $last.PrivateCommit)
}
$seconds = $timer.Elapsed.TotalSeconds
$cpuPercent = 100 * ($last.Cpu - $first.Cpu) / $seconds / $logical
$private = $privateSamples | Measure-Object -Average -Maximum
'M9 WORKER seconds={0:F3} logical={1} cpu_percent={2:F5} samples={3}' -f $seconds,$logical,$cpuPercent,$private.Count
'M9 WORKER private_ws_mean_mb={0:F3} private_ws_peak_mb={1:F3} private_ws_delta_mb={2:F3} private_commit_peak_mb={3:F3}' -f
    ($private.Average / 1e6),($private.Maximum / 1e6),(($last.PrivateWorking - $first.PrivateWorking) / 1e6),($peakCommit / 1e6)
'M9 WORKER process_write_bytes={0:F0} handles_before={1} handles_after={2} threads_before={3} threads_after={4}' -f
    ($last.Writes - $first.Writes),$first.Handles,$last.Handles,$first.Threads,$last.Threads
