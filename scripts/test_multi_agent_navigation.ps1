param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16132,
    [ValidateRange(30, 180)][int]$TimeoutSeconds = 90,
    [switch]$Hyperlink,
    [string]$LinkText = 'GO TO SLIDE 2',
    [int]$TargetSlide = 2,
    [int]$ShapeId = 0,
    [int]$TextOccurrence = 0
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

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HyperlinkGroupInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
}
'@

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
if ($Hyperlink) {
    $env:PRESENTATOR_PROBE_HYPERLINK = '1'
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGETS = [string]$TargetSlide
} else {
    $env:PRESENTATOR_PROBE_ANIMATION = 'long'
}
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '500'
$env:PRESENTATOR_PROBE_STEP_HOLD_MS = '200'
try {
    $prepareArgs = @(
        '--mode', 'controller', '--profile', $controllerProfile,
        '--lab', '--lab-agents', '2', '--lab-port', "$Port", '--lab-prepare-only'
    )
    $prepare = Start-Process -FilePath $ExePath -ArgumentList $prepareArgs -PassThru
    if (-not $prepare.WaitForExit($TimeoutSeconds * 1000)) {
        throw 'Headless Lab profile preparation timeout'
    }
    if ($prepare.ExitCode -ne 0) {
        throw "Headless Lab profile preparation failed with exit code $($prepare.ExitCode)"
    }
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
    if ($Hyperlink) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_INPUT_READY' } $TimeoutSeconds 'OOXML hyperlink input was not ready'
        $controller.Refresh()
        if ($controller.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable for hyperlink input' }
        [HyperlinkGroupInput]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        foreach ($focusAttempt in 1..10) {
            [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 200
            if ([HyperlinkGroupInput]::GetForegroundWindow() -eq $controller.MainWindowHandle) { break }
            if ($focusAttempt -eq 10) { throw 'Controller foreground HWND was not confirmed for hyperlink input' }
        }
        $found = 0
        $target = $null
        $log = Read-Log $controllerLog
        $lines = [regex]::Matches($log, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')
        foreach ($match in $lines) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.matched -eq $true -and $region.text -eq $LinkText -and ($ShapeId -eq 0 -or $region.shape_id -eq $ShapeId)) {
                if ($found -eq $TextOccurrence) { $target = $region; break }
                $found += 1
            }
        }
        if ($null -eq $target) { throw "No matched hyperlink target in Controller log: $LinkText shape=$ShapeId" }
        if (-not [HyperlinkGroupInput]::SetCursorPos([int]$target.x, [int]$target.y)) { throw 'SetCursorPos failed' }
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        Write-Output "HYPERLINK_GROUP_BEFORE_INPUT foreground=$([HyperlinkGroupInput]::GetForegroundWindow()) controller=$($controller.MainWindowHandle)"
        [HyperlinkGroupInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [HyperlinkGroupInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
        Write-Output "HYPERLINK_GROUP_PHYSICAL_INPUT text=$LinkText shape=$ShapeId occurrence=$TextOccurrence x=$($target.x) y=$($target.y) foreground=$([HyperlinkGroupInput]::GetForegroundWindow()) controller=$($controller.MainWindowHandle)"
        Wait-Until { (Read-Log $controllerLog) -match "OOXML_HYPERLINK_GROUP_OBSERVED stage=1 target=$TargetSlide" } $TimeoutSeconds 'Native+Raster did not observe hyperlink target'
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
    if (-not $Hyperlink -and $combined -notmatch 'NATIVE_NAV_ACTION_DISPATCHED') {
        throw 'No real NativeAction execution trace was found'
    }
    Write-Output "MULTI_AGENT_NAVIGATION OK profile=$controllerProfile agents=2 mixed=native_raster progress=$progress"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_STEP_HOLD_MS -ErrorAction SilentlyContinue
}
