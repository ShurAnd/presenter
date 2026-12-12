#Requires -Version 5.1
<#
    Real-process lifecycle smoke test for the Offline status fix.

    Phase 1: close an Agent window with WM_CLOSE; Controller must log
             AGENT_OFFLINE for exactly that Agent and keep the other Online.
    Phase 2: lab timer calls the same Agent "Disconnect" path; Controller must
             log AGENT_OFFLINE while the Agent process is still alive.

    It reads Controller profile logs (the same authoritative snapshot the GUI
    uses), never enumerates Presentator processes by image name.
#>
param(
    [string]$Exe = '',
    [ValidateRange(1, 65535)]
    [int]$Port = 15921,
    [ValidateRange(5, 60)]
    [int]$TimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Exe)) {
    $Exe = Join-Path $root 'target\release\presentator.exe'
}
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Release EXE not found: $Exe. Run scripts\build_release.ps1 first."
}

$profilesRoot = Join-Path $env:APPDATA 'presenter\profiles'
function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return (Get-Content -LiteralPath $path -Encoding UTF8 -Raw) }
    return ''
}
function Wait-Log([string]$path, [string]$pattern, [int]$seconds) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        $text = Read-Log $path
        if ($text -match $pattern) { return $text }
        Start-Sleep -Milliseconds 200
    }
    return $null
}
function Start-LabController([string]$profile, [int]$agents, [int]$disconnectAfter, [int]$port) {
    $args = @(
        '--mode', 'controller', '--ui', 'legacy', '--profile', $profile, '--lab',
        '--lab-agents', "$agents", '--lab-port', "$port"
    )
    if ($disconnectAfter -gt 0) { $args += @('--lab-disconnect-after', "$disconnectAfter") }
    $p = Start-Process -FilePath $Exe -ArgumentList $args -PassThru
    $log = Join-Path $profilesRoot "$profile\presentator.log"
    if (-not (Wait-Log $log "FLEET_SERVER_STARTED address=127.0.0.1:$port" 20)) {
        throw "Controller $($p.Id) did not start on 127.0.0.1:$port. Log: $log"
    }
    return @{ Process = $p; Log = $log }
}
function Stop-LabController($controller) {
    $p = $controller.Process
    if (-not $p.HasExited) {
        $null = $p.CloseMainWindow()
        if (-not $p.WaitForExit(15000)) {
            $p.Kill()
            $p.WaitForExit(5000) | Out-Null
            throw "Controller $($p.Id) did not exit after WM_CLOSE."
        }
    }
}
function Parse-Spawned([string]$log) {
    $map = @{}
    foreach ($m in [regex]::Matches($log, 'FLEET_LAB_SPAWN profile=(\S+) pid=(\d+)')) {
        $map[$m.Groups[1].Value] = [int]$m.Groups[2].Value
    }
    return $map
}

