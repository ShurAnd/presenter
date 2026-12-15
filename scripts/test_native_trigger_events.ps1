param(
    [Parameter(Mandatory = $true)][string]$File,
    [Parameter(Mandatory = $true)][string]$CoordinatesFile,
    [string]$OutFile = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$File = (Resolve-Path -LiteralPath $File).Path
$CoordinatesFile = (Resolve-Path -LiteralPath $CoordinatesFile).Path
$coordinates = Get-Content -LiteralPath $CoordinatesFile -Raw -Encoding UTF8 | ConvertFrom-Json
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant() -ne [string]$coordinates.sha256) { throw 'PPTX SHA mismatch' }
if (-not $OutFile) { $OutFile = Join-Path $root 'target\package1421-evidence\events\result.json' }
$outDir = Split-Path -Parent $OutFile
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'Interactive desktop required' }
if (Get-Process POWERPNT -ErrorAction SilentlyContinue) { throw 'Close all PowerPoint presentations before this diagnostic' }
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName Microsoft.Office.Interop.PowerPoint
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativeTriggerEventsInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, System.Text.StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var text = new System.Text.StringBuilder(64); GetClassNameW(hwnd, text, 64);
            if (pid == wanted && IsWindowVisible(hwnd) && text.ToString() == "screenClass") { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public struct RECT { public int Left, Top, Right, Bottom; }
    public struct POINT { public int X, Y; }
}
'@
$records = [System.Collections.Concurrent.ConcurrentQueue[string]]::new()
$states = [System.Collections.Concurrent.ConcurrentQueue[string]]::new()
$handlers = @()
$app = $null
$pres = $null
$show = $null
$view = $null
$slide = $null
$ownedPid = [uint32]0
$buttonA = $coordinates.slides[0].buttons[0]
$buttonB = $coordinates.slides[0].buttons[1]
function Wait-ComEvents([int]$Milliseconds) {
    $deadline = (Get-Date).AddMilliseconds($Milliseconds)
    while ((Get-Date) -lt $deadline) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 20
    }
}
function Add-State([string]$Action) {
    Wait-ComEvents 600
    $geometry = Get-Geometry
    $pointA = Get-Point $geometry $buttonA.target.sample.normalized
    $pointB = Get-Point $geometry $buttonB.target.sample.normalized
    $state = [ordered]@{
        action = $Action
        slide = $view.CurrentShowPosition
        click = $view.GetClickIndex()
        click_count = $view.GetClickCount()
        target_a = Read-Pixel $pointA.X $pointA.Y
        target_b = Read-Pixel $pointB.X $pointB.Y
        timestamp_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    }
    $states.Enqueue(($state | ConvertTo-Json -Compress))
}
function Read-Pixel([int]$x, [int]$y) {
    $bitmap = [System.Drawing.Bitmap]::new(1, 1)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($x, $y, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        return $bitmap.GetPixel(0, 0).Name
    } finally {
        $bitmap.Dispose()
    }
}
function Get-Geometry {
    $hwnd = [NativeTriggerEventsInput]::FindSlideShow($ownedPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw "Managed screenClass was not found for owned PID $ownedPid" }
    $rect = [NativeTriggerEventsInput+RECT]::new()
    if (-not [NativeTriggerEventsInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $zoom = [double]$view.Zoom / 100.0
    $scaleX = ($rect.Right - $rect.Left) / [double]$show.Width
    $scaleY = ($rect.Bottom - $rect.Top) / [double]$show.Height
    return [pscustomobject]@{
        left = $rect.Left + ([double]$show.Width - [double]$pres.PageSetup.SlideWidth * $zoom) / 2.0 * $scaleX
        top = $rect.Top + ([double]$show.Height - [double]$pres.PageSetup.SlideHeight * $zoom) / 2.0 * $scaleY
        width = [double]$pres.PageSetup.SlideWidth * $zoom * $scaleX
        height = [double]$pres.PageSetup.SlideHeight * $zoom * $scaleY
        hwnd = $hwnd
    }
}
function Get-Point($Geometry, $Normalized) {
    return [pscustomobject]@{
        X = [int][Math]::Round($Geometry.left + [double]$Normalized[0] * $Geometry.width)
        Y = [int][Math]::Round($Geometry.top + [double]$Normalized[1] * $Geometry.height)
    }
}
function Enter-ShowForeground([IntPtr]$hwnd) {
    [NativeTriggerEventsInput]::ShowWindowAsync($hwnd, 9) | Out-Null
    [NativeTriggerEventsInput]::BringWindowToTop($hwnd) | Out-Null
    foreach ($attempt in 1..10) {
        [NativeTriggerEventsInput]::SetForegroundWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 100
        if ([NativeTriggerEventsInput]::GetForegroundWindow() -eq $hwnd) { return }
    }
    throw "Slideshow is not foreground: managed=$hwnd actual=$([NativeTriggerEventsInput]::GetForegroundWindow())"
}
function Invoke-Trigger($Button, [string]$Action) {
    $geometry = Get-Geometry
    $point = Get-Point $geometry $Button.center.normalized
    Enter-ShowForeground $geometry.hwnd
    [NativeTriggerEventsInput]::SetCursorPos($point.X, $point.Y) | Out-Null
    Start-Sleep -Milliseconds 100
    [NativeTriggerEventsInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [NativeTriggerEventsInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Add-State $Action
}
try {
    $app = [Microsoft.Office.Interop.PowerPoint.ApplicationClass]::new()
    $app.Visible = -1
    [NativeTriggerEventsInput]::GetWindowThreadProcessId([IntPtr]([int64]$app.HWND), [ref]$ownedPid) | Out-Null
    $nextClick = {
        param($window, $effect)
        $slideNumber = $null
        $click = $null
        try { $slideNumber = $window.View.CurrentShowPosition } catch {}
        try { $click = $window.View.GetClickIndex() } catch {}
        $record = [ordered]@{
            event = 'SlideShowNextClick'
            slide = $slideNumber
            click = $click
            effect_id = $null
            effect_name = $null
            target_shape_id = $null
            trigger_shape_id = $null
            trigger_type = $null
            error = ''
        }
        if ($null -eq $effect) {
            $record.error = 'effect_null'
        } else {
            try { $record.effect_id = $effect.Id } catch { $record.error = $_.Exception.Message }
            try { $record.effect_name = $effect.DisplayName } catch {}
            try { $record.target_shape_id = $effect.Shape.Id } catch {}
            try { $record.trigger_shape_id = $effect.Timing.TriggerShape.Id } catch { $record.error = $_.Exception.Message }
            try { $record.trigger_type = [int]$effect.Timing.TriggerType } catch {}
        }
        $records.Enqueue(($record | ConvertTo-Json -Compress))
    }.GetNewClosure()
    $nextBuild = {
        param($window)
        $record = [ordered]@{ event = 'SlideShowNextBuild'; slide = $null; click = $null }
        try { $record.slide = $window.View.CurrentShowPosition } catch {}
        try { $record.click = $window.View.GetClickIndex() } catch {}
        $records.Enqueue(($record | ConvertTo-Json -Compress))
    }.GetNewClosure()
    $onNext = {
        param($window)
        $record = [ordered]@{ event = 'SlideShowOnNext'; slide = $null; click = $null }
        try { $record.slide = $window.View.CurrentShowPosition } catch {}
        try { $record.click = $window.View.GetClickIndex() } catch {}
        $records.Enqueue(($record | ConvertTo-Json -Compress))
    }.GetNewClosure()
    $clickHandler = [Microsoft.Office.Interop.PowerPoint.EApplication_SlideShowNextClickEventHandler]$nextClick
    $buildHandler = [Microsoft.Office.Interop.PowerPoint.EApplication_SlideShowNextBuildEventHandler]$nextBuild
    $onNextHandler = [Microsoft.Office.Interop.PowerPoint.EApplication_SlideShowOnNextEventHandler]$onNext
    $handlers = @($clickHandler, $buildHandler, $onNextHandler)
    $app.add_SlideShowNextClick($clickHandler)
    $app.add_SlideShowNextBuild($buildHandler)
    $app.add_SlideShowOnNext($onNextHandler)
    $pres = $app.Presentations.Open($File, 0, 0, 0)
    $slide = $pres.Slides.Item(1)
    $show = $pres.SlideShowSettings.Run()
    $view = $show.View
    $view.PointerType = 4
    Add-State 'open'
    Invoke-Trigger $buttonA 'trigger-a'
    Invoke-Trigger $buttonB 'trigger-b'
    Invoke-Trigger $buttonA 'trigger-a-repeat'
    $view.Next()
    Add-State 'ordinary-next'
    Wait-ComEvents 500
    [pscustomobject]@{
        outcome = if ($records.Count -gt 0) { 'PASS' } else { 'LIMITED' }
        file = $File
        sha256 = $coordinates.sha256
        states = @($states.ToArray() | ForEach-Object { $_ | ConvertFrom-Json })
        events = @($records.ToArray() | ForEach-Object { $_ | ConvertFrom-Json })
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $OutFile -Encoding UTF8
    $eventOutcome = if ($records.Count -gt 0) { 'OK' } else { 'LIMITED' }
    Write-Output "NATIVE_TRIGGER_EVENTS $eventOutcome events=$($records.Count) states=$($states.Count) out=$OutFile"
} catch {
    [pscustomobject]@{
        outcome = 'FAIL'
        error = $_.Exception.Message
        states = @($states.ToArray() | ForEach-Object { $_ | ConvertFrom-Json })
        events = @($records.ToArray() | ForEach-Object { $_ | ConvertFrom-Json })
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $OutFile -Encoding UTF8
    Write-Output "NATIVE_TRIGGER_EVENTS FAIL error=$($_.Exception.Message)"
    exit 2
} finally {
    if ($null -ne $app -and $handlers.Count -eq 3) {
        try { $app.remove_SlideShowNextClick($handlers[0]) } catch {}
        try { $app.remove_SlideShowNextBuild($handlers[1]) } catch {}
        try { $app.remove_SlideShowOnNext($handlers[2]) } catch {}
    }
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $app) { try { $app.Quit() } catch {} }
    foreach ($object in @($view, $show, $slide, $pres, $app)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    if ($ownedPid -ne 0 -and (Get-Process -Id $ownedPid -ErrorAction SilentlyContinue)) {
        Stop-Process -Id $ownedPid -Force -ErrorAction SilentlyContinue
    }
}
