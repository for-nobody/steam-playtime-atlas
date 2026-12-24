#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$PauseForMonitor,
    [switch]$IncludeCollection,
    [switch]$IncludeStorage,
    [ValidateRange(1, 3600)][int]$BuildTimeoutSeconds = 180,
    [switch]$IncludeTiming,
    [switch]$IncludeRecovery,
    [switch]$IncludeResident
)

# Keep all emitted text independent of native diagnostics, user paths and registry data.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$failures = 0
$builds = @{}
$tools = @{}
$manifest = Join-Path $root 'Cargo.toml'
$lock = Join-Path $root 'Cargo.lock'
$target = 'x86_64-pc-windows-msvc'
$workspace = $null
$owned = [Collections.Generic.List[string]]::new()
$m1Targets = [ordered]@{steam_playtime_atlas=7; PlaytimeAtlas=0; cli=3; fixtures=10; lifecycle=5; windows_host=3}
$m2Targets = [ordered]@{log_events=7; steam_discovery=7; dual_logs=8; incremental=9; app_names=8; collection_pipeline=8}
$m3Targets = [ordered]@{
    storage_engine=5; storage_bootstrap=8; storage_schema=9; storage_history=10
    storage_state=10; storage_writer=11; storage_recovery=9; storage_verify=9
}
$m4Targets = [ordered]@{
    timing_clock=10; timing_sessions=10; timing_commit=11; timing_snapshot=10
    timing_union=10; timing_days=10; timing_pipeline=11; timing_reference=11
}
$m5Targets = [ordered]@{
    recovery_rules=10; recovery_process=11; recovery_events=10; recovery_plan=10
    recovery_store=11; recovery_pipeline=14; recovery_faults=12; recovery_scenarios=6
}
$m6Targets = [ordered]@{
    resident_host=7; resident_instance=9; resident_watcher=5; resident_recovery=5
    resident_scheduler=5; resident_tray=6; resident_settings=7; resident_product=9
}
if ($IncludeResident) { $IncludeRecovery = $true }
if ($IncludeRecovery) { $IncludeTiming = $true }
if ($IncludeTiming) { $IncludeStorage = $true }
if ($IncludeStorage) { $IncludeCollection = $true }
$required = [ordered]@{}
foreach ($name in $m1Targets.Keys) { $required[$name] = $m1Targets[$name] }
if ($IncludeCollection) {
    foreach ($name in $m2Targets.Keys) { $required[$name] = $m2Targets[$name] }
}
if ($IncludeStorage) {
    foreach ($name in $m3Targets.Keys) { $required[$name] = $m3Targets[$name] }
}
if ($IncludeTiming) {
    foreach ($name in $m4Targets.Keys) { $required[$name] = $m4Targets[$name] }
}
if ($IncludeRecovery) {
    foreach ($name in $m5Targets.Keys) { $required[$name] = $m5Targets[$name] }
}
if ($IncludeResident) {
    foreach ($name in $m6Targets.Keys) { $required[$name] = $m6Targets[$name] }
}
$executed = @{}

function Assert-Result($Condition, [string]$Reason) {
    if (-not $Condition) {
        $exception = [InvalidOperationException]::new($Reason)
        $exception.Data['verify'] = $Reason
        throw $exception
    }
}

function Invoke-Check([string]$Name, [scriptblock]$Action) {
    try {
        & $Action
        Write-Host "PASS $Name"
    } catch {
        $script:failures++
        $reason = $_.Exception.Data['verify']
        if (!$reason) { $reason = $_.Exception.GetType().Name }
        Write-Host "FAIL $Name category=$reason line=$($_.InvocationInfo.ScriptLineNumber)"
    }
}

