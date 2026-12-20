param(
    [Parameter(Mandatory = $true)][string]$File,
    [Parameter(Mandatory = $true)][string]$Prefix,
    [string]$ExePath = '',
    [string]$OutDir = '',
    [string[]]$TriggerText = @('TRIGGER A', 'TRIGGER B'),
    [int]$Stages = 0,
    [int[]]$NextTargets = @(),
    [switch]$Previous,
    [switch]$AfterReturn,
    [switch]$CheckDedup,
    [switch]$Visibility
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
if ($Stages -le 0) { $Stages = $TriggerText.Count }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class TriggerInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
'@
$profile = New-TestProfileName ('trigger-' + $Prefix + '-' + (Get-Date -Format 'HHmmss') + '-' + $PID)
$outDir = if ($OutDir) { $OutDir } else { Join-Path $root 'target\test-results\pptx-triggers' }
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$stdout = Join-Path $outDir ($Prefix + '.out.log')
$stderr = Join-Path $outDir ($Prefix + '.err.log')
$process = $null
$lastTargetLine = -1
function Wait-Marker([string]$Marker) {
    $deadline = (Get-Date).AddSeconds(60)
    while ((Get-Date) -lt $deadline) {
        if ($process.HasExited) { throw "Trigger probe exited before ${Marker}: $($process.ExitCode)" }
        if ((Test-Path -LiteralPath $stdout) -and (Select-String -LiteralPath $stdout -SimpleMatch $Marker -Quiet)) { return }
        Start-Sleep -Milliseconds 80
    }
    throw "Marker timeout: $Marker"
}
function Find-CurrentTrigger([string]$Text) {
    if (-not (Test-Path -LiteralPath $stdout)) { throw 'Trigger stdout is unavailable' }
    $lines = Get-Content -LiteralPath $stdout
    for ($index = $lines.Count - 1; $index -gt $lastTargetLine; $index -= 1) {
        $marker = 'EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGET '
        $position = $lines[$index].IndexOf($marker)
        if ($position -lt 0) { continue }
        $region = $lines[$index].Substring($position + $marker.Length) | ConvertFrom-Json
        if (($region.action -eq 'trigger' -or $region.action -eq 'trigger_hidden') -and $region.text -eq $Text) {
            $script:lastTargetLine = $index
            return $region
        }
    }
    throw "No current DOM rect for '$Text' after previous stage"
}
function Save-Stage([int]$Stage) {
    $rect = [TriggerInput+RECT]::new()
    if (-not [TriggerInput]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'Controller GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save((Join-Path $outDir ($Prefix + '-stage-' + $Stage + '.png')), [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
try {
    $env:PRESENTATOR_PROBE_FILE = $File
    $env:PRESENTATOR_PROBE_TRIGGER = '1'
    $env:PRESENTATOR_PROBE_TRIGGER_STAGES = [string]$Stages
    $env:PRESENTATOR_PROBE_HOLD_MS = '500'
    if ($NextTargets.Count -gt 0) { $env:PRESENTATOR_PROBE_TRIGGER_NEXT = $NextTargets -join ',' }
    if ($Previous) { $env:PRESENTATOR_PROBE_TRIGGER_PREVIOUS = '1' }
    if ($AfterReturn) { $env:PRESENTATOR_PROBE_TRIGGER_AFTER_RETURN = '1' }
    if ($CheckDedup) { $env:PRESENTATOR_PROBE_TRIGGER_DEDUP = '1' }
    if ($Visibility) { $env:PRESENTATOR_PROBE_TRIGGER_VISIBILITY = '1' }
    $process = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'controller', '--profile', $profile, '--embedded-player-probe') -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    if ($Visibility) { $Stages = 3 }
    for ($stage = 1; $stage -le $Stages; $stage += 1) {
        $stageKey = if ($Visibility) { @('hidden', 'visible', 'covered')[$stage - 1] } else { [string]$stage }
        Wait-Marker "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=$stageKey"
        $process.Refresh()
        if ($process.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable' }
        [TriggerInput]::ShowWindowAsync($process.MainWindowHandle, 9) | Out-Null
        [TriggerInput]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
        Start-Sleep -Milliseconds 200
        if ([TriggerInput]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'Controller foreground was not confirmed' }
        $rect = [TriggerInput+RECT]::new()
        if (-not [TriggerInput]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'Controller GetWindowRect failed' }
        $text = if ($Visibility) { @('INITIALLY HIDDEN', 'INITIALLY HIDDEN', 'COVERED TRIGGER')[$stage - 1] } else { $TriggerText[[math]::Min($stage - 1, $TriggerText.Count - 1)] }
        $target = Find-CurrentTrigger $text
        $x = [int]$target.x
        $y = [int]$target.y
        if ($x -le $rect.Left -or $x -ge $rect.Right -or $y -le $rect.Top -or $y -ge $rect.Bottom) {
            throw "Current trigger rect is outside the visible window: $x,$y"
        }
        $dpi = [TriggerInput]::GetDpiForWindow($process.MainWindowHandle)
        if (-not [TriggerInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos failed' }
        Start-Sleep -Milliseconds 80
        [TriggerInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [TriggerInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        Write-Output "TRIGGER_PHYSICAL_INPUT stage=$stage text=$text shape=$($target.shape_id) target=$($target.target) x=$x y=$y dpi=$dpi method=current_dom_rect_tauri_physical"
        if ($Visibility -and $stage -ne 2) {
            Wait-Marker "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_BLOCKED stage=$stageKey"
        } else {
            $observedStage = if ($Visibility) { 'visible' } else { [string]$stage }
            Wait-Marker "EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_OBSERVED stage=$observedStage"
        }
        Save-Stage $stage
    }
    if ($AfterReturn) {
        Wait-Marker 'EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_INPUT_READY stage=return'
        $process.Refresh()
        [TriggerInput]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
        Start-Sleep -Milliseconds 150
        if ([TriggerInput]::GetForegroundWindow() -ne $process.MainWindowHandle) { throw 'Controller foreground was not confirmed after return' }
        $target = Find-CurrentTrigger $TriggerText[0]
        $x = [int]$target.x
        $y = [int]$target.y
        if (-not [TriggerInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos after return failed' }
        Start-Sleep -Milliseconds 80
        [TriggerInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [TriggerInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        Write-Output "TRIGGER_PHYSICAL_INPUT stage=return text=$($TriggerText[0]) shape=$($target.shape_id) target=$($target.target) x=$x y=$y method=current_dom_rect_tauri_physical"
        Wait-Marker 'EMBEDDED_PLAYER_PROBE OOXML_TRIGGER_OBSERVED stage=return'
    }
    Wait-Marker 'EMBEDDED_PLAYER_PROBE OK'
    if (-not $process.WaitForExit(20000)) { throw 'Trigger probe did not close' }
    $process.WaitForExit()
    $process.Refresh()
    if ($null -ne $process.ExitCode -and $process.ExitCode -ne 0) { throw "Trigger probe exit code $($process.ExitCode)" }
    Write-Output "TRIGGER_GUI_OK stages=$Stages profile=$Prefix"
} finally {
    foreach ($name in @('PRESENTATOR_PROBE_FILE', 'PRESENTATOR_PROBE_TRIGGER', 'PRESENTATOR_PROBE_TRIGGER_STAGES', 'PRESENTATOR_PROBE_HOLD_MS', 'PRESENTATOR_PROBE_TRIGGER_NEXT', 'PRESENTATOR_PROBE_TRIGGER_PREVIOUS', 'PRESENTATOR_PROBE_TRIGGER_AFTER_RETURN', 'PRESENTATOR_PROBE_TRIGGER_DEDUP', 'PRESENTATOR_PROBE_TRIGGER_VISIBILITY')) {
        Remove-Item ("Env:" + $name) -ErrorAction SilentlyContinue
    }
    if ($null -ne $process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(15000)) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
}
