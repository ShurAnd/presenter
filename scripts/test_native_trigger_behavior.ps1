param(
    [string]$File = '',
    [string]$CoordinatesFile = '',
    [string]$OutFile = '',
    [switch]$HostCompatibility,
    [switch]$HiddenPointer
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'review_packages\package1421_input\Presentator_1421_Trigger_Test.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $CoordinatesFile) {
    $CoordinatesFile = Join-Path (Split-Path -Parent $File) 'Presentator_1421_coordinates.json'
}
$CoordinatesFile = (Resolve-Path -LiteralPath $CoordinatesFile).Path
$coordinates = Get-Content -LiteralPath $CoordinatesFile -Raw -Encoding UTF8 | ConvertFrom-Json
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
if ($sha256 -ne [string]$coordinates.sha256) { throw 'PPTX SHA-256 does not match the coordinates JSON' }
if (-not $OutFile) {
    $OutDir = Join-Path $root 'target\package1421-evidence\native'
    $OutFile = Join-Path $OutDir 'native-trigger-behavior.json'
} else {
    $OutDir = Split-Path -Parent $OutFile
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
if (Get-Process -Name POWERPNT -ErrorAction SilentlyContinue) {
    throw 'Close all PowerPoint presentations before running this diagnostic; it owns and quits its new PowerPoint instance.'
}
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativeTriggerInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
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
$ppt = $null
$pres = $null
$show = $null
$view = $null
$slide = $null
$records = @()
$inputs = @()
$outcome = 'FAIL'
$failure = ''
$failureStack = ''
$powerPointVersion = ''
$script:pptPid = [uint32]0
$buttonA = $coordinates.slides[0].buttons[0]
$buttonB = $coordinates.slides[0].buttons[1]
$readOnly = if ($HostCompatibility) { -1 } else { 0 }
function Get-NativeHwnd {
    $hwnd = [IntPtr]([int64]$show.HWND)
    $rect = [NativeTriggerInput+RECT]::new()
    $ownerPid = [uint32]0
    if ($hwnd -ne [IntPtr]::Zero -and [NativeTriggerInput]::GetWindowRect($hwnd, [ref]$rect)) {
        [NativeTriggerInput]::GetWindowThreadProcessId($hwnd, [ref]$ownerPid) | Out-Null
        if ($ownerPid -eq $script:pptPid) { return $hwnd }
    }
    $hwnd = [NativeTriggerInput]::FindSlideShow($script:pptPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Managed Native PowerPoint screenClass was not found' }
    return $hwnd
}
function Enter-NativeForeground([IntPtr]$hwnd) {
    [NativeTriggerInput]::ShowWindowAsync($hwnd, 9) | Out-Null
    [NativeTriggerInput]::BringWindowToTop($hwnd) | Out-Null
    foreach ($attempt in 1..10) {
        [NativeTriggerInput]::SetForegroundWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 100
        if ([NativeTriggerInput]::GetForegroundWindow() -eq $hwnd) { return }
    }
    throw "Native slideshow is not foreground: hwnd=$hwnd actual=$([NativeTriggerInput]::GetForegroundWindow())"
}
function Get-NativeGeometry {
    $hwnd = Get-NativeHwnd
    Enter-NativeForeground $hwnd
    $rect = [NativeTriggerInput+RECT]::new()
    if (-not [NativeTriggerInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $zoom = [double]$view.Zoom / 100.0
    $offsetX = ([double]$show.Width - [double]$pres.PageSetup.SlideWidth * $zoom) / 2.0
    $offsetY = ([double]$show.Height - [double]$pres.PageSetup.SlideHeight * $zoom) / 2.0
    $physicalPerPointX = ($rect.Right - $rect.Left) / [double]$show.Width
    $physicalPerPointY = ($rect.Bottom - $rect.Top) / [double]$show.Height
    $slideLeft = $rect.Left + $offsetX * $physicalPerPointX
    $slideTop = $rect.Top + $offsetY * $physicalPerPointY
    $slideWidth = [double]$pres.PageSetup.SlideWidth * $zoom * $physicalPerPointX
    $slideHeight = [double]$pres.PageSetup.SlideHeight * $zoom * $physicalPerPointY
    return [pscustomobject]@{
        Hwnd = $hwnd
        Rect = $rect
        SlideLeft = $slideLeft
        SlideTop = $slideTop
        SlideWidth = $slideWidth
        SlideHeight = $slideHeight
        ShowWidth = [double]$show.Width
        ShowHeight = [double]$show.Height
        Zoom = $view.Zoom
        WindowDpi = [NativeTriggerInput]::GetDpiForWindow($hwnd)
        SystemDpi = [NativeTriggerInput]::GetDpiForSystem()
    }
}
function Get-SlidePoint($Geometry, $Normalized) {
    $x = [int][Math]::Round($Geometry.SlideLeft + [double]$Normalized[0] * $Geometry.SlideWidth)
    $y = [int][Math]::Round($Geometry.SlideTop + [double]$Normalized[1] * $Geometry.SlideHeight)
    if ($x -lt $Geometry.Rect.Left -or $x -ge $Geometry.Rect.Right -or $y -lt $Geometry.Rect.Top -or $y -ge $Geometry.Rect.Bottom) {
        throw "Slide point is outside the managed slideshow: x=$x y=$y"
    }
    return [pscustomobject]@{ X = $x; Y = $y }
}
function Test-Rgb($Color, [string]$Expected) {
    $value = [Convert]::ToInt32($Expected, 16)
    $r = ($value -shr 16) -band 0xff
    $g = ($value -shr 8) -band 0xff
    $b = $value -band 0xff
    return [Math]::Abs([int]$Color.R - $r) -le 8 -and [Math]::Abs([int]$Color.G - $g) -le 8 -and [Math]::Abs([int]$Color.B - $b) -le 8
}
function Capture-State([string]$Action) {
    Start-Sleep -Milliseconds 500
    $geometry = Get-NativeGeometry
    Start-Sleep -Milliseconds 150
    $width = $geometry.Rect.Right - $geometry.Rect.Left
    $height = $geometry.Rect.Bottom - $geometry.Rect.Top
    $bitmap = [System.Drawing.Bitmap]::new($width, $height)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($geometry.Rect.Left, $geometry.Rect.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $path = Join-Path $OutDir ($Action + '.png')
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        $pointA = Get-SlidePoint $geometry $buttonA.target.sample.normalized
        $pointB = Get-SlidePoint $geometry $buttonB.target.sample.normalized
        $colorA = $bitmap.GetPixel($pointA.X - $geometry.Rect.Left, $pointA.Y - $geometry.Rect.Top)
        $colorB = $bitmap.GetPixel($pointB.X - $geometry.Rect.Left, $pointB.Y - $geometry.Rect.Top)
        $record = [pscustomobject]@{
            Action = $Action
            Slide = $view.CurrentShowPosition
            ClickIndex = $view.GetClickIndex()
            ClickCount = $view.GetClickCount()
            TargetAStaticVisible = $slide.Shapes.Item([string]$buttonA.target.name).Visible
            TargetBStaticVisible = $slide.Shapes.Item([string]$buttonB.target.name).Visible
            TargetAColor = $colorA.Name
            TargetBColor = $colorB.Name
            TargetAGreen = Test-Rgb $colorA ([string]$buttonA.target.fill_rgb)
            TargetBGreen = Test-Rgb $colorB ([string]$buttonB.target.fill_rgb)
            TargetABackground = Test-Rgb $colorA 'ffffff'
            TargetBBackground = Test-Rgb $colorB 'ffffff'
            Screenshot = $path
            Hwnd = [int64]$geometry.Hwnd
            ForegroundHwnd = [int64][NativeTriggerInput]::GetForegroundWindow()
            PowerPointPid = $script:pptPid
            WindowRect = @($geometry.Rect.Left, $geometry.Rect.Top, $geometry.Rect.Right, $geometry.Rect.Bottom)
            RenderedSlideRect = @($geometry.SlideLeft, $geometry.SlideTop, $geometry.SlideWidth, $geometry.SlideHeight)
            ShowSize = @($geometry.ShowWidth, $geometry.ShowHeight)
            Zoom = $geometry.Zoom
            WindowDpi = $geometry.WindowDpi
            SystemDpi = $geometry.SystemDpi
            TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        }
        $script:records += $record
        return $record
    } finally {
        $bitmap.Dispose()
    }
}
function Assert-State($State, [bool]$ExpectedA, [bool]$ExpectedB, [int]$InitialClick) {
    if ($State.Slide -ne 1) { throw "Trigger changed the slide during $($State.Action): actual=$($State.Slide)" }
    if ($State.ClickIndex -ne $InitialClick) { throw "Trigger changed the main ClickIndex during $($State.Action): actual=$($State.ClickIndex) expected=$InitialClick" }
    if ($State.TargetAGreen -ne $ExpectedA -or $State.TargetBGreen -ne $ExpectedB) {
        throw "Unexpected target visibility during $($State.Action): A=$($State.TargetAColor) B=$($State.TargetBColor)"
    }
    if (-not $ExpectedA -and -not $State.TargetABackground) { throw "Target A is not hidden at its sample point during $($State.Action): $($State.TargetAColor)" }
    if (-not $ExpectedB -and -not $State.TargetBBackground) { throw "Target B is not hidden at its sample point during $($State.Action): $($State.TargetBColor)" }
}
function Invoke-Trigger($Button) {
    $shape = $slide.Shapes.Item([string]$Button.name)
    if ($shape.Id -ne [int]$Button.shape_id) { throw "Trigger Shape.Id mismatch for $($Button.name)" }
    $geometry = Get-NativeGeometry
    $point = Get-SlidePoint $geometry $Button.center.normalized
    $left = $geometry.SlideLeft + [double]$Button.bounds.normalized[0] * $geometry.SlideWidth
    $top = $geometry.SlideTop + [double]$Button.bounds.normalized[1] * $geometry.SlideHeight
    $right = $left + [double]$Button.bounds.normalized[2] * $geometry.SlideWidth
    $bottom = $top + [double]$Button.bounds.normalized[3] * $geometry.SlideHeight
    if ($point.X -lt $left -or $point.X -ge $right -or $point.Y -lt $top -or $point.Y -ge $bottom) {
        throw "Trigger center is outside its current bounds: $($Button.name)"
    }
    Enter-NativeForeground $geometry.Hwnd
    if (-not [NativeTriggerInput]::SetCursorPos($point.X, $point.Y)) { throw 'SetCursorPos failed' }
    Start-Sleep -Milliseconds 100
    $cursor = [NativeTriggerInput+POINT]::new()
    if (-not [NativeTriggerInput]::GetCursorPos([ref]$cursor)) { throw 'GetCursorPos failed' }
    if ($cursor.X -ne $point.X -or $cursor.Y -ne $point.Y) { throw "Cursor moved before trigger click: actual=$($cursor.X),$($cursor.Y) expected=$($point.X),$($point.Y)" }
    $hit = [NativeTriggerInput]::WindowFromPoint($cursor)
    $hitPid = [uint32]0
    [NativeTriggerInput]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
    if ($hit -eq [IntPtr]::Zero -or $hitPid -ne $script:pptPid) { throw "Trigger point is not owned by managed PowerPoint: hit=$hit pid=$hitPid expected_pid=$script:pptPid" }
    if ([NativeTriggerInput]::GetForegroundWindow() -ne $geometry.Hwnd) { throw 'Foreground changed immediately before trigger click' }
    $script:inputs += [pscustomobject]@{
        Trigger = $Button.name
        ShapeId = $Button.shape_id
        X = $point.X
        Y = $point.Y
        CursorX = $cursor.X
        CursorY = $cursor.Y
        HitHwnd = [int64]$hit
        HitPid = $hitPid
        ForegroundHwnd = [int64][NativeTriggerInput]::GetForegroundWindow()
        ManagedHwnd = [int64]$geometry.Hwnd
        WindowDpi = $geometry.WindowDpi
        SystemDpi = $geometry.SystemDpi
        Route = 'SetCursorPos_100ms_mouse_event_down_80ms_up'
    }
    [NativeTriggerInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [NativeTriggerInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Write-Output "NATIVE_TRIGGER_INPUT trigger=$($Button.name) shape=$($Button.shape_id) x=$($point.X) y=$($point.Y) hwnd=$($geometry.Hwnd) hit=$hit dpi=$($geometry.WindowDpi)"
}
function Start-Show {
    $settings = $pres.SlideShowSettings
    if ($HostCompatibility) { $settings.ShowPresenterView = 0 }
    $script:show = $settings.Run()
    if ($null -eq $script:show) { throw 'SlideShowSettings.Run returned null' }
    $script:view = $script:show.View
    if ($null -eq $script:view) { throw 'SlideShowWindow.View returned null' }
    if ($HostCompatibility -or $HiddenPointer) { $script:view.PointerType = 3 }
    $deadline = (Get-Date).AddSeconds(10)
    while ($script:view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    if ($script:view.CurrentShowPosition -ne 1) { throw 'Native show did not start at slide 1' }
}
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $powerPointVersion = $ppt.Version
    $ppt.Visible = -1
    [NativeTriggerInput]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$script:pptPid) | Out-Null
    if ($script:pptPid -eq 0) { throw 'PowerPoint PID is unavailable' }
    $pres = $ppt.Presentations.Open($File, $readOnly, 0, 0)
    $slide = $pres.Slides.Item(1)
    $interactive = $slide.TimeLine.InteractiveSequences
    if ($interactive.Count -lt 2) { throw 'Two InteractiveSequences are required' }
    if ($interactive.Item(1).Item(1).Timing.TriggerShape.Id -ne [int]$buttonA.shape_id) { throw 'Trigger A identity mismatch' }
    if ($interactive.Item(2).Item(1).Timing.TriggerShape.Id -ne [int]$buttonB.shape_id) { throw 'Trigger B identity mismatch' }
    Start-Show
    $before = Capture-State 'native-trigger-before'
    $initialClick = $before.ClickIndex
    Assert-State $before $false $false $initialClick
    Invoke-Trigger $buttonA
    $afterA = Capture-State 'native-trigger-after-a'
    Assert-State $afterA $true $false $initialClick
    Invoke-Trigger $buttonB
    $afterB = Capture-State 'native-trigger-after-b'
    Assert-State $afterB $true $true $initialClick
    $view.Exit()
    $previousPid = $script:pptPid
    foreach ($object in @($view, $show, $slide, $interactive, $pres)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    $view = $null
    $show = $null
    $slide = $null
    $interactive = $null
    $pres = $null
    $ppt.Quit()
    [Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
    $ppt = $null
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
    $closeDeadline = (Get-Date).AddSeconds(5)
    while (Get-Process -Id $previousPid -ErrorAction SilentlyContinue) {
        if ((Get-Date) -ge $closeDeadline) {
            Stop-Process -Id $previousPid -Force
            Write-Output "NATIVE_TRIGGER_RESTART owned_pid=$previousPid forced_after_quit=true"
            break
        }
        Start-Sleep -Milliseconds 100
    }
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    $script:pptPid = [uint32]0
    [NativeTriggerInput]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$script:pptPid) | Out-Null
    if ($script:pptPid -eq 0) { throw 'Restarted PowerPoint PID is unavailable' }
    $pres = $ppt.Presentations.Open($File, $readOnly, 0, 0)
    $slide = $pres.Slides.Item(1)
    Start-Show
    $restarted = Capture-State 'native-trigger-restarted'
    Assert-State $restarted $false $false $initialClick
    $outcome = 'PASS'
    Write-Output "NATIVE_TRIGGER_BEHAVIOR OK slide=1 click=$initialClick triggers=A,B restart_hidden=true dpi=$($restarted.WindowDpi) zoom=$($restarted.Zoom)"
} catch {
    $failure = $_.Exception.Message
    $failureStack = $_.ScriptStackTrace
    Write-Output "NATIVE_TRIGGER_BEHAVIOR FAIL error=$failure stack=$failureStack"
} finally {
    [pscustomobject]@{
        Schema = 2
        Outcome = $outcome
        Error = $failure
        ErrorStack = $failureStack
        File = $File
        Sha256 = $sha256
        CoordinatesFile = $CoordinatesFile
        PowerPointVersion = $powerPointVersion
        HostCompatibility = $HostCompatibility.IsPresent
        HiddenPointer = $HiddenPointer.IsPresent
        ReadOnly = $readOnly
        Records = @($records)
        Inputs = @($inputs)
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $OutFile -Encoding UTF8
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $ppt) { try { $ppt.Quit() } catch {} }
    foreach ($object in @($view, $show, $slide, $pres, $ppt)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
if ($outcome -ne 'PASS') { exit 2 }