# Arguments below are fixed switches or synthetic ASCII tokens. FileName and
# WorkingDirectory are separate fields so a checkout path may contain spaces.
function Invoke-Program(
    [string]$File, [string]$Arguments, [int]$Seconds = 180, [switch]$Isolated,
    [string]$DeployedProduct
) {
    $process = [Diagnostics.Process]::new()
    $start = $process.StartInfo
    $start.FileName = $File
    $start.Arguments = $Arguments
    $start.WorkingDirectory = $root
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    $start.EnvironmentVariables['CARGO_NET_OFFLINE'] = 'true'
    $start.EnvironmentVariables['CARGO_TERM_COLOR'] = 'never'
    if ($Isolated) {
        Assert-Result ($null -ne $workspace) 'isolation-unavailable'
        $start.WorkingDirectory = Join-Path $workspace 'work'
        $start.EnvironmentVariables['LOCALAPPDATA'] = Join-Path $workspace 'data'
        $start.EnvironmentVariables['TEMP'] = Join-Path $workspace 'temp'
        $start.EnvironmentVariables['TMP'] = Join-Path $workspace 'temp'
        $start.EnvironmentVariables.Remove('ATLAS_TEST_CHILD_CASE')
        $start.EnvironmentVariables.Remove('ATLAS_TEST_VERIFY_PRODUCT')
        if ($IncludeRecovery) {
            foreach ($name in 'ATLAS_M5_CASE','ATLAS_M5_PHASE','ATLAS_M5_ROOT','ATLAS_M5_CANDIDATE',
                'ATLAS_M5_FAULT_TEST','ATLAS_M5_FAULT_PHASE','ATLAS_M5_FAULT_MARKER','ATLAS_TEST_RECOVERY_PROCESS') {
                $start.EnvironmentVariables.Remove($name)
            }
        }
        foreach ($name in 'ATLAS_M6_INSTANCE_TEST','ATLAS_M6_PRODUCT_TEST') {
            $start.EnvironmentVariables.Remove($name)
        }
        if ($DeployedProduct) {
            $start.EnvironmentVariables['ATLAS_TEST_VERIFY_PRODUCT'] = $DeployedProduct
            $start.EnvironmentVariables['PATH'] = "$env:SystemRoot\System32;$env:SystemRoot"
        }
    }
    $started = $false
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $started = $process.Start()
        Assert-Result $started 'launch'
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $peak = 0L
        $handles = 0
        if ($IncludeTiming -and $Isolated) {
            $deadline = 1000 * $Seconds
            do {
                try {
                    $process.Refresh()
                    $peak = [Math]::Max($peak, $process.PeakWorkingSet64)
                    $handles = [Math]::Max($handles, $process.HandleCount)
                } catch [InvalidOperationException], [ComponentModel.Win32Exception] {
                    # A short-lived process can exit between statistics reads.
                }
                $remaining = $deadline - $timer.ElapsedMilliseconds
                $exited = $process.WaitForExit([int][Math]::Max(0, [Math]::Min(15, $remaining)))
            } until ($exited -or $remaining -le 0)
            Assert-Result $exited 'timeout'
            try {
                $process.Refresh()
                $peak = [Math]::Max($peak, $process.PeakWorkingSet64)
            } catch [InvalidOperationException], [ComponentModel.Win32Exception] {}
        } else {
            Assert-Result ($process.WaitForExit(1000 * $Seconds)) 'timeout'
        }
        $timer.Stop()
        Assert-Result ($stdout.Wait(5000) -and $stderr.Wait(5000)) 'pipe-timeout'
        return @{
            Code = $process.ExitCode
            Out = $stdout.Result
            Err = $stderr.Result
            Ms = [Math]::Round($timer.Elapsed.TotalMilliseconds, 3)
            Peak = $peak
            Handles = $handles
        }
    } finally {
        try {
            if ($started -and !$process.HasExited) {
                # Windows PowerShell has no Kill(true). Limit recovery to this child tree.
                & (Join-Path $env:SystemRoot 'System32\taskkill.exe') /PID $process.Id /T /F *> $null
                $killCode = $LASTEXITCODE
                if (!$process.HasExited) { $process.Kill() }
                Assert-Result ($process.WaitForExit(5000) -and $killCode -eq 0) 'timeout-cleanup'
            }
        } finally { $process.Dispose() }
    }
}

function Invoke-Cargo([string]$Arguments) {
    $result = Invoke-Program $tools['cargo'] $Arguments $BuildTimeoutSeconds
    Assert-Result ($result.Code -eq 0) "cargo-exit-$($result.Code)"
    if ($IncludeStorage) { Write-Host "CARGO phase=$($Arguments.Split(' ')[0]) ms=$($result.Ms)" }
    return $result.Out
}

# Use Cargo's actual artifact paths (including custom target directories).
# Build all targets before starting any test or application process.
function Build-Targets([string]$Profile, [string]$Arguments, [bool]$TestBuild) {
    $json = Invoke-Cargo "$Arguments --message-format=json"
    foreach ($line in $json.Split([char]10)) {
        if (!$line.Trim()) { continue }
        $item = ConvertFrom-Json -InputObject $line
        if ($item.reason -ne 'compiler-artifact' -or !$item.executable -or
            $item.profile.test -ne $TestBuild -or $item.manifest_path -ne $manifest) { continue }
        $key = "$Profile/$($item.target.name)"
        Assert-Result (!$builds.ContainsKey($key)) 'ambiguous-artifact'
        Assert-Result ([IO.Path]::IsPathRooted($item.executable) -and
            [IO.File]::Exists($item.executable)) 'missing-artifact'
        $builds[$key] = $item.executable
    }
}

