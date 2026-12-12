#Requires -Version 5.1
<#
    Windows smoke test for the real multi-process Fleet bench.

    Starts the Release EXE as a lab Controller, lets it spawn real Agent
    processes, verifies registration and unique AgentIds in profile logs, then
    closes only that Controller and checks that its child Agents were closed.

    It never enumerates or kills Presentator processes by image name.
#>
param(
    [ValidateRange(1, 10)]
    [int]$Agents = 2,

    [string]$Exe = '',

    [ValidateRange(1, 65535)]
    [int]$Port = 15901,

    [ValidateRange(5, 60)]
    [int]$TimeoutSeconds = 25
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Exe)) {
    $Exe = Join-Path $root 'target\release\presentator.exe'
}
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Release EXE not found: $Exe. Run scripts\build_release.ps1 first."
}

$suffix = (Get-Date -Format 'HHmmss') + '-' + $PID
$controllerProfile = "smoke-controller-$suffix"
if ($controllerProfile.Length -gt 48) { $controllerProfile = $controllerProfile.Substring(0, 48) }
$profileRoot = Join-Path $env:APPDATA "presenter\profiles"
$controllerDir = Join-Path $profileRoot $controllerProfile
$controllerLog = Join-Path $controllerDir 'presentator.log'

function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return (Get-Content -LiteralPath $path -Encoding UTF8 -Raw) }
    return ''
}

$arguments = @(
    '--mode', 'controller', '--ui', 'legacy',
    '--profile', $controllerProfile,
    '--lab',
    '--lab-agents', "$Agents",
    '--lab-port', "$Port"
)

Write-Host "Starting smoke Controller $controllerProfile ..."
$controller = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $listening = $false
    while ((Get-Date) -lt $deadline) {
        if ($controller.HasExited) {
            throw "Controller exited early with code $($controller.ExitCode). Log: $controllerLog"
        }
        try {
            $client = [System.Net.Sockets.TcpClient]::new()
            $task = $client.ConnectAsync('127.0.0.1', $Port)
            if ($task.Wait(300) -and $client.Connected) { $listening = $true; $client.Close(); break }
            $client.Close()
        } catch { }
        Start-Sleep -Milliseconds 250
    }
    if (-not $listening) { throw "Controller did not listen on 127.0.0.1:$Port. Log: $controllerLog" }

    $expected = @()
    for ($i = 1; $i -le $Agents; $i++) { $expected += ('lab-agent-{0:00}' -f $i) }
    # Lab profiles are namespaced by the Controller profile.
    $expected = $expected | ForEach-Object { "$controllerProfile-$_" }

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $ready = $false
    while ((Get-Date) -lt $deadline) {
        $log = Read-Log $controllerLog
        $registered = ([regex]::Matches($log, 'AGENT_ONLINE')).Count
        $spawned = ([regex]::Matches($log, 'FLEET_LAB_SPAWN')).Count
        if ($registered -ge $Agents -and $spawned -ge $Agents) { $ready = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $ready) { throw "Agents did not register within $TimeoutSeconds s. Log: $controllerLog" }

    $ids = @{}
    foreach ($name in $expected) {
        $dir = Join-Path $profileRoot $name
        $fleet = Join-Path $dir 'fleet_settings.json'
        if (-not (Test-Path -LiteralPath $fleet)) { throw "Agent profile was not created: $name" }
        $cfg = Get-Content -LiteralPath $fleet -Encoding UTF8 -Raw | ConvertFrom-Json
        $id = [string]$cfg.agent.agent_id
        if ([string]::IsNullOrWhiteSpace($id)) { throw "AgentId is empty in profile $name" }
        if ($ids.ContainsKey($id)) { throw "Duplicate AgentId $id in profiles $name and $($ids[$id])" }
        $ids[$id] = $name
        $agentLog = Read-Log (Join-Path $dir 'presentator.log')
        if ($agentLog -notmatch 'AGENT_CONNECTED') { throw "Agent $name did not connect. Log: $dir\presentator.log" }
        if ($agentLog -match 'wrong-secret|secret_plain') { throw "Agent log contains a secret-like value: $name" }
    }
    Write-Host "OK: $Agents real Agent processes registered with unique AgentIds."

    # Close only this Controller window; it must close its own child Agents.
    $closed = $controller.CloseMainWindow()
    if (-not $closed) { throw 'Could not send WM_CLOSE to the Controller window.' }
    if (-not $controller.WaitForExit(15000)) {
        $controller.Kill()
        $controller.WaitForExit(5000)
        throw 'Controller did not exit within 15 s after WM_CLOSE.'
    }
    Write-Host "Controller exited with code $($controller.ExitCode)."

    $log = Read-Log $controllerLog
    if ($log -notmatch 'FLEET_LAB_CLOSE_ALL' -and $log -notmatch 'FLEET_LAB_CLOSE_REQUEST') {
        throw "Controller did not report closing the lab Agents. Log: $controllerLog"
    }
    foreach ($name in $expected) {
        if ($log -notmatch [regex]::Escape("FLEET_LAB_CLOSED profile=$name")) {
            throw "Controller did not close its Agent $name. Log: $controllerLog"
        }
    }
    Write-Host 'OK: controller closed only its own lab Agents.'
    Write-Host 'SMOKE TEST PASSED'
} finally {
    if (-not $controller.HasExited) {
        Write-Host 'Cleaning up the smoke Controller started by this script...'
        $controller.Kill()
        $controller.WaitForExit(5000) | Out-Null
    }
}
