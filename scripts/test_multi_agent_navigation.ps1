param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16132,
    [ValidateRange(30, 180)][int]$TimeoutSeconds = 90
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = "nav132-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
$agentProfiles = @("$controllerProfile-lab-agent-01", "$controllerProfile-lab-agent-02")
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
$env:PRESENTATOR_PROBE_ANIMATION = 'long'
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '500'
$env:PRESENTATOR_PROBE_STEP_HOLD_MS = '200'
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
    if (-not $controller.WaitForExit($TimeoutSeconds * 1000 + 90000)) {
        throw "Real multi-Agent probe timeout. Log: $controllerLog"
    }
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'EMBEDDED_PLAYER_PROBE|NATIVE_ACTION_(SENT|TERMINAL)|OOXML_NAV_OUTCOME'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Real multi-Agent probe failed with exit code $($controller.ExitCode)"
    }
    $progress = ([regex]::Matches($log, 'AGENT_PROGRESS')).Count
    if ($progress -ne 2) { throw "Expected two per-Agent progress traces, got $progress" }
    $nativeLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")
    $rasterLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")
    $combined = $nativeLog + $rasterLog
    if ($combined -notmatch 'NATIVE_NAV_ACTION_DISPATCHED') {
        throw 'No real NativeAction execution trace was found'
    }
    Write-Output "MULTI_AGENT_NAVIGATION OK profile=$controllerProfile agents=2 mixed=native_raster progress=$progress"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_STEP_HOLD_MS -ErrorAction SilentlyContinue
}