function Get-StartupState {
    # Never print startup names or values.
    foreach ($name in 'Run', 'RunOnce') {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\Microsoft\Windows\CurrentVersion\$name")
        if ($null -eq $key) { continue }
        try {
            foreach ($entry in ($key.GetValueNames() | Sort-Object)) {
                $value = $key.GetValue($entry, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                ConvertTo-Json -Compress -InputObject @($name, $entry, $key.GetValueKind($entry), $value)
            }
        } finally { $key.Dispose() }
    }
    if ($IncludeStorage) {
        $folder = [Environment]::GetFolderPath([Environment+SpecialFolder]::Startup, [Environment+SpecialFolderOption]::DoNotVerify)
        Assert-Result ([IO.Path]::IsPathRooted($folder)) 'startup-folder-path'
        if ([IO.Directory]::Exists($folder)) {
            'startup-folder-present'
            foreach ($entry in (Get-ChildItem -LiteralPath $folder -Force | Sort-Object Name)) {
                $hash = if (!$entry.PSIsContainer) { (Get-FileHash -LiteralPath $entry.FullName).Hash }
                ConvertTo-Json -Compress -InputObject @($entry.Name, $entry.Attributes, $entry.LastWriteTimeUtc, $hash)
            }
        }
    }
}

function Test-Workspace {
    Assert-Result ($null -ne $workspace) 'isolation-unavailable'
    Assert-Result ([IO.File]::ReadAllText((Join-Path $workspace 'sentinel')) -ceq 'untouched') 'sentinel'
    Assert-Result (@([IO.Directory]::GetFileSystemEntries($workspace)).Count -eq 4) 'unexpected-files'
    foreach ($dir in 'work', 'data', 'temp') {
        $path = Join-Path $workspace $dir
        Assert-Result (([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) -eq 0) 'redirect'
        Assert-Result (@([IO.Directory]::GetFileSystemEntries($path)).Count -eq 0) "not-empty-$dir"
    }
}

function Test-Target([string]$Key, [int]$Minimum) {
    Assert-Result ($builds.ContainsKey($Key)) 'missing-test-target'
    $testTimeout = if ($Key.EndsWith('/resident_product')) { 180 } else { 120 }
    $test = Invoke-Program $builds[$Key] '--test-threads=4 --show-output' $testTimeout -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-[a-f0-9]{16}') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) "test-summary-exit-$($test.Code)"
    $counts = $totals[0].Groups
    $passed = [int]$counts[1].Value
    $failed = [int]$counts[2].Value
    $ignored = [int]$counts[3].Value
    $filtered = [int]$counts[4].Value
    Write-Host "TEST $Key exit=$($test.Code) passed=$passed failed=$failed ignored=$ignored filtered=$filtered"
    $executed[$Key] = $passed + $failed
    foreach ($failure in [regex]::Matches($test.Out, '(?m)^test ([A-Za-z_][A-Za-z0-9_:]*) \.\.\. FAILED\r?$')) {
        Write-Host "TEST-FAILURE $Key name=$($failure.Groups[1].Value)"
    }
    Assert-Result ($test.Code -eq 0 -and !$failed -and !$ignored -and !$filtered -and
        $passed -ge $Minimum) 'test-result'
    if ($Key.EndsWith('/fixtures')) {
        Assert-Result ($test.Out.Contains('test simultaneous_cases_are_independent_and_reproducible ... ok') -and
            $test.Out.Contains('test f07_detects_the_marker_only_in_controlled_inputs ... ok') -and
            $test.Out.Contains('F07 exit=Some(2) stdout=0 stderr=17')) 'fixture-controls'
    }
    if ($Key.EndsWith('/windows_host')) {
        $times = [regex]::Match($test.Out, '(?m)^M1D once=10 tray=10 min_ready_us=\d+ max_ready_us=\d+ min_stop_to_exit_us=\d+ max_stop_to_exit_us=\d+\r?$')
        $idle = [regex]::Match($test.Out, '(?m)^M1D idle_ms=(\d+)\r?$')
        Assert-Result ($times.Success -and $idle.Success -and [int]$idle.Groups[1].Value -ge 2000) 'host-coverage'
        Write-Host "HOST $Key $($times.Value.Trim()) idle_ms=$($idle.Groups[1].Value)"
    }
    if ($IncludeStorage -and $Key -match '/storage_') {
        foreach ($row in [regex]::Matches($test.Out, '(?m)^M3(?:A|[B-H]-0[1-9]|I) [A-Za-z0-9_.: =/-]+\r?$')) {
            Write-Host "STORAGE $Key $($row.Value.Trim())"
        }
    }
    if ($IncludeTiming) {
        Write-Resource $Key $test
        if ($Key -match '/timing_') {
            Assert-Result ($passed -eq $Minimum) 'timing-test-count'
            Assert-Result ($test.Peak -gt 0) 'timing-peak-unavailable'
            foreach ($row in [regex]::Matches($test.Out, '(?m)^M4[A-H]-0[1-9] [A-Za-z0-9_.,:+ =/-]+\r?$')) {
                Write-Host "TIMING $Key $($row.Value.Trim())"
            }
        }
    }
    if ($IncludeRecovery -and $Key -match '/recovery_') {
        Assert-Result ($passed -eq $Minimum) 'recovery-test-count'
        Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-\d+-m5g') 'recovery-marker-in-output'
        Assert-Result ($test.Peak -gt 0) 'recovery-peak-unavailable'
        foreach ($row in [regex]::Matches($test.Out, '(?m)^M5[A-H]-0[1-9] [A-Za-z0-9_.,:+ =/-]+\r?$')) {
            Write-Host "RECOVERY $Key $($row.Value.Trim())"
        }
    }
    if ($IncludeResident -and $Key -match '/resident_') {
        Assert-Result ($passed -eq $Minimum) 'resident-test-count'
        Assert-Result ($test.Peak -gt 0) 'resident-peak-unavailable'
        foreach ($row in [regex]::Matches($test.Out, '(?m)^M6H PROCESS idle_s=\d+ archived=1 new_observations=0 cursor_unchanged=1 reference_exit=1\r?$')) {
            Write-Host "RESIDENT $Key $($row.Value.Trim())"
        }
    }
    Test-Workspace
}

function Test-G01 {
    $key = 'release/collection_pipeline'
    Assert-Result ($builds.ContainsKey($key)) 'missing-test-target'
    $test = Invoke-Program $builds[$key] 'g01_collect_and_resume --exact --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-[a-f0-9]{16}') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) 'g01-test-summary'
    $counts = $totals[0].Groups
    Write-Host "G01 exact exit=$($test.Code) passed=$($counts[1].Value) failed=$($counts[2].Value) ignored=$($counts[3].Value) filtered=$($counts[4].Value)"
    Assert-Result ($test.Code -eq 0 -and [int]$counts[1].Value -eq 1 -and
        [int]$counts[2].Value -eq 0 -and [int]$counts[3].Value -eq 0 -and
        [int]$counts[4].Value -eq ($executed[$key] - 1)) 'g01-test-count'
    $expected = @(
        'G01 first lines=6 observations=5 other=1 previous=233 current=216'
        'G01 resume lines=0 observations=0 other=0 previous=233 current=216'
        'G01 cold lines=6 observations=5 other=1 previous=233 current=216'
    )
    $rows = @([regex]::Matches($test.Out, '(?m)^G01 (?:first|resume|cold) lines=\d+ observations=\d+ other=\d+ previous=\d+ current=\d+\r?$') |
        ForEach-Object { $_.Value.Trim() })
    Assert-Result (($rows -join "`n") -ceq ($expected -join "`n")) 'g01-values'
    foreach ($row in $rows) { Write-Host $row }
    Test-Workspace
}

