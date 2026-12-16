param(
    [string]$File = '',
    [string]$CoordinatesFile = '',
    [string]$OutDir = '',
    [switch]$RapidOnly
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'review_packages\package144_input\Presentator_144_Integrated_Test.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $CoordinatesFile) { $CoordinatesFile = Join-Path (Split-Path -Parent $File) 'Presentator_144_coordinates.json' }
$CoordinatesFile = (Resolve-Path -LiteralPath $CoordinatesFile).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'target\package144-evidence\native' }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop required' }
$ownsApplication = -not [bool](Get-Process -Name POWERPNT -ErrorAction SilentlyContinue)
$coordinates = Get-Content -LiteralPath $CoordinatesFile -Raw -Encoding UTF8 | ConvertFrom-Json
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
if ($sha256 -ne [string]$coordinates.sha256) { throw 'PPTX SHA-256 does not match coordinates JSON' }
$copy = Join-Path $OutDir 'Presentator_144_Integrated_Test.runtime-copy.pptx'
Copy-Item -LiteralPath $File -Destination $copy -Force
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash.ToLowerInvariant() -ne $sha256) { throw 'Runtime copy SHA-256 mismatch' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Integrated144Native {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var text = new StringBuilder(64); GetClassNameW(hwnd, text, 64);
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
$records = [System.Collections.Generic.List[object]]::new()
$limitations = [System.Collections.Generic.List[object]]::new()
$outcome = 'FAIL'
$failure = ''
$script:pptPid = [uint32]0
function Get-Object([int]$Slide, [string]$Name) {
    $object = $coordinates.objects | Where-Object { $_.slide -eq $Slide -and $_.name -eq $Name } | Select-Object -First 1
    if ($null -eq $object) { throw "Coordinate object is missing: slide=$Slide name=$Name" }
    return $object
}
function Get-NativeHwnd {
    $hwnd = [Integrated144Native]::FindSlideShow($script:pptPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Managed PowerPoint screenClass was not found' }
    return $hwnd
}
function Enter-Foreground([IntPtr]$hwnd) {
    [Integrated144Native]::ShowWindowAsync($hwnd, 9) | Out-Null
    [Integrated144Native]::BringWindowToTop($hwnd) | Out-Null
    foreach ($attempt in 1..10) {
        [Integrated144Native]::SetForegroundWindow($hwnd) | Out-Null
        [Integrated144Native]::SetActiveWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 100
        if ([Integrated144Native]::GetForegroundWindow() -eq $hwnd) { return }
    }
    throw "PowerPoint foreground was not confirmed: actual=$([Integrated144Native]::GetForegroundWindow()) expected=$hwnd"
}
function Get-Geometry {
    $hwnd = Get-NativeHwnd
    Enter-Foreground $hwnd
    $rect = [Integrated144Native+RECT]::new()
    if (-not [Integrated144Native]::GetWindowRect($hwnd, [ref]$rect)) { throw 'PowerPoint GetWindowRect failed' }
    $zoom = [double]$view.Zoom / 100.0
    $offsetX = ([double]$show.Width - [double]$pres.PageSetup.SlideWidth * $zoom) / 2.0
    $offsetY = ([double]$show.Height - [double]$pres.PageSetup.SlideHeight * $zoom) / 2.0
    $physicalX = ($rect.Right - $rect.Left) / [double]$show.Width
    $physicalY = ($rect.Bottom - $rect.Top) / [double]$show.Height
    return [pscustomobject]@{
        Hwnd = $hwnd
        Rect = $rect
        SlideLeft = $rect.Left + $offsetX * $physicalX
        SlideTop = $rect.Top + $offsetY * $physicalY
        SlideWidth = [double]$pres.PageSetup.SlideWidth * $zoom * $physicalX
        SlideHeight = [double]$pres.PageSetup.SlideHeight * $zoom * $physicalY
        Dpi = [Integrated144Native]::GetDpiForWindow($hwnd)
        SystemDpi = [Integrated144Native]::GetDpiForSystem()
    }
}
function Get-Point($Geometry, $Normalized) {
    $x = [int][Math]::Round($Geometry.SlideLeft + [double]$Normalized[0] * $Geometry.SlideWidth)
    $y = [int][Math]::Round($Geometry.SlideTop + [double]$Normalized[1] * $Geometry.SlideHeight)
    if ($x -lt $Geometry.Rect.Left -or $x -ge $Geometry.Rect.Right -or $y -lt $Geometry.Rect.Top -or $y -ge $Geometry.Rect.Bottom) {
        throw "Computed point is outside managed show: $x,$y"
    }
    return [Integrated144Native+POINT]@{ X = $x; Y = $y }
}
function Add-Record([string]$Action, [int]$ExpectedSlide = 0, [switch]$Screenshot) {
    $path = ''
    $colors = @{}
    if ($Screenshot) {
        $geometry = Get-Geometry
        $width = $geometry.Rect.Right - $geometry.Rect.Left
        $height = $geometry.Rect.Bottom - $geometry.Rect.Top
        $bitmap = [System.Drawing.Bitmap]::new($width, $height)
        try {
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            $graphics.CopyFromScreen($geometry.Rect.Left, $geometry.Rect.Top, 0, 0, $bitmap.Size)
            $graphics.Dispose()
            $path = Join-Path $OutDir ($Action + '.png')
            $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
            foreach ($object in $coordinates.objects | Where-Object { $_.slide -eq [int]$view.CurrentShowPosition -and $_.kind -in @('trigger_target', 'animation_target') }) {
                $point = Get-Point $geometry $object.normalized
                $color = $bitmap.GetPixel($point.X - $geometry.Rect.Left, $point.Y - $geometry.Rect.Top)
                $colors[$object.name] = '#' + $color.R.ToString('X2') + $color.G.ToString('X2') + $color.B.ToString('X2')
            }
        } finally {
            $bitmap.Dispose()
        }
    }
    $record = [pscustomobject]@{
        Action = $Action
        Slide = [int]$view.CurrentShowPosition
        PersistentSlideId = [int]$view.Slide.SlideId
        ClickIndex = [int]$view.GetClickIndex()
        ClickCount = [int]$view.GetClickCount()
        Colors = $colors
        Screenshot = $path
        TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    }
    $records.Add($record) | Out-Null
    Write-Host "NATIVE144_STATE action=$Action slide=$($record.Slide) slide_id=$($record.PersistentSlideId) click=$($record.ClickIndex)/$($record.ClickCount) colors=$($colors | ConvertTo-Json -Compress)"
    if ($ExpectedSlide -gt 0 -and $record.Slide -ne $ExpectedSlide) { throw "$Action changed to slide $($record.Slide), expected $ExpectedSlide" }
    return $record
}
function Invoke-Object([int]$Slide, [string]$Name) {
    if ([int]$view.CurrentShowPosition -ne $Slide) { throw "Click source slide mismatch: actual=$($view.CurrentShowPosition) expected=$Slide object=$Name" }
    $object = Get-Object $Slide $Name
    $geometry = Get-Geometry
    $point = Get-Point $geometry $object.normalized
    $previousPointer = [int]$view.PointerType
    try {
        $view.PointerType = 4
        if ([int]$view.PointerType -ne 4) { throw 'PointerType=4 was not confirmed' }
        if (-not [Integrated144Native]::SetCursorPos($point.X, $point.Y)) { throw 'SetCursorPos failed' }
        Start-Sleep -Milliseconds 100
        $hit = [Integrated144Native]::WindowFromPoint($point)
        $hitPid = [uint32]0
        [Integrated144Native]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
        if ($hit -eq [IntPtr]::Zero -or $hitPid -ne $script:pptPid) { throw "Click point belongs to another process: $Name hit=$hit pid=$hitPid" }
        if ([Integrated144Native]::GetForegroundWindow() -ne $geometry.Hwnd) { throw "Foreground changed before $Name" }
        [Integrated144Native]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [Integrated144Native]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    } finally {
        $view.PointerType = $previousPointer
    }
    Write-Output "NATIVE144_INPUT slide=$Slide name=$Name shape=$($object.shape_id) x=$($point.X) y=$($point.Y) hwnd=$($geometry.Hwnd) hit=$hit dpi=$($geometry.Dpi)"
    Start-Sleep -Milliseconds 350
}
function Invoke-Next([string]$Action, [int]$ExpectedSlide) {
    $view.Next()
    Start-Sleep -Milliseconds 650
    Add-Record $Action $ExpectedSlide | Out-Null
}
function Invoke-Previous([string]$Action, [int]$ExpectedSlide) {
    $view.Previous()
    Start-Sleep -Milliseconds 650
    Add-Record $Action $ExpectedSlide | Out-Null
}
function Invoke-Goto([int]$Slide, [string]$Action) {
    $view.GotoSlide($Slide, 0)
    Start-Sleep -Milliseconds 500
    Add-Record $Action $Slide | Out-Null
}
function Restart-Show([string]$Action) {
    if ($null -ne $view) { $view.Exit() }
    Start-Sleep -Milliseconds 400
    foreach ($object in @($view, $show)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    $script:view = $null
    $script:show = $null
    if ($null -ne $pres) { try { $pres.Close() } catch { Write-Host "NATIVE144_RESTART presentation_already_released=true" } }
    if ($null -ne $pres) { [Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null }
    $script:pres = $ppt.Presentations.Open($copy, -1, 0, 0)
    $settings = $pres.SlideShowSettings
    $settings.ShowPresenterView = 0
    $script:show = $settings.Run()
    if ($null -eq $script:show) { throw 'Fresh PowerPoint document did not create a slideshow' }
    $script:view = $show.View
    $deadline = (Get-Date).AddSeconds(15)
    while ($view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Add-Record $Action 1 | Out-Null
}
function Get-Media([string]$Action, [int]$Slide) {
    $player = $view.Player(6)
    try {
        $record = [pscustomobject]@{
            Action = $Action
            Slide = [int]$view.CurrentShowPosition
            PersistentSlideId = [int]$view.Slide.SlideId
            ClickIndex = [int]$view.GetClickIndex()
            State = [int]$player.State
            PositionMs = [double]$player.CurrentPosition
            TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        }
    } finally {
        [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null
    }
    $records.Add($record) | Out-Null
    Write-Host "NATIVE144_MEDIA action=$Action slide=$($record.Slide) state=$($record.State) position_ms=$($record.PositionMs) click=$($record.ClickIndex)"
    if ($record.Slide -ne $Slide) { throw "$Action changed media slide to $($record.Slide), expected $Slide" }
    return $record
}
function Invoke-Player([ValidateSet('Play', 'Pause', 'Stop')][string]$Method) {
    $player = $view.Player(6)
    try { $player.$Method() } finally { [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null }
}
function Test-Media([int]$Slide, [string]$Prefix, [bool]$Auto, [string]$ExitName) {
    if ([int]$view.CurrentShowPosition -ne $Slide) { Invoke-Goto $Slide ($Prefix + '-enter') }
    Start-Sleep -Milliseconds 900
    $beforeA = Get-Media ($Prefix + '-before-a') $Slide
    Start-Sleep -Milliseconds 700
    $beforeB = Get-Media ($Prefix + '-before-b') $Slide
    if ($Auto) {
        if ($beforeA.State -ne 0 -or $beforeB.PositionMs -le $beforeA.PositionMs + 100) { throw "$Prefix autoplay did not advance" }
    } else {
        if ($beforeA.State -eq 0 -or [Math]::Abs($beforeB.PositionMs - $beforeA.PositionMs) -gt 100) { throw "$Prefix started before click" }
        $initialClick = $beforeB.ClickIndex
        Invoke-Object $Slide ($Prefix -replace '-media$', '')
        Start-Sleep -Milliseconds 700
        $started = Get-Media ($Prefix + '-click-started') $Slide
        if ($started.State -ne 0 -or $started.PositionMs -le 0) { throw "$Prefix click did not start media" }
        if ($started.ClickIndex -ne $initialClick) { throw "$Prefix click advanced main sequence" }
    }
    Invoke-Player Pause
    Start-Sleep -Milliseconds 150
    $pauseA = Get-Media ($Prefix + '-pause-a') $Slide
    Start-Sleep -Milliseconds 800
    $pauseB = Get-Media ($Prefix + '-pause-b') $Slide
    if ($pauseA.State -ne 1 -or $pauseB.State -ne 1 -or [Math]::Abs($pauseB.PositionMs - $pauseA.PositionMs) -gt 100) { throw "$Prefix Pause was not held" }
    Invoke-Player Play
    Start-Sleep -Milliseconds 700
    $resumed = Get-Media ($Prefix + '-resumed') $Slide
    if ($resumed.State -ne 0 -or $resumed.PositionMs -le $pauseB.PositionMs + 100) { throw "$Prefix Resume did not advance" }
    Invoke-Player Stop
    Start-Sleep -Milliseconds 200
    $stopped = Get-Media ($Prefix + '-stopped') $Slide
    if ($stopped.State -ne 2) { throw "$Prefix Stop state=$($stopped.State), expected 2" }
    Invoke-Player Stop
    Invoke-Player Play
    Start-Sleep -Milliseconds 700
    $restarted = Get-Media ($Prefix + '-restarted') $Slide
    if ($restarted.State -ne 0 -or $restarted.PositionMs -le 0 -or $restarted.PositionMs -gt 4000) { throw "$Prefix Restart did not restart playback" }
    if ($Slide -eq 8) {
        Invoke-Object 8 'S8_EXIT'
        Add-Record 'video-auto-exit-before-eof' 15 | Out-Null
        Start-Sleep -Milliseconds 4500
        Add-Record 'video-auto-exit-stale-callback' 15 | Out-Null
        Invoke-Object 15 'S15_lastslideviewed'
        Start-Sleep -Milliseconds 700
        $returned = Get-Media 'video-auto-lastviewed-0700ms' 8
        Start-Sleep -Milliseconds 1000
        $returnedLater = Get-Media 'video-auto-lastviewed-1700ms' 8
        Start-Sleep -Milliseconds 1500
        $returnedLatest = Get-Media 'video-auto-lastviewed-3200ms' 8
        $autoRestarted = @($returned, $returnedLater, $returnedLatest) | Where-Object { $_.State -eq 0 -and $_.PositionMs -gt 0 } | Select-Object -First 1
        Write-Host "NATIVE144_LASTVIEWED auto_restart=$($null -ne $autoRestarted) states=$($returned.State),$($returnedLater.State),$($returnedLatest.State) positions=$($returned.PositionMs),$($returnedLater.PositionMs),$($returnedLatest.PositionMs)"
        if ($null -eq $autoRestarted) {
            $limitations.Add([pscustomobject]@{ Route = 'R3'; Kind = 'lastviewed_auto_media'; Actual = 'Stopped/0 at 700/1700/3200 ms' }) | Out-Null
        }
        Invoke-Object 8 'S8_EXIT'
        Add-Record 'video-auto-second-exit' 15 | Out-Null
    } else {
        Add-Record ($Prefix + '-before-exit') $Slide -Screenshot | Out-Null
        Invoke-Object $Slide $ExitName
        $exitState = Add-Record ($Prefix + '-exit') 0 -Screenshot
        if ($exitState.Slide -ne 15) {
            $limitations.Add([pscustomobject]@{ Route = 'R3'; Kind = 'native_media_exit_link'; Slide = $Slide; ShapeId = 17; Expected = 15; Actual = $exitState.Slide; ClickIndex = $exitState.ClickIndex }) | Out-Null
            Write-Host "NATIVE144_LINK_REFERENCE slide=$Slide shape=17 expected=15 actual=$($exitState.Slide) click=$($exitState.ClickIndex)"
        }
    }
}
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    if (-not $ownsApplication -and $ppt.Presentations.Count -ne 0) { throw 'Existing PowerPoint contains presentations; refusing to share them with the diagnostic' }
    [Integrated144Native]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$script:pptPid) | Out-Null
    if ($script:pptPid -eq 0) { throw 'PowerPoint PID unavailable' }
    $pres = $ppt.Presentations.Open($copy, -1, 0, 0)
    $settings = $pres.SlideShowSettings
    $settings.ShowPresenterView = 0
    $show = $settings.Run()
    $view = $show.View
    $deadline = (Get-Date).AddSeconds(15)
    while ($view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Add-Record 'open' 1 -Screenshot | Out-Null
    if ($RapidOnly) {
        Invoke-Goto 3 'rapid-sequence-open'
        $view.Next()
        Start-Sleep -Milliseconds 50
        Add-Record 'rapid-first-next' 3 -Screenshot | Out-Null
        $view.Next()
        Start-Sleep -Milliseconds 800
        Add-Record 'rapid-second-next' 3 -Screenshot | Out-Null
    } else {
    Invoke-Next 'clean-next' 2
    Invoke-Previous 'clean-previous' 1
    Invoke-Object 1 'MENU_ANIM'
    Add-Record 'sequence-open' 3 -Screenshot | Out-Null
    Invoke-Next 'sequence-step-1' 3
    Invoke-Next 'sequence-step-2' 3
    Invoke-Next 'sequence-step-3' 3
    Invoke-Next 'sequence-to-fade' 4
    Add-Record 'fade-start' 4 -Screenshot | Out-Null
    Start-Sleep -Milliseconds 1000
    Add-Record 'fade-middle' 4 -Screenshot | Out-Null
    Start-Sleep -Milliseconds 3500
    Add-Record 'fade-end' 4 -Screenshot | Out-Null
    $view.GotoSlide(4, 0)
    Start-Sleep -Milliseconds 150
    Invoke-Object 4 'FADE_EXIT'
    Add-Record 'fade-exit-during-effect' 15 | Out-Null
    Start-Sleep -Milliseconds 4500
    Add-Record 'fade-exit-after-effect-deadline' 15 | Out-Null
    Invoke-Object 15 'S15_lastslideviewed'
    Add-Record 'fade-lastviewed' 4 | Out-Null
    Invoke-Object 4 'FADE_EXIT'
    Add-Record 'fade-second-exit' 15 | Out-Null
    Invoke-Object 15 'FINAL_HOME'
    Add-Record 'fade-home' 1 | Out-Null

    Invoke-Object 1 'MENU_TRIGGER'
    Add-Record 'trigger-ab-initial' 5 -Screenshot | Out-Null
    Invoke-Object 5 'TriggerA'
    Add-Record 'trigger-a' 5 -Screenshot | Out-Null
    Invoke-Object 5 'TriggerB'
    Add-Record 'trigger-b' 5 -Screenshot | Out-Null
    $dummyBefore = [int]$view.GetClickIndex()
    $view.Next()
    Start-Sleep -Milliseconds 650
    Add-Record 'trigger-main-sequence-dummy-next' 0 -Screenshot | Out-Null
    Write-Output "NATIVE144_DUMMY before_click=$dummyBefore after=$($view.CurrentShowPosition)/$($view.GetClickIndex())"
    Restart-Show 'trigger-ab-fresh-show'
    Invoke-Object 1 'MENU_TRIGGER'
    Add-Record 'trigger-ab-reentry' 5 -Screenshot | Out-Null
    Invoke-Object 5 'TriggerA'
    Add-Record 'trigger-a-repeated' 5 -Screenshot | Out-Null
    Invoke-Object 5 'TriggerB'
    Add-Record 'trigger-b-repeated' 5 -Screenshot | Out-Null
    Invoke-Goto 6 'trigger-group-enter'
    Invoke-Object 6 'TriggerGroup'
    Add-Record 'trigger-group-first' 6 -Screenshot | Out-Null
    Start-Sleep -Milliseconds 800
    Add-Record 'trigger-group-first-settled' 6 -Screenshot | Out-Null
    Invoke-Object 6 'TriggerGroup'
    Start-Sleep -Milliseconds 800
    Add-Record 'trigger-group-second' 6 -Screenshot | Out-Null
    Invoke-Object 6 'TriggerGroup'
    Start-Sleep -Milliseconds 800
    Add-Record 'trigger-group-third' 6 -Screenshot | Out-Null
    Restart-Show 'visibility-fresh-show'
    Invoke-Goto 7 'visibility-enter'
    Invoke-Object 7 'OpaqueBlocker'
    Add-Record 'visibility-covered-click' 7 -Screenshot | Out-Null
    Restart-Show 'visibility-hidden-fresh-show'
    Invoke-Goto 7 'visibility-hidden-reset'
    Invoke-Object 7 'InitiallyHiddenTrigger'
    Add-Record 'visibility-hidden-click' 7 -Screenshot | Out-Null
    Restart-Show 'visibility-visible-fresh-show'
    Invoke-Goto 7 'visibility-visible-reset'
    if ([int]$view.GetClickIndex() -ne 0) { throw 'Fresh visibility show did not reset main ClickIndex' }
    $view.Next()
    Start-Sleep -Milliseconds 800
    Add-Record 'visibility-main-reveal' 7 -Screenshot | Out-Null
    Invoke-Object 7 'InitiallyHiddenTrigger'
    Add-Record 'visibility-visible-trigger' 7 -Screenshot | Out-Null

    Invoke-Goto 8 'video-auto-enter'
    Test-Media 8 'S8_VIDEO_AUTO-media' $true 'S8_EXIT'
    Invoke-Goto 9 'video-click-enter'
    Test-Media 9 'S9_VIDEO_CLICK-media' $false 'S9_EXIT'
    Invoke-Goto 10 'audio-auto-enter'
    Test-Media 10 'S10_AUDIO_AUTO-media' $true 'S10_EXIT'
    Invoke-Goto 11 'audio-click-enter'
    Test-Media 11 'S11_AUDIO_CLICK-media' $false 'S11_EXIT'
    if ([int]$view.CurrentShowPosition -ne 15) { Invoke-Goto 15 'media-exit-reference-recovery' }
    Invoke-Object 15 'FINAL_HOME'
    Add-Record 'media-home' 1 | Out-Null

    Invoke-Object 1 'MENU_LINKS'
    Add-Record 'links-enter' 12 | Out-Null
    Invoke-Object 12 'TEXT_LINK'
    Add-Record 'text-link' 13 | Out-Null
    Invoke-Object 13 'S13_previousslide'
    Add-Record 'relative-previous' 12 | Out-Null
    Invoke-Object 12 'IMAGE_LINK'
    Add-Record 'image-link' 1 | Out-Null
    Invoke-Object 1 'MENU_LINKS'
    Invoke-Object 12 'GroupedLink'
    Add-Record 'group-link' 15 | Out-Null
    Invoke-Object 15 'S15_lastslideviewed'
    Add-Record 'group-lastviewed' 12 | Out-Null
    Invoke-Object 12 'TransparentLink'
    Add-Record 'hidden-direct-link' 14 | Out-Null
    Invoke-Object 14 'HIDDEN_RETURN'
    Add-Record 'hidden-return' 1 | Out-Null
    Invoke-Object 1 'MENU_LINKS'
    Invoke-Object 12 'TEXT_LINK'
    Invoke-Object 13 'S13_firstslide'
    Add-Record 'relative-first' 1 | Out-Null
    Invoke-Goto 13 'relative-last-setup'
    Invoke-Object 13 'S13_lastslide'
    Add-Record 'relative-last' 15 | Out-Null
    Invoke-Goto 13 'relative-next-setup'
    Invoke-Object 13 'S13_nextslide'
    Add-Record 'relative-next-hidden-skipped' 15 | Out-Null
    Invoke-Object 15 'FINAL_SELF'
    Add-Record 'same-slide-link' 15 | Out-Null
    }
    $view.Exit()
    Start-Sleep -Milliseconds 500
    $outcome = 'PASS'
    Write-Output "NATIVE144_REFERENCE OK records=$($records.Count) audible_output=not_instrumented"
} catch {
    $failure = $_.Exception.Message
    Write-Output "NATIVE144_REFERENCE FAIL error=$failure stack=$($_.ScriptStackTrace)"
} finally {
    [pscustomobject]@{
        Schema = 1
        Mode = if ($RapidOnly) { 'rapid_only' } else { 'full' }
        Outcome = $outcome
        Error = $failure
        File = $File
        RuntimeCopy = $copy
        Sha256 = $sha256
        OriginalSha256AfterRun = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
        PowerPointVersion = if ($null -ne $ppt) { [string]$ppt.Version } else { '' }
        PowerPointBuild = if ($null -ne $ppt) { [string]$ppt.Build } else { '' }
        PowerPointPid = $script:pptPid
        AudibleOutputConfirmed = $false
        Limitations = @($limitations)
        Records = @($records)
    } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $OutDir 'native-integrated-reference.json') -Encoding UTF8
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($ownsApplication -and $null -ne $ppt) { try { $ppt.Quit() } catch {} }
    foreach ($object in @($view, $show, $pres, $ppt)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
if ($outcome -ne 'PASS') { exit 1 }
