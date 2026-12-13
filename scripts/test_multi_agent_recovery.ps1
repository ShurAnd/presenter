param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16133,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = New-TestProfileName "recovery133-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
$agentProfiles = @("$controllerProfile-lab-agent-01", "$controllerProfile-lab-agent-02")
$signal = Join-Path $root "target\package133-recovery-$PID.signal"
$ack = Join-Path $root "target\package133-recovery-$PID.ack"
$processes = @()
$controller = $null
$prepare = $null

function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
    return ''
}
function Wait-Until([scriptblock]$condition, [int]$seconds, [string]$message) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 250
    }
    throw $message
}
function Close-Owned([System.Diagnostics.Process]$process) {
    if ($null -eq $process -or $process.HasExited) { return }
    $process.CloseMainWindow() | Out-Null
    if (-not $process.WaitForExit(15000)) {
        $process.Kill()
        $process.WaitForExit(5000) | Out-Null
    }
}

$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '200'
$env:PRESENTATOR_PROBE_RECOVERY_SIGNAL = $signal
$env:PRESENTATOR_PROBE_RECOVERY_ACK = $ack
try {
    $prepareArgs = @(
        '--mode', 'controller', '--ui', 'legacy', '--profile', $controllerProfile,
        '--lab', '--lab-agents', '2', '--lab-port', "$Port"
    )
    $prepare = Start-Process -FilePath $ExePath -ArgumentList $prepareArgs -PassThru
    Wait-Until {
        $log = Read-Log $controllerLog
        ([regex]::Matches($log, 'AGENT_ONLINE')).Count -ge 2 -and
            ([regex]::Matches($log, 'FLEET_LAB_SPAWN')).Count -ge 2
    } $TimeoutSeconds 'Lab profile preparation did not register two Agents'
    Close-Owned $prepare
    $prepare = $null

    $controller = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $controllerProfile, '--embedded-player-probe'
    ) -PassThru
    Start-Sleep -Milliseconds 700
    foreach ($profile in $agentProfiles) {
        $agent = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'agent', '--profile', $profile, '--auto-connect', '--lab'
        ) -PassThru
        $processes += $agent
    }
    Wait-Until {
        (Read-Log $controllerLog) -match 'EMBEDDED_PLAYER_PROBE READY'
    } $TimeoutSeconds 'Mixed Native+Raster show did not become ready'

    $nativeIndex = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') { 0 } else { 1 }
    $controllerLogText = Read-Log $controllerLog
    $nativeMatch = [regex]::Match($controllerLogText, 'REAL_AGENTS native=(\S+)')
    if (-not $nativeMatch.Success) { throw 'Native AgentId marker is missing' }
    $nativeId = $nativeMatch.Groups[1].Value
    Close-Owned $processes[$nativeIndex]
    Wait-Until {
        (Read-Log $controllerLog) -match "AGENT_OFFLINE id=$([regex]::Escape($nativeId))"
    } 30 'Controller did not observe Native Agent offline'
    Set-Content -LiteralPath $signal -Value 'stopped' -Encoding ASCII
    Wait-Until { Test-Path -LiteralPath $ack -PathType Leaf } 30 'Probe did not apply target while Agent was offline'

    $restarted = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'agent', '--profile', $agentProfiles[$nativeIndex], '--auto-connect', '--lab'
    ) -PassThru
    $processes += $restarted

    if (-not $controller.WaitForExit($TimeoutSeconds * 1000)) {
        throw "Real multi-Agent recovery probe timeout. Log: $controllerLog"
    }
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'EMBEDDED_PLAYER_PROBE|RESTORE_88|AGENT_OFFLINE|AGENT_ONLINE|RECOVERY'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Real multi-Agent recovery probe failed with exit code $($controller.ExitCode)"
    }
    foreach ($marker in @('RECOVERY_TARGET slide=3', 'RESTORE_DEVICE slide=3', 'RESTORE_ALL native=3 raster=3')) {
        if ($log -notmatch [regex]::Escape($marker)) { throw "Missing recovery marker: $marker" }
    }
    Write-Output "MULTI_AGENT_RECOVERY OK profile=$controllerProfile agents=2 mixed=native_raster restart=same_profile target=3 ooxml_generation=same"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item -LiteralPath $signal, $ack -Force -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_SIGNAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_ACK -ErrorAction SilentlyContinue
}
