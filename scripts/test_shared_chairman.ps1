param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16134,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150,
    [switch]$DeferPhysical
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive desktop required' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class SharedChairmanWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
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
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = "shared134-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
$agentProfiles = @("$controllerProfile-lab-agent-01", "$controllerProfile-lab-agent-02")
$ready = Join-Path $env:TEMP "presentator-shared-chairman-ready-$PID.txt"
$done = Join-Path $env:TEMP "presentator-shared-chairman-done-$PID.txt"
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
        if ($null -ne $controller -and $controller.HasExited) { throw "Controller exited before condition: $message" }
        Start-Sleep -Milliseconds 200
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
$env:PRESENTATOR_PROBE_SHARED_CHAIRMAN = '1'
$env:PRESENTATOR_PROBE_CHAIRMAN_READY = $ready
$env:PRESENTATOR_PROBE_CHAIRMAN_DONE = $done
if ($DeferPhysical) { $env:PRESENTATOR_PROBE_DEFER_PHYSICAL = '1' }
$env:PRESENTATOR_PROBE_HOLD_MS = '300'
try {
    $prepare = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--ui', 'legacy', '--profile', $controllerProfile,
        '--lab', '--lab-agents', '2', '--lab-port', "$Port"
    ) -PassThru
    Wait-Until {
        $log = Read-Log $controllerLog
        ([regex]::Matches($log, 'AGENT_ONLINE')).Count -ge 2 -and
            ([regex]::Matches($log, 'FLEET_LAB_SPAWN')).Count -ge 2
    } $TimeoutSeconds 'Lab preparation did not register two Agents'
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
    $physicalInputs = if ($DeferPhysical) { @() } else { @(1, 2) }
    foreach ($inputNumber in $physicalInputs) {
        Wait-Until {
            (Test-Path -LiteralPath $ready -PathType Leaf) -and
                (Get-Content -LiteralPath $ready -Raw -Encoding ASCII).Trim() -eq "next=$inputNumber"
        } $TimeoutSeconds "Chairman input $inputNumber was not requested by the probe"
        $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') {
            $agentProfiles[0]
        } else {
            $agentProfiles[1]
        }
        $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
        $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
        Write-Output "SHARED_CHAIRMAN_NATIVE_LOG chars=$($nativeLog.Length) pid_matches=$($pidMatches.Count)"
        if ($pidMatches.Count -eq 0) { throw 'Native PowerPoint PID is missing from the Agent log' }
        $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
        $hwnd = [SharedChairmanWindow]::FindSlideShow($pptPid)
        if ($hwnd -eq [IntPtr]::Zero) { throw "Native PowerPoint screenClass was not found for PID $pptPid" }
        [SharedChairmanWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
        [SharedChairmanWindow]::BringWindowToTop($hwnd) | Out-Null
        [SharedChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
        [SharedChairmanWindow]::SetActiveWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 350
        [SharedChairmanWindow]::SetCursorPos(940, 520) | Out-Null
        Start-Sleep -Milliseconds 60
        [SharedChairmanWindow]::SetCursorPos(960, 540) | Out-Null
        [SharedChairmanWindow]::keybd_event(0x27, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [SharedChairmanWindow]::keybd_event(0x27, 0, 2, [UIntPtr]::Zero)
        Set-Content -LiteralPath $done -Value "$inputNumber" -Encoding ASCII
        Write-Output "SHARED_CHAIRMAN_INPUT input=$inputNumber pid=$pptPid hwnd=$hwnd foreground=$([SharedChairmanWindow]::GetForegroundWindow()) action=vk_right"
    }
    if (-not $controller.WaitForExit($TimeoutSeconds * 1000)) {
        throw "Shared Chairman probe timeout. Log: $controllerLog"
    }
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'SHARED_CHAIRMAN|CHAIRMAN_NAV|OOXML_CHAIRMAN|OOXML_NAV_(INTENT|OUTCOME)'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Shared Chairman probe failed with exit code $($controller.ExitCode)"
    }
    $syncCount = [regex]::Matches($log, 'OOXML_CHAIRMAN_SYNC ').Count
    if (-not $DeferPhysical -and $syncCount -ne 2) { throw "Expected two OOXML Chairman corrections, got $syncCount" }
    Write-Output "SHARED_CHAIRMAN_LAB OK profile=$controllerProfile agents=2 physical_inputs=$($physicalInputs.Count) physical_deferred=$DeferPhysical ooxml_corrections=$syncCount"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SHARED_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_READY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_DONE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_DEFER_PHYSICAL -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $ready -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $done -Force -ErrorAction SilentlyContinue
}
