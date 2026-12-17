param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16133,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150,
    [switch]$ExplicitChairman,
    [switch]$Hyperlink,
    [switch]$Pse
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
$modeList = @($(if ($Pse) { 'pse' } else { 'native' }), 'raster')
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

if ($Hyperlink) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class RecoveryHyperlinkInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
}
'@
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
$env:PRESENTATOR_PROBE_AUTO_GROUP = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '200'
$env:PRESENTATOR_PROBE_RECOVERY_SIGNAL = $signal
$env:PRESENTATOR_PROBE_RECOVERY_ACK = $ack
$recoveryTarget = if ($Hyperlink) { 5 } else { 3 }
$env:PRESENTATOR_PROBE_RECOVERY_TARGET = [string]$recoveryTarget
if ($Hyperlink) {
    $env:PRESENTATOR_PROBE_HYPERLINK = '1'
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGETS = '3'
}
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
    for ($index = 0; $index -lt $agentProfiles.Count; $index += 1) {
        $profile = $agentProfiles[$index]
        $env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE = $modeList[$index]
        $agent = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'agent', '--profile', $profile, '--auto-connect', '--lab'
        ) -PassThru
        $processes += $agent
    }
    Remove-Item Env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE -ErrorAction SilentlyContinue
    if ($Hyperlink) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_INPUT_READY stage=1' } $TimeoutSeconds 'Recovery hyperlink input was not ready'
        $controller.Refresh()
        [RecoveryHyperlinkInput]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [RecoveryHyperlinkInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        foreach ($focusAttempt in 1..10) {
            [RecoveryHyperlinkInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 150
            if ([RecoveryHyperlinkInput]::GetForegroundWindow() -eq $controller.MainWindowHandle) { break }
            if ($focusAttempt -eq 10) { throw 'Controller foreground HWND was not confirmed for recovery hyperlink' }
        }
        $target = $null
        foreach ($match in [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.matched -eq $true -and $region.text -eq 'GO TO SLIDE 3') { $target = $region; break }
        }
        if ($null -eq $target) { throw 'Recovery Operator hyperlink target is missing' }
        [RecoveryHyperlinkInput]::SetCursorPos([int]$target.x, [int]$target.y) | Out-Null
        [RecoveryHyperlinkInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        [RecoveryHyperlinkInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        [RecoveryHyperlinkInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [RecoveryHyperlinkInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        [RecoveryHyperlinkInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_GROUP_OBSERVED stage=1 target=3' } $TimeoutSeconds 'Native+Raster did not observe recovery hyperlink target'
        Write-Output 'RECOVERY_HYPERLINK real_input=true source_link_replay=false initial_target=3 recovery_target=5'
    }
    Wait-Until {
        $readyPattern = if ($ExplicitChairman) { 'SHARED_CHAIRMAN RECOVERY_AUTHORITY_KEPT' } else { 'EMBEDDED_PLAYER_PROBE READY' }
        (Read-Log $controllerLog) -match $readyPattern
    } $TimeoutSeconds 'Mixed Native+Raster show and requested Chairman authority did not become ready'

    $nativeIndex = if ($Pse) { 0 } elseif ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') { 0 } else { 1 }
    $controllerLogText = Read-Log $controllerLog
    $wantedMode = if ($Pse) { 'Pse' } else { 'Native' }
    $nativeMatch = [regex]::Match($controllerLogText, "AGENT_ENGINE agent=(\S+) selected=Some\($wantedMode\)")
    if (-not $nativeMatch.Success) { throw "Controlled AgentId marker is missing for $wantedMode" }
    $nativeId = $nativeMatch.Groups[1].Value
    Close-Owned $processes[$nativeIndex]
    Wait-Until {
        (Read-Log $controllerLog) -match "AGENT_OFFLINE id=$([regex]::Escape($nativeId))"
    } 30 'Controller did not observe Native Agent offline'
    Set-Content -LiteralPath $signal -Value 'stopped' -Encoding ASCII
    Wait-Until { Test-Path -LiteralPath $ack -PathType Leaf } 30 'Probe did not apply target while Agent was offline'

    $env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE = $modeList[$nativeIndex]
    $restarted = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'agent', '--profile', $agentProfiles[$nativeIndex], '--auto-connect', '--lab'
    ) -PassThru
    Remove-Item Env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE -ErrorAction SilentlyContinue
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
    $requiredMarkers = @("RECOVERY_TARGET slide=$recoveryTarget", "RESTORE_DEVICE slide=$recoveryTarget")
    if (-not $ExplicitChairman) { $requiredMarkers += "RESTORE_ALL native=$recoveryTarget raster=$recoveryTarget" }
    foreach ($marker in $requiredMarkers) {
        if ($log -notmatch [regex]::Escape($marker)) { throw "Missing recovery marker: $marker" }
    }
    if ($ExplicitChairman -and $log -notmatch 'RECOVERY_CHAIRMAN new_authority=true explicit_next=4 stale_replay=false') {
        throw 'Recovered Chairman did not continue explicit navigation'
    }
    Write-Output "MULTI_AGENT_RECOVERY OK profile=$controllerProfile agents=2 mixed=$($modeList -join '_') restart=same_profile target=$recoveryTarget ooxml_generation=same explicit_chairman=$ExplicitChairman hyperlink=$Hyperlink source_link_replay=false"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item -LiteralPath $signal, $ack, $chairmanReady, $chairmanDone -Force -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_AUTO_GROUP -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_SIGNAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_ACK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_TARGET -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SHARED_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_DEFER_PHYSICAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_KEEP_AUTHORITY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RECOVERY_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_READY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_DONE -ErrorAction SilentlyContinue
}