function Test-WriterG01 {
    $key = 'release/storage_writer'
    Assert-Result ($builds.ContainsKey($Key)) 'missing-test-target'
    $test = Invoke-Program $builds[$key] 'g01_commit_and_reopen --exact --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-[a-f0-9]{16}') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) 'writer-g01-test-summary'
    $counts = $totals[0].Groups
    Write-Host "WRITER exact exit=$($test.Code) passed=$($counts[1].Value) failed=$($counts[2].Value) ignored=$($counts[3].Value) filtered=$($counts[4].Value)"
    Assert-Result ($test.Code -eq 0 -and [int]$counts[1].Value -eq 1 -and
        [int]$counts[2].Value -eq 0 -and [int]$counts[3].Value -eq 0 -and
        [int]$counts[4].Value -eq ($executed[$key] - 1)) 'writer-g01-test-count'
    $expected = @(
        'S0 observations=5 originals=0 revisions=0 previous=absent current=absent exit=0'
        'S1 observations=5 originals=1 revisions=0 previous=233 current=216 exit=0'
        'S2 observations=0 originals=1 revisions=0 previous=233 current=216 exit=0'
        'S3 originals=1 revisions=1 previous=233 current=216 exit=0'
    )
    $rows = @([regex]::Matches($test.Out, '(?m)^S[0-3] [A-Za-z0-9_= ]+ exit=0\r?$') |
        ForEach-Object { $_.Value.Trim() })
    Assert-Result (($rows -join "`n") -ceq ($expected -join "`n")) 'writer-g01-values'
    foreach ($row in $rows) { Write-Host $row }
    Test-Workspace
}

function Write-Resource([string]$Key, $Result) {
    Write-Host "PERF $Key elapsed_ms=$($Result.Ms) peak_working_set_bytes=$($Result.Peak) sampled_max_handles=$($Result.Handles)"
}

function Test-TimingG01 {
    $key = 'release/timing_pipeline'
    Assert-Result ($builds.ContainsKey($key)) 'missing-test-target'
    $test = Invoke-Program $builds[$key] 'g01_pair_commit_and_summarize --exact --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-[a-f0-9]{16}') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; 0 measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) 'timing-g01-test-summary'
    $counts = $totals[0].Groups
    Write-Host "TIMING exact exit=$($test.Code) passed=$($counts[1].Value) failed=$($counts[2].Value) ignored=$($counts[3].Value) filtered=$($counts[4].Value)"
    Assert-Result ($test.Code -eq 0 -and [int]$counts[1].Value -eq 1 -and
        [int]$counts[2].Value -eq 0 -and [int]$counts[3].Value -eq 0 -and
        [int]$counts[4].Value -eq ($executed[$key] - 1)) 'timing-g01-test-count'
    $expected = @(
        'G01 timing_first lines=6 observations=5 other=1 previous=233 current=216 originals=1 open=0 reviews=0 app_s=3600 day_s=3600 global_s=3600'
        'G01 timing_reopen originals=1 version=1 global_s=3600'
        'G01 timing_repeat runs=3 new_observations=0 new_originals=0 previous=233 current=216 revisions=0'
    )
    $rows = @([regex]::Matches($test.Out, '(?m)^G01 timing_[^\r\n]*\r?$') | ForEach-Object { $_.Value.Trim() })
    Assert-Result (($rows -join [char]10) -ceq ($expected -join [char]10)) 'timing-g01-values'
    foreach ($row in $rows) { Write-Host $row }
    Write-Resource 'm4/g01' $test
    Test-Workspace
}

