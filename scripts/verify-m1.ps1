#Requires -Version 5.1
[CmdletBinding()]
param([switch]$PauseForMonitor, [switch]$IncludeCollection)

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
$required = [ordered]@{}
foreach ($name in $m1Targets.Keys) { $required[$name] = $m1Targets[$name] }
if ($IncludeCollection) {
    foreach ($name in $m2Targets.Keys) { $required[$name] = $m2Targets[$name] }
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
function Invoke-Program([string]$File, [string]$Arguments, [int]$Seconds = 180, [switch]$Isolated) {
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
    }
    $started = $false
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $started = $process.Start()
        Assert-Result $started 'launch'
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        Assert-Result ($process.WaitForExit(1000 * $Seconds)) 'timeout'
        $timer.Stop()
        Assert-Result ($stdout.Wait(5000) -and $stderr.Wait(5000)) 'pipe-timeout'
        return @{
            Code = $process.ExitCode
            Out = $stdout.Result
            Err = $stderr.Result
            Ms = [Math]::Round($timer.Elapsed.TotalMilliseconds, 3)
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
    $result = Invoke-Program $tools['cargo'] $Arguments
    Assert-Result ($result.Code -eq 0) "cargo-exit-$($result.Code)"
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
    # Snapshot only the two per-user startup keys. Never print names or values.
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
    $test = Invoke-Program $builds[$Key] '--test-threads=4 --show-output' 120 -Isolated
    Assert-Result (($test.Out + $test.Err) -cnotmatch 'sample-[a-f0-9]{16}') 'marker-in-output'
    $totals = [regex]::Matches($test.Out, '(?m)^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; \d+ measured; (\d+) filtered out;')
    Assert-Result ($totals.Count -eq 1) "test-summary-exit-$($test.Code)"
    $counts = $totals[0].Groups
    $passed = [int]$counts[1].Value
    $failed = [int]$counts[2].Value
    $ignored = [int]$counts[3].Value
    $filtered = [int]$counts[4].Value
    Write-Host "TEST $Key exit=$($test.Code) passed=$passed failed=$failed ignored=$ignored filtered=$filtered"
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
    Test-Workspace
    $executed[$Key] = $passed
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

function Test-Entry([string]$Label, [string]$Arguments, [int]$Code) {
    Assert-Result ($builds.ContainsKey('product/PlaytimeAtlas')) 'missing-release'
    $result = Invoke-Program $builds['product/PlaytimeAtlas'] $Arguments 10 -Isolated
    $out = ''
    $err = ''
    if ($Code -eq 0) { $out = "PlaytimeAtlas $version" + [char]10 }
    if ($Code -eq 2) { $err = 'INVALID_ARGUMENT' + [char]10 }
    if ($Code -eq 3) { $err = 'NOT_IMPLEMENTED' + [char]10 }
    Write-Host "APP $Label exit=$($result.Code) stdout=$($result.Out.Length) stderr=$($result.Err.Length) ms=$($result.Ms)"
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
            Invoke-Check $key { Test-Target $key $required[$name] }
        }
        if ($IncludeCollection) {
            $m1 = 0
            $m2 = 0
            foreach ($name in 'cli','fixtures','lifecycle','windows_host') { $m1 += [int]$executed["$profile/$name"] }
            foreach ($name in $m2Targets.Keys) { $m2 += [int]$executed["$profile/$name"] }
            Write-Host "SUMMARY profile=$profile m1Integration=$m1 m2Integration=$m2 sharedLibrary=$([int]$executed["$profile/steam_playtime_atlas"])"
        }
    }
    if ($IncludeCollection) { Invoke-Check 'm2/g01' { Test-G01 } }
    Invoke-Check 'app/default' { Test-Entry 'default' '' 3 }
    foreach ($mode in 'once','tray','dashboard','report','verify') {
        Invoke-Check "app/$mode" { Test-Entry $mode "--$mode" 3 }
    }
    Invoke-Check 'app/version' { Test-Entry 'version' '--version' 0 }
    Invoke-Check 'app/unknown' { Test-Entry 'unknown' '--test-host' 2 }
    Invoke-Check 'app/conflict' { Test-Entry 'conflict' '--once --tray' 2 }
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
