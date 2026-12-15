param(
    [string]$File = '',
    [string]$OutFile = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'prototypes\ooxml-controller\fixtures\triggers-basic.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $OutFile) {
    $OutDir = Join-Path $root 'review_packages\Presentator_package142_evidence'
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    $OutFile = Join-Path $OutDir 'native-trigger-behavior.json'
} else {
    $OutDir = Split-Path -Parent $OutFile
}
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativeTriggerInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, System.Text.StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var text = new System.Text.StringBuilder(64); GetClassNameW(hwnd, text, 64);
            if (pid == wanted && text.ToString() == "screenClass") { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public struct RECT { public int Left, Top, Right, Bottom; }
}
'@
$ppt = $null
$pres = $null
$show = $null
$view = $null
$records = @()
function Get-NativeHwnd {
    $hwnd = [IntPtr]([int64]$show.HWND)
    $rect = [NativeTriggerInput+RECT]::new()
    if ($hwnd -ne [IntPtr]::Zero -and [NativeTriggerInput]::GetWindowRect($hwnd, [ref]$rect)) { return $hwnd }
    $pptPid = 0
    [NativeTriggerInput]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$pptPid) | Out-Null
    $hwnd = [NativeTriggerInput]::FindSlideShow($pptPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Native PowerPoint screenClass was not found' }
    return $hwnd
}
function Save-Show([string]$Name) {
    $rect = [NativeTriggerInput+RECT]::new()
    $hwnd = Get-NativeHwnd
    if (-not [NativeTriggerInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $path = Join-Path $OutDir ($Name + '.png')
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    return $path
}
function Read-State([string]$Action) {
    Start-Sleep -Milliseconds 500
    $target = $view.Slide.Shapes.Item('TargetA')
    $script:records += [pscustomobject]@{
        Action = $Action
        Slide = $view.CurrentShowPosition
        ClickIndex = $view.GetClickIndex()
        ClickCount = $view.GetClickCount()
        TargetVisible = $target.Visible
        TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    }
}
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    $pres = $ppt.Presentations.Open($File, 0, 0, 0)
    $slide = $pres.Slides.Item(1)
    $interactive = $slide.TimeLine.InteractiveSequences
    if ($interactive.Count -lt 1) { throw 'InteractiveSequences is empty' }
    $effect = $interactive.Item(1).Item(1)
    if ($effect.Timing.TriggerShape.Id -ne $slide.Shapes.Item('TriggerA').Id) { throw 'TriggerShape identity mismatch' }
    $show = $pres.SlideShowSettings.Run()
    $view = $show.View
    $deadline = (Get-Date).AddSeconds(10)
    while ($view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    if ($view.CurrentShowPosition -ne 1) { throw 'Native show did not start at slide 1' }
    $view | Get-Member | Out-String | Write-Output
    $show | Get-Member | Out-String | Write-Output
    Read-State 'open'
    $before = Save-Show 'native-trigger-before'
    $button = $slide.Shapes.Item('TriggerA')
    $rect = [NativeTriggerInput+RECT]::new()
    $hwnd = Get-NativeHwnd
    [NativeTriggerInput]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 250
    if ([NativeTriggerInput]::GetForegroundWindow() -ne $hwnd) { throw 'Native slideshow is not foreground' }
    if (-not [NativeTriggerInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $zoom = [double]$view.Zoom / 100.0
    $offsetX = ([double]$show.Width - [double]$pres.PageSetup.SlideWidth * $zoom) / 2.0
    $offsetY = ([double]$show.Height - [double]$pres.PageSetup.SlideHeight * $zoom) / 2.0
    $physicalPerPointX = ($rect.Right - $rect.Left) / [double]$show.Width
    $physicalPerPointY = ($rect.Bottom - $rect.Top) / [double]$show.Height
    $x = $rect.Left + [int](($offsetX + ($button.Left + $button.Width / 2.0) * $zoom) * $physicalPerPointX)
    $y = $rect.Top + [int](($offsetY + ($button.Top + $button.Height / 2.0) * $zoom) * $physicalPerPointY)
    if (-not [NativeTriggerInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos failed' }
    Start-Sleep -Milliseconds 100
    [NativeTriggerInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [NativeTriggerInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Read-State 'trigger-a'
    $after = Save-Show 'native-trigger-after'
    if ($view.CurrentShowPosition -ne 1) { throw 'Trigger changed the slide' }
    if ($view.GetClickIndex() -ne $records[0].ClickIndex) { throw 'Trigger changed the main ClickIndex' }
    if ($before -eq $after) { throw 'Screenshot paths unexpectedly match' }
    $records | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $OutFile -Encoding UTF8
    Write-Output "NATIVE_TRIGGER_BEHAVIOR OK slide=1 click=$($view.GetClickIndex()) zoom=$($view.Zoom) x=$x y=$y before=$before after=$after"
} finally {
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $ppt) { try { $ppt.Quit() } catch {} }
    foreach ($object in @($view, $show, $pres, $ppt)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
}
