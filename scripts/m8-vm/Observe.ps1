#Requires -Version 5.1
# Dot-sourced only after Run-M8's guest checks. No observer or network probes here.
if(!$confirmCleanVM -or !$ConfirmObserver -or $Mode -notin @('T30Offline','T30Isolated')){
    throw 'Use Run-M8 on a prepared monitored guest'
}
& "$kit\source\scripts\m7-vm\New-XXGame.ps1" -Work $workDir
$local=Join-Path $workDir 'app'
$null=New-Item -ItemType Directory -Path $local
$log=Join-Path $workDir 'observation.txt'
$page=Join-Path $local 'SteamPlaytimeAtlas\Dashboard.html'
$sample=Join-Path $workDir 'synthetic'
function Get-AtlasLogFingerprints {
    $files=Get-ChildItem -LiteralPath "$sample\Steam" -Recurse -File | Sort-Object FullName
    if(@($files).Count -ne 5){throw 'Unexpected synthetic file inventory'}
    return (($files | ForEach-Object {(Get-FileHash -LiteralPath $_.FullName).Hash}) -join '-')
}
function Invoke-AtlasObservedProduct([string]$Argument,[int]$Seconds) {
    $params=New-Object System.Diagnostics.ProcessStartInfo
    $params.FileName="$kit\candidate\release\PlaytimeAtlas.exe"
    $params.WorkingDirectory=$workDir
    $params.UseShellExecute=$false
    $params.RedirectStandardOutput=$true
    $params.RedirectStandardError=$true
    $params.Arguments=$Argument
    $params.EnvironmentVariables['LOCALAPPDATA']=$local
    $params.EnvironmentVariables['ProgramFiles(x86)']=$sample
    $params.EnvironmentVariables['ProgramFiles']=$sample
    $child=[Diagnostics.Process]::Start($params)
    try {
        $line="utc=$([DateTime]::UtcNow.ToString('o')) pid=$($child.Id) arg=$Argument"
        Write-Host $line
        Add-Content -LiteralPath $log -Value $line -Encoding UTF8
        $out=$child.StandardOutput.ReadToEndAsync()
        $err=$child.StandardError.ReadToEndAsync()
        if(!$child.WaitForExit($Seconds*1000)){
            if(!$child.HasExited){$child.Kill();$null=$child.WaitForExit(3000)}
            throw 'Observed product timed out'
        }
        $expect=if($Argument -eq '--verify'){'VERIFY_OK'}else{''}
        if($child.ExitCode -ne 0 -or $err.Result.Length -ne 0 -or $out.Result.Trim() -cne $expect){
            throw 'Unexpected product result'
        }
        Add-Content -LiteralPath $log -Value "exit=0 ms=$([int]($child.ExitTime-$child.StartTime).TotalMilliseconds)" -Encoding UTF8
    } finally { $child.Dispose() }
}
function Read-AtlasSyntheticVersion {
    $body=[IO.File]::ReadAllText($page)
    $match=[regex]::Match($body,'<script id="snapshot" type="application/json">([^<]+)</script>')
    if(!$match.Success){throw 'Missing report snapshot'}
    $data=ConvertFrom-Json -InputObject $match.Groups[1].Value
    if($data.games.Count -ne 2 -or $data.sessions.Count -ne 2 -or @($data.games | Where-Object { $_.name -cnotmatch '^XXGame' }).Count){
        throw 'Synthetic discovery or name check failed'
    }
    return [long]$data.version
}
$prior=Get-AtlasLogFingerprints
Set-Content -LiteralPath $log -Encoding UTF8 -Value @("scope=$Mode","release=$hash","manifest=$manifest","observer_verdict=PENDING")
Invoke-AtlasObservedProduct '--once' 25
Invoke-AtlasObservedProduct '--verify' 15
Invoke-AtlasObservedProduct '--report' 25
$version=Read-AtlasSyntheticVersion
Write-Host 'Open app\SteamPlaytimeAtlas\Dashboard.html from this run folder in Explorer. Check the offline page and close it.'
if((Read-Host 'With the observer still recording, type EDIT to open the local editor') -cne 'EDIT'){throw 'No edit request'}
Write-Host 'Exclude ONE archived session. Preview, confirm, then use the in-page close button within 90 seconds.'
Invoke-AtlasObservedProduct '--dashboard' 90
Invoke-AtlasObservedProduct '--verify' 15
if((Read-AtlasSyntheticVersion) -ne ($version+1) -or (Get-AtlasLogFingerprints) -cne $prior){throw 'Unexpected data or source delta'}
Add-Content -LiteralPath $log -Value 'games=2 sessions=2 data_version_delta=1 source_delta=0' -Encoding UTF8
Write-Host 'Functional steps complete. Independent T30 network verdict still required. Keep all raw data in the guest.'