function Test-RecoveryR02 {
    $key = 'release/recovery_pipeline'
    Assert-Result ($builds.ContainsKey($key)) 'missing-test-target'
    $test = Invoke-Program $builds[$key] 'r02_recover_exit_and_reopen --exact --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-(?:[a-f0-9]{16}|\d+-m5g)') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; 0 measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) 'recovery-r02-test-summary'
    $counts = $totals[0].Groups
    Write-Host "RECOVERY R02 exact exit=$($test.Code) passed=$($counts[1].Value) failed=$($counts[2].Value) ignored=$($counts[3].Value) filtered=$($counts[4].Value)"
    Assert-Result ($test.Code -eq 0 -and [int]$counts[1].Value -eq 1 -and
        [int]$counts[2].Value -eq 0 -and [int]$counts[3].Value -eq 0 -and
        [int]$counts[4].Value -eq ($executed[$key] - 1)) 'recovery-r02-test-count'
    $expected = @(
        'M5F-R02 open opens=1 processes=2 archived=0 p_generation=1 p_offset=108 c_generation=2 c_offset=0'
        'M5F-R02 recovered observations=0 new_archived=1 archived=1 opens=0 suggestions=0 global_s=7260 app_s=7260 day_s=7260 cursor_unchanged=1'
        'M5F-R02 reopened archived=1 opens=0 replays=3 new_archived=0 global_s=7260 cursor_unchanged=1'
    )
    $rows = @([regex]::Matches($test.Out, '(?m)^M5F-R02 [^\r\n]*\r?$') | ForEach-Object { $_.Value.Trim() })
    Assert-Result (($rows -join [char]10) -ceq ($expected -join [char]10)) 'recovery-r02-values'
    foreach ($row in $rows) { Write-Host $row }
    Write-Resource 'm5/r02' $test
    Test-Workspace
}

function Test-ResidentL01 {
    $key = 'release/resident_product'
    Assert-Result ($builds.ContainsKey($Key)) 'missing-test-target'
    $test = Invoke-Program $builds[$key] 'l01_pause_resume_and_reopen --exact --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-(?:[a-f0-9]{16}|\d+-m5g)') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; 0 measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) 'resident-l01-test-summary'
    $counts = $totals[0].Groups
    Assert-Result ($test.Code -eq 0 -and [int]$counts[1].Value -eq 1 -and
        [int]$counts[2].Value -eq 0 -and [int]$counts[3].Value -eq 0 -and
        [int]$counts[4].Value -eq ($executed[$key] - 1)) 'resident-l01-test-count'
    $expected = @(
        'L01 initial p=0 c_length=177 c_offset=177 archived=1 open=0 global_s=3600 app_s=3600 day_s=3600'
        'L01 paused p=0 c_length=279 c_offset=177 archived=1 open=0 global_s=3600 app_s=3600 day_s=3600'
        'L01 resumed p=0 c_length=279 c_offset=231 archived=1 open=1 global_s=3600 app_s=3600 day_s=3600'
        'L01 candidate p=0 c_length=297 c_offset=297 archived=1 open=1 global_s=3600 app_s=3600 day_s=3600'
        'L01 closed p=0 c_length=354 c_offset=354 archived=2 open=0 global_s=5400 app_s=5400 day_s=5400'
        'L01 reopened p=0 c_length=354 c_offset=354 archived=2 open=0 global_s=5400 app_s=5400 day_s=5400'
    )
    $rows = @([regex]::Matches($test.Out, '(?m)^L01 [^\r\n]*\r?$') | ForEach-Object { $_.Value.Trim() })
    Assert-Result (($rows -join [char]10) -ceq ($expected -join [char]10)) 'resident-l01-values'
    Write-Host "RESIDENT L01 exact exit=$($test.Code) passed=$($counts[1].Value) failed=$($counts[2].Value) ignored=$($counts[3].Value) filtered=$($counts[4].Value)"
    foreach ($row in $rows) { Write-Host $row }
    Write-Resource 'm6/l01' $test
    Test-Workspace
}

