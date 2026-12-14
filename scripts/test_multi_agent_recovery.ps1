param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16133,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150,
    [switch]$ExplicitChairman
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
$chairmanReady = Join-Path $root "target\package140-recovery-chairman-$PID.ready"
$chairmanDone = Join-Path $root "target\package140-recovery-chairman-$PID.done"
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

if ($ExplicitChairman) {
    Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class RecoveryChairmanWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var cls = new StringBuilder(64); GetClassNameW(hwnd, cls, 64);
            if (pid == wanted && IsWindowVisible(hwnd) && cls.ToString() == "screenClass") {
                found = hwnd; return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@
}

$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '200'
$env:PRESENTATOR_PROBE_RECOVERY_SIGNAL = $signal
$env:PRESENTATOR_PROBE_RECOVERY_ACK = $ack
if ($ExplicitChairman) {
    $env:PRESENTATOR_PROBE_SHARED_CHAIRMAN = '1'
    $env:PRESENTATOR_PROBE_DEFER_PHYSICAL = '1'
    $env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT = '1'
    $env:PRESENTATOR_PROBE_CHAIRMAN_KEEP_AUTHORITY = '1'
    $env:PRESENTATOR_PROBE_RECOVERY_CHAIRMAN = '1'
    $env:PRESENTATOR_PROBE_CHAIRMAN_READY = $chairmanReady
    $env:PRESENTATOR_PROBE_CHAIRMAN_DONE = $chairmanDone
}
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
    Wait-Until {
        $readyPattern = if ($ExplicitChairman) { 'SHARED_CHAIRMAN RECOVERY_AUTHORITY_KEPT' } else { 'EMBEDDED_PLAYER_PROBE READY' }
        (Read-Log $controllerLog) -match $readyPattern
    } $TimeoutSeconds 'Mixed Native+Raster show and requested Chairman authority did not become ready'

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

    if ($ExplicitChairman) {
        Wait-Until {
            (Test-Path -LiteralPath $chairmanReady -PathType Leaf) -and
                (Get-Content -LiteralPath $chairmanReady -Raw -Encoding ASCII).Trim() -eq '90:next'
        } $TimeoutSeconds 'Recovered Chairman explicit input was not requested'
        $nativeLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[$nativeIndex])\presentator.log")
        $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
        if ($pidMatches.Count -eq 0) { throw 'Recovered Native PowerPoint PID is missing' }
        $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
        $hwnd = [RecoveryChairmanWindow]::FindSlideShow($pptPid)
        if ($hwnd -eq [IntPtr]::Zero) { throw 'Recovered Native slideshow HWND is missing' }
        [RecoveryChairmanWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
        [RecoveryChairmanWindow]::BringWindowToTop($hwnd) | Out-Null
        [RecoveryChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
        [RecoveryChairmanWindow]::SetActiveWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 100
        [RecoveryChairmanWindow]::keybd_event(0x27, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [RecoveryChairmanWindow]::keybd_event(0x27, 0, 2, [UIntPtr]::Zero)
        Set-Content -LiteralPath $chairmanDone -Value '90:next' -Encoding ASCII
        Write-Output "RECOVERY_CHAIRMAN_INPUT key=right pid=$pptPid hwnd=$hwnd"
    }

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
    $requiredMarkers = @('RECOVERY_TARGET slide=3', 'RESTORE_DEVICE slide=3')
    if (-not $ExplicitChairman) { $requiredMarkers += 'RESTORE_ALL native=3 raster=3' }
    foreach ($marker in $requiredMarkers) {
        if ($log -notmatch [regex]::Escape($marker)) { throw "Missing recovery marker: $marker" }
    }
    if ($ExplicitChairman -and $log -notmatch 'RECOVERY_CHAIRMAN new_authority=true explicit_next=4 stale_replay=false') {
        throw 'Recovered Chairman did not continue explicit navigation'
    }
    Write-Output "MULTI_AGENT_RECOVERY OK profile=$controllerProfile agents=2 mixed=native_raster restart=same_profile target=3 ooxml_generation=same explicit_chairman=$ExplicitChairman"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item -LiteralPath $signal, $ack, $chairmanReady, $chairmanDone -Force -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_SIGNAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_ACK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SHARED_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_DEFER_PHYSICAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_KEEP_AUTHORITY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_READY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_DONE -ErrorAction SilentlyContinue
}
