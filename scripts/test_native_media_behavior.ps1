param(
    [string]$File = '',
    [string]$CoordinatesFile = '',
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'review_packages\package143_input\Presentator_143_Embedded_Media_Test.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $CoordinatesFile) { $CoordinatesFile = Join-Path (Split-Path -Parent $File) 'Presentator_143_media_coordinates.json' }
$CoordinatesFile = (Resolve-Path -LiteralPath $CoordinatesFile).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'target\package143-evidence\native' }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
if (Get-Process -Name POWERPNT -ErrorAction SilentlyContinue) {
    throw 'Close all PowerPoint presentations before running this diagnostic; it owns and quits its new PowerPoint instance.'
}
$coordinates = Get-Content -LiteralPath $CoordinatesFile -Raw -Encoding UTF8 | ConvertFrom-Json
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
if ($sha256 -ne [string]$coordinates.sha256) { throw 'PPTX SHA-256 does not match the coordinates JSON' }
$copy = Join-Path $OutDir 'Presentator_143_Embedded_Media_Test.runtime-copy.pptx'
Copy-Item -LiteralPath $File -Destination $copy -Force
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash.ToLowerInvariant() -ne $sha256) { throw 'Runtime copy SHA-256 mismatch' }
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class NativeMediaInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool attachFlag);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var cls = new StringBuilder(64); GetClassNameW(hwnd, cls, 64);
            if (pid == wanted && IsWindowVisible(hwnd) && cls.ToString() == "screenClass") { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public struct RECT { public int Left, Top, Right, Bottom; }
    public struct POINT { public int X, Y; }
}
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E"), ClassInterface(ClassInterfaceType.None)]
public class MMDeviceEnumeratorComObject { }
[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IMMDeviceEnumerator {
    int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice device);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IMMDevice {
    int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, out IntPtr interfacePtr);
}
[ComImport, Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAudioMeterInformation {
    int GetPeakValue(out float peak);
}
public static class NativeAudioMeter {
    public static float RenderPeak() {
        object enumeratorObject = null;
        IMMDeviceEnumerator enumerator = null;
        IMMDevice device = null;
        IntPtr meterPointer = IntPtr.Zero;
        object meterObject = null;
        try {
            enumeratorObject = new MMDeviceEnumeratorComObject();
            enumerator = (IMMDeviceEnumerator)enumeratorObject;
            Marshal.ThrowExceptionForHR(enumerator.GetDefaultAudioEndpoint(0, 1, out device));
            Guid iid = typeof(IAudioMeterInformation).GUID;
            Marshal.ThrowExceptionForHR(device.Activate(ref iid, 1, IntPtr.Zero, out meterPointer));
            meterObject = Marshal.GetObjectForIUnknown(meterPointer);
            float peak;
            Marshal.ThrowExceptionForHR(((IAudioMeterInformation)meterObject).GetPeakValue(out peak));
            return peak;
        } finally {
            if (meterPointer != IntPtr.Zero) Marshal.Release(meterPointer);
            if (meterObject != null) Marshal.ReleaseComObject(meterObject);
            if (device != null) Marshal.ReleaseComObject(device);
            if (enumerator != null) Marshal.ReleaseComObject(enumerator);
            else if (enumeratorObject != null) Marshal.ReleaseComObject(enumeratorObject);
        }
    }
}
'@
$ppt = $null
$pres = $null
$show = $null
$view = $null
$records = @()
$outcome = 'FAIL'
$failure = ''
$audioOutputConfirmed = $false
$audioMeterAvailable = $true
$script:pptPid = [uint32]0
function Get-NativeHwnd {
    $hwnd = [NativeMediaInput]::FindSlideShow($script:pptPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Managed Native PowerPoint screenClass was not found' }
    return $hwnd
}
function Enter-NativeForeground([IntPtr]$hwnd) {
    [NativeMediaInput]::ShowWindowAsync($hwnd, 9) | Out-Null
    [NativeMediaInput]::BringWindowToTop($hwnd) | Out-Null
    foreach ($attempt in 1..10) {
        $currentThread = [NativeMediaInput]::GetCurrentThreadId()
        $foreground = [NativeMediaInput]::GetForegroundWindow()
        $processId = [uint32]0
        $foregroundThread = [NativeMediaInput]::GetWindowThreadProcessId($foreground, [ref]$processId)
        $targetThread = [NativeMediaInput]::GetWindowThreadProcessId($hwnd, [ref]$processId)
        $attachForeground = $foregroundThread -ne 0 -and $foregroundThread -ne $currentThread -and [NativeMediaInput]::AttachThreadInput($currentThread, $foregroundThread, $true)
        $attachTarget = $targetThread -ne 0 -and $targetThread -ne $currentThread -and $targetThread -ne $foregroundThread -and [NativeMediaInput]::AttachThreadInput($currentThread, $targetThread, $true)
        try {
            try { $show.Activate() } catch {}
            [NativeMediaInput]::AllowSetForegroundWindow([uint32]::MaxValue) | Out-Null
            [NativeMediaInput]::SetWindowPos($hwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
            [NativeMediaInput]::SetForegroundWindow($hwnd) | Out-Null
            [NativeMediaInput]::SetActiveWindow($hwnd) | Out-Null
            [NativeMediaInput]::SetFocus($hwnd) | Out-Null
        } finally {
            if ($attachTarget) { [NativeMediaInput]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null }
            if ($attachForeground) { [NativeMediaInput]::AttachThreadInput($currentThread, $foregroundThread, $false) | Out-Null }
        }
        Start-Sleep -Milliseconds 100
        if ([NativeMediaInput]::GetForegroundWindow() -eq $hwnd) {
            [NativeMediaInput]::SetWindowPos($hwnd, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
            return
        }
    }
    throw "Native slideshow is not foreground: hwnd=$hwnd actual=$([NativeMediaInput]::GetForegroundWindow())"
}
function Get-AudioPeak([int]$Samples = 3) {
    $peak = [float]0
    try {
        foreach ($index in 1..$Samples) {
            $value = [NativeAudioMeter]::RenderPeak()
            if ($value -gt $peak) { $peak = $value }
            Start-Sleep -Milliseconds 140
        }
    } catch {
        $script:audioMeterAvailable = $false
        return [float]-1
    }
    return $peak
}
function Get-MediaSnapshot([string]$Action, [int]$SlideNumber, [bool]$Screenshot = $true) {
    $player = $view.Player(6)
    try {
        $state = [int]$player.State
        $position = [double]$player.CurrentPosition
    } finally {
        [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null
    }
    $geometry = $null
    $path = ''
    if ($Screenshot) {
        $hwnd = Get-NativeHwnd
        $rect = [NativeMediaInput+RECT]::new()
        if (-not [NativeMediaInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
        $geometry = $rect
        $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
        try {
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
            $graphics.Dispose()
            $path = Join-Path $OutDir ($Action + '.png')
            $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $bitmap.Dispose()
        }
    }
    $record = [pscustomobject]@{
        Action = $Action
        Slide = [int]$view.CurrentShowPosition
        ExpectedSlide = $SlideNumber
        ClickIndex = [int]$view.GetClickIndex()
        ShapeId = 6
        State = $state
        PositionMs = $position
        AudioPeak = Get-AudioPeak
        Screenshot = $path
        ForegroundHwnd = [int64][NativeMediaInput]::GetForegroundWindow()
        WindowDpi = if ($null -ne $geometry) { [NativeMediaInput]::GetDpiForWindow((Get-NativeHwnd)) } else { 0 }
        TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    }
    if ($record.Slide -ne $SlideNumber) { throw "Unexpected slide during ${Action}: actual=$($record.Slide) expected=$SlideNumber" }
    $script:records += $record
    return $record
}
function Assert-Advances($Before, $After, [string]$Action) {
    if ($After.State -ne 0 -or $After.PositionMs -le $Before.PositionMs + 100) {
        throw "Media did not advance during ${Action}: before=$($Before.State)/$($Before.PositionMs) after=$($After.State)/$($After.PositionMs)"
    }
}
function Assert-Held($Before, $After, [string]$Action) {
    if ($After.State -eq 0 -or [Math]::Abs($After.PositionMs - $Before.PositionMs) -gt 100) {
        throw "Media started or advanced unexpectedly during ${Action}: before=$($Before.State)/$($Before.PositionMs) after=$($After.State)/$($After.PositionMs)"
    }
}
function Assert-Paused($Before, $After, [string]$Action) {
    if ($After.State -ne 1 -or [Math]::Abs($After.PositionMs - $Before.PositionMs) -gt 100) {
        throw "Pause was not held during ${Action}: before=$($Before.State)/$($Before.PositionMs) after=$($After.State)/$($After.PositionMs)"
    }
}
function Invoke-MediaClick([int]$SlideNumber) {
    $object = $coordinates.objects | Where-Object { $_.slide -eq $SlideNumber } | Select-Object -First 1
    if ($null -eq $object) { throw "Coordinates for slide $SlideNumber are missing" }
    $hwnd = Get-NativeHwnd
    Enter-NativeForeground $hwnd
    $rect = [NativeMediaInput+RECT]::new()
    if (-not [NativeMediaInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $zoom = [double]$view.Zoom / 100.0
    $offsetX = ([double]$show.Width - [double]$pres.PageSetup.SlideWidth * $zoom) / 2.0
    $offsetY = ([double]$show.Height - [double]$pres.PageSetup.SlideHeight * $zoom) / 2.0
    $physicalPerPointX = ($rect.Right - $rect.Left) / [double]$show.Width
    $physicalPerPointY = ($rect.Bottom - $rect.Top) / [double]$show.Height
    $x = [int][Math]::Round($rect.Left + $offsetX * $physicalPerPointX + [double]$object.normalized_center.x * [double]$pres.PageSetup.SlideWidth * $zoom * $physicalPerPointX)
    $y = [int][Math]::Round($rect.Top + $offsetY * $physicalPerPointY + [double]$object.normalized_center.y * [double]$pres.PageSetup.SlideHeight * $zoom * $physicalPerPointY)
    $previousPointer = [int]$view.PointerType
    try {
        $view.PointerType = 4
        if ([int]$view.PointerType -ne 4) { throw 'PowerPoint PointerType=4 was not confirmed before media click' }
        if (-not [NativeMediaInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos failed' }
        Start-Sleep -Milliseconds 100
        $hit = [NativeMediaInput]::WindowFromPoint([NativeMediaInput+POINT]@{ X = $x; Y = $y })
        $hitPid = [uint32]0
        [NativeMediaInput]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
        if ($hit -eq [IntPtr]::Zero -or $hitPid -ne $script:pptPid) { throw "Media point is not owned by managed PowerPoint: hit=$hit pid=$hitPid" }
        [NativeMediaInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [NativeMediaInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    } finally {
        $view.PointerType = $previousPointer
    }
    Write-Output "NATIVE_MEDIA_CLICK slide=$SlideNumber shape=6 x=$x y=$y hwnd=$hwnd hit=$hit dpi=$([NativeMediaInput]::GetDpiForWindow($hwnd))"
}
function Invoke-Player([ValidateSet('Play', 'Pause', 'Stop')][string]$Method) {
    $player = $view.Player(6)
    try {
        $player.$Method()
    } finally {
        [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null
    }
}
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $powerPointVersion = [string]$ppt.Version
    $powerPointBuild = [string]$ppt.Build
    $ppt.Visible = -1
    [NativeMediaInput]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$script:pptPid) | Out-Null
    if ($script:pptPid -eq 0) { throw 'PowerPoint PID is unavailable' }
    $pres = $ppt.Presentations.Open($copy, -1, 0, 0)
    foreach ($object in $coordinates.objects) {
        $slide = $pres.Slides.Item([int]$object.slide)
        $found = $false
        foreach ($shape in $slide.Shapes) {
            if ([int]$shape.Id -eq 6) { $found = $true; break }
        }
        if (-not $found) { throw "Shape.Id=6 is missing on slide $($object.slide)" }
    }
    $settings = $pres.SlideShowSettings
    $settings.ShowPresenterView = 0
    $script:show = $settings.Run()
    $script:view = $script:show.View
    $deadline = (Get-Date).AddSeconds(10)
    while ($view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Enter-NativeForeground (Get-NativeHwnd)
    Start-Sleep -Milliseconds 1100
    $autoA = Get-MediaSnapshot 'slide1-auto-a' 1
    Start-Sleep -Milliseconds 1100
    $autoB = Get-MediaSnapshot 'slide1-auto-b' 1
    Assert-Advances $autoA $autoB 'video autoplay'
    Invoke-Player Pause
    $pauseA = Get-MediaSnapshot 'slide1-pause-a' 1
    Start-Sleep -Milliseconds 1400
    $pauseB = Get-MediaSnapshot 'slide1-pause-b' 1
    Assert-Paused $pauseA $pauseB 'video pause'
    Invoke-Player Play
    Start-Sleep -Milliseconds 650
    $resumed = Get-MediaSnapshot 'slide1-resumed' 1
    Assert-Advances $pauseB $resumed 'video resume'
    $view.GotoSlide(2)
    Start-Sleep -Milliseconds 1100
    $clickBeforeA = Get-MediaSnapshot 'slide2-before-click-a' 2
    Start-Sleep -Milliseconds 1100
    $clickBeforeB = Get-MediaSnapshot 'slide2-before-click-b' 2
    Assert-Held $clickBeforeA $clickBeforeB 'video on-click poster'
    Invoke-MediaClick 2
    Start-Sleep -Milliseconds 800
    $clickA = Get-MediaSnapshot 'slide2-click-a' 2
    Start-Sleep -Milliseconds 900
    $clickB = Get-MediaSnapshot 'slide2-click-b' 2
    Assert-Advances $clickA $clickB 'video on-click playback'
    if ($clickB.ClickIndex -ne $clickBeforeB.ClickIndex) { throw 'Media click advanced the main PowerPoint sequence' }
    Invoke-Player Pause
    $videoPause = Get-MediaSnapshot 'slide2-paused' 2
    Start-Sleep -Milliseconds 1200
    $videoPauseHeld = Get-MediaSnapshot 'slide2-pause-held' 2
    Assert-Paused $videoPause $videoPauseHeld 'on-click video pause'
    Invoke-Player Play
    $view.GotoSlide(1)
    Start-Sleep -Milliseconds 700
    $autoReturn = Get-MediaSnapshot 'slide1-auto-return' 1
    if ($autoReturn.State -ne 0 -or $autoReturn.PositionMs -gt 4000) { throw 'Autoplay video did not restart from the beginning on re-entry' }
    $view.GotoSlide(2)
    Start-Sleep -Milliseconds 700
    $manualReturnA = Get-MediaSnapshot 'slide2-manual-return-a' 2
    Start-Sleep -Milliseconds 900
    $manualReturnB = Get-MediaSnapshot 'slide2-manual-return-b' 2
    Assert-Held $manualReturnA $manualReturnB 'manual video re-entry'
    $view.GotoSlide(3)
    Start-Sleep -Milliseconds 700
    $audioAutoA = Get-MediaSnapshot 'slide3-auto-a' 3
    Start-Sleep -Milliseconds 900
    $audioAutoB = Get-MediaSnapshot 'slide3-auto-b' 3
    Assert-Advances $audioAutoA $audioAutoB 'audio autoplay'
    if ($audioMeterAvailable -and ($audioAutoA.AudioPeak -gt 0.01 -or $audioAutoB.AudioPeak -gt 0.01)) { $audioOutputConfirmed = $true }
    Invoke-Player Pause
    $audioPause = Get-MediaSnapshot 'slide3-paused' 3
    Start-Sleep -Milliseconds 1200
    $audioPauseHeld = Get-MediaSnapshot 'slide3-pause-held' 3
    Assert-Paused $audioPause $audioPauseHeld 'audio pause'
    Invoke-Player Play
    Start-Sleep -Milliseconds 600
    $audioResumed = Get-MediaSnapshot 'slide3-resumed' 3
    Assert-Advances $audioPauseHeld $audioResumed 'audio resume'
    $view.GotoSlide(4)
    Start-Sleep -Milliseconds 1000
    $audioClickBeforeA = Get-MediaSnapshot 'slide4-before-click-a' 4
    Start-Sleep -Milliseconds 1000
    $audioClickBeforeB = Get-MediaSnapshot 'slide4-before-click-b' 4
    Assert-Held $audioClickBeforeA $audioClickBeforeB 'audio on-click poster'
    Invoke-MediaClick 4
    Start-Sleep -Milliseconds 600
    $audioClickA = Get-MediaSnapshot 'slide4-click-a' 4
    Start-Sleep -Milliseconds 900
    $audioClickB = Get-MediaSnapshot 'slide4-click-b' 4
    Assert-Advances $audioClickA $audioClickB 'audio on-click playback'
    if ($audioMeterAvailable -and ($audioClickA.AudioPeak -gt 0.01 -or $audioClickB.AudioPeak -gt 0.01)) { $audioOutputConfirmed = $true }
    if ($audioClickB.ClickIndex -ne $audioClickBeforeB.ClickIndex) { throw 'Audio click advanced the main PowerPoint sequence' }
    $view.Exit()
    Start-Sleep -Milliseconds 1300
    $afterClosePeak = Get-AudioPeak 4
    $outcome = 'PASS'
    Write-Output "NATIVE_MEDIA_BEHAVIOR OK audio_output_confirmed=$audioOutputConfirmed audio_meter_available=$audioMeterAvailable after_close_peak=$afterClosePeak"
} catch {
    $failure = $_.Exception.Message
    Write-Output "NATIVE_MEDIA_BEHAVIOR FAIL error=$failure stack=$($_.ScriptStackTrace)"
} finally {
    [pscustomobject]@{
        Schema = 1
        Outcome = $outcome
        Error = $failure
        File = $File
        RuntimeCopy = $copy
        Sha256 = $sha256
        OriginalSha256AfterRun = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
        PowerPointVersion = $powerPointVersion
        PowerPointBuild = $powerPointBuild
        PowerPointPid = $script:pptPid
        AudioMeterAvailable = $audioMeterAvailable
        AudioOutputConfirmed = $audioOutputConfirmed
        AfterClosePeak = $afterClosePeak
        Records = @($records)
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $OutDir 'native-media-behavior.json') -Encoding UTF8
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $ppt) { try { $ppt.Quit() } catch {} }
    foreach ($object in @($view, $show, $pres, $ppt)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
if ($outcome -ne 'PASS') { exit 1 }