function Test-Deployment {
    Assert-Result ($builds.ContainsKey('product/PlaytimeAtlas') -and
        $builds.ContainsKey('release/storage_verify')) 'missing-release'
    $product = $builds['product/PlaytimeAtlas']
    $dumpbin = (Get-Command dumpbin.exe -CommandType Application | Select-Object -First 1).Source
    $imports = Invoke-Program $dumpbin ('/nologo /dependents "' + $product + '"') 30
    $libraries = @([regex]::Matches($imports.Out, '(?im)^ +([a-z][a-z0-9_-]*\.dll)\s*$') |
        ForEach-Object { $_.Groups[1].Value.ToLowerInvariant() })
    Assert-Result ($imports.Code -eq 0 -and 'kernel32.dll' -in $libraries -and
        ($libraries -join ' ') -notmatch 'sqlite|sqlcipher|libcrypto|libssl') 'native-imports'
    foreach ($library in ($libraries | Where-Object { $_ -match '^(vcruntime|msvcp)' })) {
        $runtime = Get-Item -LiteralPath (Join-Path "$env:SystemRoot\System32" $library)
        Write-Host "RUNTIME name=$library version=$($runtime.VersionInfo.FileVersionRaw) sha256=$((Get-FileHash -LiteralPath $runtime.FullName).Hash)"
    }
    $stage = Join-Path $workspace 'deploy'
    $exe = Join-Path $stage 'PlaytimeAtlas.exe'
    $null = New-Item -ItemType Directory -Path $stage
    try {
        [IO.File]::Copy($product, $exe)
        $hash = (Get-FileHash -LiteralPath $exe).Hash
        Assert-Result ($hash -ceq (Get-FileHash -LiteralPath $product).Hash) 'deployment-hash'
        $empty = Invoke-Program $exe '--verify' 10 -Isolated -DeployedProduct $exe
        Assert-Result ($empty.Code -eq 1 -and !$empty.Out -and
            $empty.Err -ceq ('VERIFY_NOT_INITIALIZED' + [char]10)) 'deployment-empty'
        $valid = Invoke-Program $builds['release/storage_verify'] 'full_valid_store_is_read_only_with_clean_redirected_output --exact --show-output' 120 -Isolated -DeployedProduct $exe
        Assert-Result ($valid.Code -eq 0 -and !$valid.Err -and
            $valid.Out -match '(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out;' -and
            $valid.Out -match '(?m)^M3H-02 ' -and $valid.Out -match '(?m)^M3I deployed_verify=true\r?$') 'deployment-valid'
        Assert-Result (@([IO.Directory]::GetFileSystemEntries($stage)).Count -eq 1) 'deployment-files'
        Write-Host "DEPLOY files=1 bytes=$((Get-Item -LiteralPath $exe).Length) sha256=$hash empty_exit=$($empty.Code) valid_exit=$($valid.Code) imports=$($libraries -join ',')"
    } finally {
        [IO.File]::Delete($exe)
        [IO.Directory]::Delete($stage)
    }
    Test-Workspace
}

function Test-Entry([string]$Label, [string]$Arguments, [int]$Code, [string]$AcceptedOut = '', [string]$AcceptedErr = '') {
    Assert-Result ($builds.ContainsKey('product/PlaytimeAtlas')) 'missing-release'
    $result = Invoke-Program $builds['product/PlaytimeAtlas'] $Arguments 10 -Isolated
    $out = ''
    $err = ''
    if ($Label -ceq 'version') { $out = "PlaytimeAtlas $version" + [char]10 }
    if ($Code -eq 2) { $err = 'INVALID_ARGUMENT' + [char]10 }
    if ($Code -eq 3) { $err = 'NOT_IMPLEMENTED' + [char]10 }
    if ($AcceptedOut) { $out = $AcceptedOut + [char]10 }
    if ($AcceptedErr) { $err = $AcceptedErr + [char]10 }
    Write-Host "APP $Label exit=$($result.Code) stdout=$($result.Out.Length) stderr=$($result.Err.Length) ms=$($result.Ms)"
    if ($IncludeTiming) { Write-Resource "app/$Label" $result }
    Assert-Result ($result.Code -eq $Code) "exit-expected-$Code"
    Assert-Result ($result.Out -ceq $out -and $result.Err -ceq $err) 'output-mismatch'
    Test-Workspace
}

