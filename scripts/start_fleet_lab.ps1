#Requires -Version 5.1
<#
    Start a local Fleet test bench: one Controller profile plus N real Agent
    processes on the same Windows computer.

    The Controller starts the server on 127.0.0.1 and spawns the Agents through
    the same LabManager as the GUI. Secrets are placed only in DPAPI-protected
    profile files, never in command-line arguments.

    Example:
        powershell -ExecutionPolicy Bypass -File .\scripts\start_fleet_lab.ps1 -Agents 3
#>
param(
    [ValidateRange(1, 10)]
    [int]$Agents = 2,

    [string]$Exe = '',

    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9_-]*$')]
    [string]$ControllerProfile = 'lab-controller',

    [ValidateRange(1, 65535)]
    [int]$Port = 15900,

    [ValidateRange(0, 3600)]
    [int]$DisconnectAfter = 0,

    [switch]$Wait
)

$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Exe)) {
    $Exe = Join-Path $root 'target\release\presentator.exe'
}
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Release EXE not found: $Exe. Build it with scripts\build_release.ps1 first."
}

# The Controller is the only process started here. It spawns Agents itself, so
# this script does not duplicate profile preparation or process bookkeeping.
$arguments = @(
    '--mode', 'controller', '--ui', 'legacy',
    '--profile', $ControllerProfile,
    '--lab',
    '--lab-agents', "$Agents",
    '--lab-port', "$Port"
)
if ($DisconnectAfter -gt 0) {
    $arguments += @('--lab-disconnect-after', "$DisconnectAfter")
}

Write-Host "Controller EXE : $Exe"
Write-Host "Profile        : $ControllerProfile"
Write-Host "Loopback port  : 127.0.0.1:$Port"
Write-Host "Agents         : $Agents"
Write-Host 'Starting Controller (it will spawn the Agents)...'

$controller = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru
Write-Host "Controller PID : $($controller.Id)"
Write-Host "Profile data   : $env:APPDATA\presenter\profiles\$ControllerProfile"
Write-Host 'Close the Controller window to stop the whole bench (its Agents are closed with it).'

# Wait for this Controller's own success marker in its profile log, not merely
# for some process listening on the port. A foreign server on the same port must
# not receive our lab Agents.
$logPath = Join-Path $env:APPDATA "presenter\profiles\$ControllerProfile\presentator.log"
$deadline = (Get-Date).AddSeconds(15)
$listening = $false
while ((Get-Date) -lt $deadline) {
    if ($controller.HasExited) {
        throw "Controller exited early with code $($controller.ExitCode). Check its profile log: $logPath"
    }
    $log = ''
    if (Test-Path -LiteralPath $logPath) {
        $log = Get-Content -LiteralPath $logPath -Encoding UTF8 -Raw
    }
    if ($log -match 'FLEET_SERVER_ERROR') {
        $line = ($log -split "`r?`n" | Where-Object { $_ -match 'FLEET_SERVER_ERROR' } | Select-Object -Last 1)
        throw "Controller could not start its server (port $Port is probably busy): $line"
    }
    $ownStart = "FLEET_SERVER_STARTED address=127.0.0.1:$Port"
    if ($log.Contains("[$($controller.Id)]") -and $log.Contains($ownStart)) {
        try {
            $client = [System.Net.Sockets.TcpClient]::new()
            $task = $client.ConnectAsync('127.0.0.1', $Port)
            if ($task.Wait(500) -and $client.Connected) {
                $listening = $true
                $client.Close()
                break
            }
            $client.Close()
        } catch {
            # The log says our server started; give the listener a moment.
        }
    }
    Start-Sleep -Milliseconds 250
}
if (-not $listening) {
    throw "Controller $($controller.Id) did not start its own server on 127.0.0.1:$Port within 15 seconds. Log: $logPath"
}
Write-Host "Controller $($controller.Id) is listening on 127.0.0.1:$Port."

if ($Wait) {
    $controller.WaitForExit()
    Write-Host "Controller exited with code $($controller.ExitCode)."
    exit $controller.ExitCode
}
