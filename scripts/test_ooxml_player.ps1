param(
    [Parameter(Mandatory = $true)][string]$File,
    [Parameter(Mandatory = $true)][string]$Prefix,
    [string]$ExePath = '',
    [string]$SecondFile = '',
    [string]$Animation = '',
    [switch]$Reload,
    [switch]$Group,
    [switch]$RoleSwitch,
    [switch]$ExternalLink
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\release\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class OoxmlProbeWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int count);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public struct RECT { public int Left, Top, Right, Bottom; }
    public static string[] VisibleTopLevel(uint wanted) {
        var result = new List<string>();
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            if (pid == wanted && IsWindowVisible(hwnd)) {
                var title = new StringBuilder(256); GetWindowText(hwnd, title, 256);
                var cls = new StringBuilder(128); GetClassName(hwnd, cls, 128);
                result.Add(cls + ":" + title);
            }
            return true;
        }, IntPtr.Zero);
        return result.ToArray();
    }
}
'@
$profile = New-TestProfileName ('ooxml-player-' + $Prefix + '-' + (Get-Date -Format 'HHmmss') + '-' + $PID)
$outDir = Join-Path $root 'review_packages\Presentator_package12_evidence'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$stdout = Join-Path $outDir ($Prefix + '.out.log')
$stderr = Join-Path $outDir ($Prefix + '.err.log')
$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_HOLD_MS = '2500'
$env:PRESENTATOR_PROBE_STEP_HOLD_MS = '1200'
if ($SecondFile) { $env:PRESENTATOR_PROBE_SECOND_FILE = (Resolve-Path -LiteralPath $SecondFile).Path }
if ($Animation) { $env:PRESENTATOR_PROBE_ANIMATION = $Animation }
if ($Reload) { $env:PRESENTATOR_PROBE_RELOAD = '1' }
if ($Group) { $env:PRESENTATOR_PROBE_GROUP = '1' }
if ($RoleSwitch) { $env:PRESENTATOR_PROBE_ROLE_SWITCH = '1' }
if ($ExternalLink) { $env:PRESENTATOR_PROBE_EXTERNAL_LINK = '1' }
$process = $null
function Wait-Marker([string]$marker) {
    $deadline = (Get-Date).AddSeconds(100)
    while ((Get-Date) -lt $deadline) {
        if ($process.HasExited) { throw "OOXML probe exited before ${marker}: $($process.ExitCode)" }
        if ((Test-Path -LiteralPath $stdout) -and (Select-String -LiteralPath $stdout -SimpleMatch $marker -Quiet)) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Marker timeout: $marker"
}
function Focus-Main {
    $process.Refresh()
    if ($process.MainWindowHandle -eq 0) { throw 'Main window is unavailable' }
    [OoxmlProbeWindow]::ShowWindowAsync($process.MainWindowHandle, 9) | Out-Null
    [OoxmlProbeWindow]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
    Start-Sleep -Milliseconds 150
}
function Save-Main([string]$path) {
    Focus-Main
    $rect = [OoxmlProbeWindow+RECT]::new()
    if (-not [OoxmlProbeWindow]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    [OoxmlProbeWindow]::SetWindowPos($process.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x0013) | Out-Null
    Start-Sleep -Milliseconds 250
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    [OoxmlProbeWindow]::SetWindowPos($process.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x0013) | Out-Null
}
function Measure-Tree([int]$seconds) {
    $all = Get-CimInstance Win32_Process
    $ids = @($process.Id)
    for ($i = 0; $i -lt 8; $i++) {
        $all = Get-CimInstance Win32_Process
        $ids += @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId)
    }
    $all | Where-Object { $ids -contains $_.ProcessId } | Select-Object ProcessId, ParentProcessId, Name, WorkingSet64 |
        ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $outDir ($Prefix + '.processes.json')) -Encoding UTF8
    $procs = @(Get-Process | Where-Object { $ids -contains $_.Id })
    $ram = ($procs | Measure-Object WorkingSet64 -Sum).Sum
    $cpu0 = ($procs | Measure-Object CPU -Sum).Sum
    Start-Sleep -Seconds $seconds
    $procs = @(Get-Process | Where-Object { $ids -contains $_.Id })
    $cpu1 = ($procs | Measure-Object CPU -Sum).Sum
    return [pscustomobject]@{
        Processes = $procs.Count
        RamMiB = [math]::Round($ram / 1MB, 1)
        CpuPercentCore = [math]::Round((($cpu1 - $cpu0) / $seconds) * 100, 2)
    }
}
try {
    $process = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'controller', '--profile', $profile, '--embedded-player-probe') -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    Wait-Marker 'EMBEDDED_PLAYER_PROBE READY'
    $top = @([OoxmlProbeWindow]::VisibleTopLevel([uint32]$process.Id))
    Save-Main (Join-Path $root "docs\screenshots\$Prefix.png")
    $metric = Measure-Tree 2
    if ($Animation) {
        Wait-Marker 'EMBEDDED_PLAYER_PROBE OOXML_NEXT'
        Save-Main (Join-Path $root "docs\screenshots\$Prefix-animation.png")
    }
    if ($SecondFile) {
        Wait-Marker 'EMBEDDED_PLAYER_PROBE SECOND_ACTIVE'
        Save-Main (Join-Path $root "docs\screenshots\$Prefix-second-active.png")
    }
    Wait-Marker 'EMBEDDED_PLAYER_PROBE OOXML_NAV'
    Save-Main (Join-Path $root "docs\screenshots\$Prefix-goto.png")
    Wait-Marker 'EMBEDDED_PLAYER_PROBE OK'
    if (-not $process.WaitForExit(20000)) { throw 'OOXML probe did not close' }
    $process.WaitForExit()
    $exitCode = $process.ExitCode
    if ($null -ne $exitCode -and $exitCode -ne 0) { throw "OOXML probe exit code $exitCode" }
    Write-Output "OOXML_GUI_OK prefix=$Prefix ram_mib=$($metric.RamMiB) cpu_percent_core=$($metric.CpuPercentCore) processes=$($metric.Processes) profile=$profile"
    Write-Output "TOP_LEVEL_WINDOWS $($top -join ' | ')"
} finally {
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SECOND_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RELOAD -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_GROUP -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ROLE_SWITCH -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_EXTERNAL_LINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_STEP_HOLD_MS -ErrorAction SilentlyContinue
    if ($null -ne $process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(15000)) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
}