$lockHash = $null
$startup = $null
$version = $null
$defaultData = Join-Path $env:LOCALAPPDATA 'SteamPlaytimeAtlas'
try {
    Invoke-Check 'platform' {
        $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        Assert-Result ([Environment]::Is64BitOperatingSystem -and [int]$os.CurrentBuildNumber -ge 22000 -and
            $os.InstallationType -eq 'Client') 'windows-11-x64-required'
        Write-Host "SYSTEM windows=$($os.CurrentBuildNumber).$($os.UBR) powershell=$($PSVersionTable.PSVersion)"
    }
    foreach ($tool in 'rustc', 'cargo') {
        Invoke-Check $tool {
            $tools[$tool] = (Get-Command "$tool.exe" -CommandType Application | Select-Object -First 1).Source
            $info = Invoke-Program $tools[$tool] '-vV' 30
            Assert-Result ($info.Code -eq 0 -and $info.Out -match "(?m)^host: $target\r?$") 'tool-target'
            Assert-Result ($info.Out -match "^$tool (\d+\.\d+\.\d+) ") 'stable-tool-required'
            Write-Host "TOOL $tool version=$($Matches[1]) host=$target"
        }
    }
    Invoke-Check 'inputs' {
        $script:lockHash = (Get-FileHash -LiteralPath $lock).Hash
        $metadata = ConvertFrom-Json -InputObject (Invoke-Cargo 'metadata --no-deps --format-version 1 --locked --offline')
        $packages = @($metadata.packages | Where-Object { $_.manifest_path -eq $manifest })
        Assert-Result ($packages.Count -eq 1 -and $packages[0].name -ceq 'steam-playtime-atlas') 'manifest'
        $script:version = $packages[0].version
        $names = @($packages[0].targets | ForEach-Object { $_.name })
        foreach ($name in $required.Keys) {
            Assert-Result ($names -ccontains $name) "missing-$name"
        }
    }
    if ($IncludeStorage) {
        Invoke-Check 'native-tools' {
            Assert-Result ([IO.Path]::IsPathRooted($env:ATLAS_TEST_SQLITE3) -and
                [IO.File]::Exists($env:ATLAS_TEST_SQLITE3)) 'independent-sqlite-required'
            $sqlite = Invoke-Program $env:ATLAS_TEST_SQLITE3 '-version' 30
            Assert-Result ($sqlite.Code -eq 0 -and $sqlite.Out -match '^(\d+\.\d+\.\d+) ') 'independent-sqlite-version'
            Write-Host "TOOL sqlite=$($Matches[1]) sha256=$((Get-FileHash -LiteralPath $env:ATLAS_TEST_SQLITE3).Hash)"
        }
    }
    Invoke-Check 'fmt' { $null = Invoke-Cargo 'fmt --all -- --check' }
    Invoke-Check 'check' { $null = Invoke-Cargo 'check --locked --offline --all-targets' }
    Invoke-Check 'clippy' { $null = Invoke-Cargo 'clippy --locked --offline --all-targets -- -D warnings' }
    Invoke-Check 'build-debug-tests' {
        Build-Targets 'debug' 'test --locked --offline --all-targets --no-run' $true
    }
    Invoke-Check 'build-release-tests' {
        $arguments = 'test --locked --offline --release --test cli --test fixtures --test lifecycle --test windows_host --no-run'
        if ($IncludeCollection) {
            $arguments += ' --lib'
            foreach ($name in $m2Targets.Keys) { $arguments += " --test $name" }
        }
        if ($IncludeStorage) {
            foreach ($name in $m3Targets.Keys) { $arguments += " --test $name" }
        }
        if ($IncludeTiming) {
            foreach ($name in $m4Targets.Keys) { $arguments += " --test $name" }
        }
        if ($IncludeRecovery) {
            foreach ($name in $m5Targets.Keys) { $arguments += " --test $name" }
        }
        if ($IncludeResident) {
            foreach ($name in $m6Targets.Keys) { $arguments += " --test $name" }
        }
        Build-Targets 'release' $arguments $true
    }
    Invoke-Check 'build-release' {
        Build-Targets 'product' 'build --locked --offline --release --bin PlaytimeAtlas' $false
        $exe = $builds['product/PlaytimeAtlas']
        Assert-Result ($exe -and [IO.Path]::GetFileName($exe) -ceq 'PlaytimeAtlas.exe') 'missing-release'
        $pe = [IO.BinaryReader]::new([IO.File]::OpenRead($exe))
        try {
            $pe.BaseStream.Position = 60
            $pe.BaseStream.Position = $pe.ReadUInt32()
            Assert-Result ($pe.ReadUInt32() -eq 0x4550 -and $pe.ReadUInt16() -eq 0x8664) 'pe-x64'
            $pe.BaseStream.Position += 86
            Assert-Result ($pe.ReadUInt16() -eq 2) 'pe-subsystem'
            Write-Host "RELEASE version=$version bytes=$($pe.BaseStream.Length) sha256=$((Get-FileHash -LiteralPath $exe).Hash)"
        } finally { $pe.Dispose() }
    }

    Invoke-Check 'baseline' {
        Assert-Result (!(Test-Path -LiteralPath $defaultData)) 'default-directory-already-present'
        $script:startup = @(Get-StartupState) -join [char]10
    }
    Invoke-Check 'isolation' {
        $temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
        Assert-Result (!$temp.StartsWith(($root + '\'), [StringComparison]::OrdinalIgnoreCase)) 'temp-in-checkout'
        $dir = Join-Path $temp ('atlas-verify-' + [guid]::NewGuid().ToString('N'))
        foreach ($path in $dir, "$dir\work", "$dir\data", "$dir\temp") {
            $null = New-Item -ItemType Directory -Path $path
            $owned.Add($path)
        }
        $file = Join-Path $dir 'sentinel'
        $writer = [IO.StreamWriter]::new([IO.File]::Open($file, [IO.FileMode]::CreateNew))
        try {
            $owned.Add($file)
            $writer.Write('untouched')
        } finally { $writer.Dispose() }
        $script:workspace = $dir
        Test-Workspace
    }
    if ($PauseForMonitor) {
        $null = Read-Host 'Build complete. Start the separate monitor now. Press Enter when it is recording'
    }
    foreach ($profile in 'debug', 'release') {
        foreach ($name in $required.Keys) {
            if ($profile -eq 'release' -and ($name -eq 'PlaytimeAtlas' -or
                (!$IncludeCollection -and $name -eq 'steam_playtime_atlas'))) { continue }
            $key = "$profile/$name"
            $minimum = $required[$name]
            Invoke-Check $key { Test-Target $key $minimum }
        }
        if ($IncludeCollection) {
            $m1 = 0
            $m2 = 0
            foreach ($name in 'cli','fixtures','lifecycle','windows_host') { $m1 += [int]$executed["$profile/$name"] }
            foreach ($name in $m2Targets.Keys) { $m2 += [int]$executed["$profile/$name"] }
            Write-Host "SUMMARY profile=$profile m1Integration=$m1 m2Integration=$m2 sharedLibrary=$([int]$executed["$profile/steam_playtime_atlas"])"
            if ($IncludeStorage) {
                $m3 = 0
                foreach ($name in $m3Targets.Keys) { $m3 += [int]$executed["$profile/$name"] }
                Write-Host "SUMMARY profile=$profile m3Integration=$m3"
            }
            if ($IncludeTiming) {
                $m4 = 0
                foreach ($name in $m4Targets.Keys) { $m4 += [int]$executed["$profile/$name"] }
                Write-Host "SUMMARY profile=$profile m4Integration=$m4"
            }
            if ($IncludeRecovery) {
                $m5 = 0
                foreach ($name in $m5Targets.Keys) { $m5 += [int]$executed["$profile/$name"] }
                $unique = $m1 + $m2 + $m3 + $m4 + $m5 + [int]$executed["$profile/steam_playtime_atlas"]
                Write-Host "SUMMARY profile=$profile m5Integration=$m5 unique=$unique"
                if ($IncludeResident) {
                    $m6 = 0
                    foreach ($name in $m6Targets.Keys) { $m6 += [int]$executed["$profile/$name"] }
                    Write-Host "SUMMARY profile=$profile m6Integration=$m6 unique=$($unique + $m6)"
                }
            }
        }
    }
    if ($IncludeCollection) { Invoke-Check 'm2/g01' { Test-G01 } }
    if ($IncludeStorage) { Invoke-Check 'm3/g01' { Test-WriterG01 } }
    if ($IncludeTiming) { Invoke-Check 'm4/g01' { Test-TimingG01 } }
    if ($IncludeRecovery) { Invoke-Check 'm5/r02' { Test-RecoveryR02 } }
    if ($IncludeResident) { Invoke-Check 'm6/l01' { Test-ResidentL01 } }
    Invoke-Check 'app/default' { Test-Entry 'default' '' 3 }
    foreach ($mode in 'once','dashboard','report') {
        Invoke-Check "app/$mode" { Test-Entry $mode "--$mode" 3 }
    }
    Invoke-Check 'app/verify-empty' { Test-Entry 'verify-empty' '--verify' 1 '' 'VERIFY_NOT_INITIALIZED' }
    Invoke-Check 'app/version' { Test-Entry 'version' '--version' 0 }
    Invoke-Check 'app/unknown' { Test-Entry 'unknown' '--test-host' 2 }
    Invoke-Check 'app/conflict' { Test-Entry 'conflict' '--once --tray' 2 }
    if ($IncludeStorage) { Invoke-Check 'deployment' { Test-Deployment } }
} catch {
    $failures++
    Write-Host "FAIL driver category=$($_.Exception.GetType().Name) line=$($_.InvocationInfo.ScriptLineNumber)"
} finally {
    Invoke-Check 'unchanged-lock' {
        Assert-Result ($lockHash -and (Get-FileHash -LiteralPath $lock).Hash -eq $lockHash) 'lock-changed'
    }
    Invoke-Check 'unchanged-user-state' {
        Assert-Result (!(Test-Path -LiteralPath $defaultData)) 'default-directory-created'
        Assert-Result ($null -ne $startup -and $startup -ceq (@(Get-StartupState) -join [char]10)) 'startup-changed'
    }
    Invoke-Check 'final-snapshot' { Test-Workspace }
    Invoke-Check 'cleanup' {
        $errors = 0
        for ($i = $owned.Count - 1; $i -ge 0; $i--) {
            $path = $owned[$i]
            try {
                if ([IO.Path]::GetFileName($path) -eq 'sentinel') {
                    [IO.File]::Delete($path)
                } else {
                    # Nonrecursive. Unknown files are never removed.
                    [IO.Directory]::Delete($path)
                }
            } catch { $errors++ }
        }
        Assert-Result (!$errors) "cleanup-errors-$errors"
    }
}
if ($failures) {
    Write-Host "AUTOMATIC FAIL checks_failed=$failures"
    exit 1
}
Write-Host 'AUTOMATIC PASS - manual desktop and network evidence required separately'
exit 0