$run = (Get-Date -Format 'HHmmss') + '-' + $PID
$windowProfile = "life-window-$run"
$manualProfile = "life-manual-$run"
$failed = $false
$controller = $null
try {
    # --- Phase 1: closing an Agent window must produce Offline for that Agent.
    $controller = Start-LabController $windowProfile 2 0 $Port
    $log = $controller.Log
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ([regex]::Matches((Read-Log $log), 'AGENT_ONLINE id=').Count -lt 2 -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 200
    }
    $text = Read-Log $log
    $agents = @([regex]::Matches($text, 'AGENT_ONLINE id=(\S+) .*?session=(\d+)') | ForEach-Object {
        @{ Id = $_.Groups[1].Value; Session = $_.Groups[2].Value }
    })
    if ($agents.Count -lt 2) { throw "Two Agents did not register. Log: $log" }
    $spawned = Parse-Spawned $text
    $firstProfile = @($spawned.Keys | Sort-Object)[0]
    $firstPid = $spawned[$firstProfile]
    $proc = Get-Process -Id $firstPid -ErrorAction Stop
    if (-not $proc.CloseMainWindow()) { throw "Could not send WM_CLOSE to Agent PID $firstPid" }
    if (-not $proc.WaitForExit(10000)) { throw "Agent PID $firstPid did not exit after WM_CLOSE" }
    if (-not (Wait-Log $log "FLEET_LAB_CLOSED profile=$firstProfile" 10)) {
        throw "Controller did not acknowledge closed profile $firstProfile"
    }
    $offlineCount = ([regex]::Matches((Read-Log $log), 'AGENT_OFFLINE id=')).Count
    if ($offlineCount -ne 1) { throw "Expected exactly one AGENT_OFFLINE after closing one Agent, got $offlineCount" }
    Write-Host "PASS: closing an Agent window produced exactly one Offline status."
    Stop-LabController $controller

    # --- Phase 2: manual Disconnect path (same code as the UI button) must
    #     produce Offline while the Agent process remains alive.
    $manualPort = $Port + 1
    $controller = Start-LabController $manualProfile 1 4 $manualPort
    $log = $controller.Log
    $online = Wait-Log $log 'AGENT_ONLINE id=\S+ .*?session=' 20
    if ($null -eq $online) { throw "Manual-disconnect Agent did not register. Log: $log" }
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $manual = $null
    while ((Get-Date) -lt $deadline) {
        $text = Read-Log $log
        $offline = [regex]::Match($text, 'AGENT_OFFLINE id=(\S+) session=(\d+) reason=([^\r\n]*)')
        if ($offline.Success) { $manual = $offline; break }
        Start-Sleep -Milliseconds 200
    }
    if ($null -eq $manual) { throw "No AGENT_OFFLINE after lab manual disconnect. Log: $log" }
    $agentId = $manual.Groups[1].Value
    $spawned = Parse-Spawned (Read-Log $log)
    $agentPid = @($spawned.Values)[0]
    if (-not (Get-Process -Id $agentPid -ErrorAction SilentlyContinue)) {
        throw "Agent process $agentPid exited; manual disconnect must keep the process alive."
    }
    $agentLog = Join-Path (Join-Path $profilesRoot (@($spawned.Keys)[0])) 'presentator.log'
    if (-not (Wait-Log $agentLog 'FLEET_AGENT_MANUAL_DISCONNECT reason=lab_timer' 5)) {
        throw "Agent did not log the manual disconnect request. Log: $agentLog"
    }
    if (-not (Wait-Log $agentLog 'MANUAL_TRANSPORT_CLOSE' 5)) {
        throw "Agent did not log transport close. Log: $agentLog"
    }
    if ((Read-Log $log) -notmatch "AGENT_OFFLINE id=$agentId ") {
        throw "Controller status for $agentId did not become Offline."
    }
    $offlineLine = ((Read-Log $log) -split "`r?`n" | Where-Object { $_ -match "AGENT_OFFLINE id=$agentId " } | Select-Object -Last 1)
    $manualLine = ((Read-Log $agentLog) -split "`r?`n" | Where-Object { $_ -match 'FLEET_AGENT_MANUAL_DISCONNECT reason=lab_timer' } | Select-Object -Last 1)
    if ($offlineLine -and $manualLine) {
        $fmt = 'yyyy-MM-dd HH:mm:ss.fff'
        $tManual = [datetime]::ParseExact($manualLine.Substring(0, 23), $fmt, [Globalization.CultureInfo]::InvariantCulture)
        $tOffline = [datetime]::ParseExact($offlineLine.Substring(0, 23), $fmt, [Globalization.CultureInfo]::InvariantCulture)
        $latency = ($tOffline - $tManual).TotalSeconds
        Write-Host ("Manual Disconnect -> Controller Offline: {0:N3} s" -f $latency)
        if ($latency -gt 2.0) { throw "Offline latency too high: $latency s" }
    }
    Write-Host "PASS: manual Disconnect produced Offline while the Agent process stayed alive."
    Stop-LabController $controller
    Write-Host 'LIFECYCLE SMOKE TEST PASSED'
} catch {
    $failed = $true
    Write-Host "FAILED: $_"
    throw
} finally {
    if ($null -ne $controller -and -not $controller.Process.HasExited) {
        try { Stop-LabController $controller } catch { $controller.Process.Kill() }
    }
    if (-not $failed) {
        Get-ChildItem $profilesRoot -Directory -ErrorAction SilentlyContinue | Where-Object {
            $_.Name -eq $windowProfile -or $_.Name -like "$windowProfile-lab-agent-*" -or
            $_.Name -eq $manualProfile -or $_.Name -like "$manualProfile-lab-agent-*"
        } | Remove-Item -Recurse -Force
    }
}
