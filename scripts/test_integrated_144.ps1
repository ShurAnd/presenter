param(
    [string]$ExePath = '',
    [string]$File = '',
    [string]$CoordinatesFile = '',
    [string]$SecondFile = '',
    [string]$OutDir = '',
    [string]$Routes = 'R0,R1,R2,R3,R4,R5',
    [ValidateRange(1, 65535)][int]$Port = 16144,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 240,
    [switch]$Smoke,
    [switch]$Standalone,
    [switch]$ConcurrentOnly,
    [switch]$MediaPhases
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $File) { $File = Join-Path $root 'review_packages\package144_input\Presentator_144_Integrated_Test.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $CoordinatesFile) { $CoordinatesFile = Join-Path (Split-Path -Parent $File) 'Presentator_144_coordinates.json' }
$CoordinatesFile = (Resolve-Path -LiteralPath $CoordinatesFile).Path
if (-not $SecondFile) { $SecondFile = Join-Path $root 'review_packages\package144_input\reference\Presentator_143_Clean_Navigation_Test.pptx' }
$SecondFile = (Resolve-Path -LiteralPath $SecondFile).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'target\package144-evidence\integrated-debug' }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop required' }
$coordinates = Get-Content -LiteralPath $CoordinatesFile -Raw -Encoding UTF8 | ConvertFrom-Json
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
if ($sha256 -ne [string]$coordinates.sha256) { throw 'PPTX SHA-256 does not match coordinates JSON' }
$secondSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $SecondFile).Hash.ToLowerInvariant()
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Integrated144Window {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool attachFlag);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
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
    public static IntPtr FindVisibleClass(uint wanted, string wantedClass) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var text = new StringBuilder(64); GetClassNameW(hwnd, text, 64);
            if (pid == wanted && IsWindowVisible(hwnd) && text.ToString() == wantedClass) { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public struct RECT { public int Left, Top, Right, Bottom; }
    public struct POINT { public int X, Y; }
}
'@
$profile = New-TestProfileName ('integrated144-' + (Get-Date -Format 'HHmmss') + '-' + $PID)
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$profile\presentator.log"
$agentProfiles = @("$profile-lab-agent-01", "$profile-lab-agent-02")
$ready = Join-Path $OutDir 'input.ready'
$done = Join-Path $OutDir 'input.done'
$stdout = Join-Path $OutDir 'controller.out.log'
$stderr = Join-Path $OutDir 'controller.err.log'
$controller = $null
$prepare = $null
$processes = @()
$nativeProcess = $null
$nativeProfile = ''
$nativeIndex = -1
$mediaBeforeRecovery = -1
$triggersBeforeRecovery = -1
$outcome = 'FAIL'
$failure = ''
$lastHandled = ''
function Read-Log([string]$Path) {
    $old = Join-Path (Split-Path -Parent $Path) 'presentator.old.log'
    $parts = @($old, $Path) | Where-Object { Test-Path -LiteralPath $_ }
    return (($parts | ForEach-Object { Get-Content -LiteralPath $_ -Raw -Encoding UTF8 }) -join "`n")
}
function Wait-Until([scriptblock]$Condition, [string]$Message, [int]$Seconds = 0) {
    if ($Seconds -le 0) { $Seconds = $TimeoutSeconds }
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $Condition) { return }
        if ($null -ne $controller -and $controller.HasExited) { throw "Controller exited before condition: $Message" }
        Start-Sleep -Milliseconds 25
    }
    throw $Message
}
function Close-Owned([System.Diagnostics.Process]$Process) {
    if ($null -eq $Process -or $Process.HasExited) { return }
    $Process.CloseMainWindow() | Out-Null
    if (-not $Process.WaitForExit(15000)) {
        $Process.Kill()
        $Process.WaitForExit(5000) | Out-Null
    }
}
function Get-Object([int]$Slide, [string]$Name) {
    $object = $coordinates.objects | Where-Object { $_.slide -eq $Slide -and $_.name -eq $Name } | Select-Object -First 1
    if ($null -eq $object) { throw "Coordinate object missing: slide=$Slide name=$Name" }
    return $object
}
function Save-Window([IntPtr]$Hwnd, [string]$Name) {
    $rect = [Integrated144Window+RECT]::new()
    if (-not [Integrated144Window]::GetWindowRect($Hwnd, [ref]$rect)) { throw "GetWindowRect failed for $Name" }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $bitmap.Save((Join-Path $OutDir ($Name + '.png')), [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bitmap.Dispose()
    }
}
function Enter-ControllerForeground {
    $controller.Refresh()
    $hwnd = $controller.MainWindowHandle
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Controller HWND unavailable' }
    foreach ($attempt in 1..10) {
        $currentThread = [Integrated144Window]::GetCurrentThreadId()
        $foreground = [Integrated144Window]::GetForegroundWindow()
        $ownerPid = [uint32]0
        $foregroundThread = [Integrated144Window]::GetWindowThreadProcessId($foreground, [ref]$ownerPid)
        $targetThread = [Integrated144Window]::GetWindowThreadProcessId($hwnd, [ref]$ownerPid)
        $attachForeground = $foregroundThread -ne 0 -and $foregroundThread -ne $currentThread -and [Integrated144Window]::AttachThreadInput($currentThread, $foregroundThread, $true)
        $attachTarget = $targetThread -ne 0 -and $targetThread -ne $currentThread -and $targetThread -ne $foregroundThread -and [Integrated144Window]::AttachThreadInput($currentThread, $targetThread, $true)
        try {
            [Integrated144Window]::ShowWindowAsync($hwnd, 9) | Out-Null
            [Integrated144Window]::BringWindowToTop($hwnd) | Out-Null
            [Integrated144Window]::AllowSetForegroundWindow([uint32]::MaxValue) | Out-Null
            [Integrated144Window]::SetWindowPos($hwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
            [Integrated144Window]::SetForegroundWindow($hwnd) | Out-Null
            [Integrated144Window]::SetActiveWindow($hwnd) | Out-Null
            [Integrated144Window]::SetFocus($hwnd) | Out-Null
        } finally {
            if ($attachTarget) { [Integrated144Window]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null }
            if ($attachForeground) { [Integrated144Window]::AttachThreadInput($currentThread, $foregroundThread, $false) | Out-Null }
        }
        Start-Sleep -Milliseconds 100
        if ([Integrated144Window]::GetForegroundWindow() -eq $hwnd) { return $hwnd }
    }
    throw "Controller foreground not confirmed: actual=$([Integrated144Window]::GetForegroundWindow()) expected=$hwnd"
}
function Get-ProbeRegions([string]$Token) {
    $log = Read-Log $controllerLog
    $marker = "INTEGRATED144_INPUT_READY token=$Token"
    Wait-Until {
        (Read-Log $controllerLog) -match [regex]::Escape($marker)
    } "Current input marker missing: $Token"
    [string]$log = Read-Log $controllerLog
    [int]$index = $log.LastIndexOf($marker)
    if ($index -lt 0) { throw "Current input marker disappeared: $Token" }
    $current = $log.Substring(0, $index)
    $regions = @()
    foreach ($match in [regex]::Matches($current, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $regions += ($match.Groups[1].Value | ConvertFrom-Json)
    }
    return $regions
}
function Get-DirectPoint($Regions, $Object, [string]$Mode) {
    for ($index = $Regions.Count - 1; $index -ge 0; $index -= 1) {
        $region = $Regions[$index]
        $regionSlide = if ($null -ne $region.slide_number) { [int]$region.slide_number } elseif ($null -ne $region.trigger) { [int]$region.trigger.slide_number } elseif ($null -ne $region.media) { [int]$region.media.slide_number } else { 0 }
        $nativeMatch = [regex]::Match([string]$region.target, '^unmatched:native=(\d+):')
        $regionShape = if ([int]$region.shape_id -ne 0) { [int]$region.shape_id } elseif ($nativeMatch.Success) { [int]$nativeMatch.Groups[1].Value } else { 0 }
        if ($regionSlide -ne [int]$Object.slide -or $regionShape -ne [int]$Object.shape_id) { continue }
        if ($Mode -notmatch 'negative' -and $region.matched -ne $true) { continue }
        if ($Mode -match 'media-before-check' -and [string]$region.target -notmatch 'playing=false:position_ms=0') {
            throw "On-click media started before input: $($region.target)"
        }
        return [Integrated144Window+POINT]@{ X = [int][Math]::Round($region.x); Y = [int][Math]::Round($region.y) }
    }
    return $null
}
function Get-SlideSamplePoint($Regions, [int]$Slide, [string]$Name) {
    $target = $coordinates.objects | Where-Object { $_.slide -eq $Slide -and $_.name -eq $Name } | Select-Object -First 1
    if ($null -eq $target) { throw "Negative target sample missing: $Name" }
    $anchorA = $null
    $anchorB = $null
    for ($index = $Regions.Count - 1; $index -ge 0; $index -= 1) {
        $region = $Regions[$index]
        if ([int]$region.slide_number -ne $Slide) { continue }
        if ($null -eq $anchorA -and [int]$region.shape_id -eq 3) { $anchorA = $region }
        if ($null -eq $anchorB -and [int]$region.shape_id -eq 6) { $anchorB = $region }
    }
    if ($null -eq $anchorA -or $null -eq $anchorB) { throw "DOM transform anchors missing on slide $Slide" }
    $objectA = $coordinates.objects | Where-Object { $_.slide -eq $Slide -and $_.shape_id -eq 3 } | Select-Object -First 1
    $objectB = $coordinates.objects | Where-Object { $_.slide -eq $Slide -and $_.shape_id -eq 6 } | Select-Object -First 1
    $width = ([double]$anchorB.x - [double]$anchorA.x) / ([double]$objectB.normalized[0] - [double]$objectA.normalized[0])
    if ($width -lt 100) { throw "Invalid slide transform width: $width" }
    $height = $width * 405.0 / 720.0
    $left = [double]$anchorA.x - [double]$objectA.normalized[0] * $width
    $top = [double]$anchorA.y - [double]$objectA.normalized[1] * $height
    return [Integrated144Window+POINT]@{
        X = [int][Math]::Round($left + [double]$target.normalized[0] * $width)
        Y = [int][Math]::Round($top + [double]$target.normalized[1] * $height)
    }
}
function Assert-NegativeTargetHidden([string]$Name, $Regions, $WindowRect, [string]$Screenshot) {
    $targetName = switch ($Name) {
        'OpaqueBlocker' { 'CoveredTarget' }
        'InitiallyHiddenTrigger' { 'HiddenTarget' }
        default { '' }
    }
    if (-not $targetName) { return }
    $point = Get-SlideSamplePoint $Regions 7 $targetName
    $x = $point.X - $WindowRect.Left
    $y = $point.Y - $WindowRect.Top
    $bitmap = [System.Drawing.Bitmap]::new((Resolve-Path -LiteralPath $Screenshot).Path)
    try {
        if ($x -lt 0 -or $y -lt 0 -or $x -ge $bitmap.Width -or $y -ge $bitmap.Height) { throw "Target sample outside screenshot: $x,$y" }
        $color = $bitmap.GetPixel($x, $y)
    } finally {
        $bitmap.Dispose()
    }
    if ($color.R -lt 248 -or $color.G -lt 248 -or $color.B -lt 248) {
        throw "Negative target became visible: $targetName rgb=$($color.R),$($color.G),$($color.B) sample=$($point.X),$($point.Y)"
    }
    Write-Output "INTEGRATED144_NEGATIVE_PIXEL target=$targetName hidden=true rgb=$($color.R),$($color.G),$($color.B)"
}
function Invoke-OoxmlClick([string]$Token, [int]$Slide, [string]$Name, [string]$Mode) {
    $object = Get-Object $Slide $Name
    $regions = Get-ProbeRegions $Token
    $point = Get-DirectPoint $regions $object $Mode
    $targetMethod = 'current_dom_rect'
    $hwnd = Enter-ControllerForeground
    if ($null -eq $point) { throw "Current DOM point missing for slide=$Slide name=$Name" }
    $rect = [Integrated144Window+RECT]::new()
    if (-not [Integrated144Window]::GetWindowRect($hwnd, [ref]$rect)) { throw 'Controller GetWindowRect failed' }
    if ($point.X -le $rect.Left -or $point.X -ge $rect.Right -or $point.Y -le $rect.Top -or $point.Y -ge $rect.Bottom) {
        throw "OOXML click outside current Controller: x=$($point.X) y=$($point.Y) rect=$($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom)"
    }
    $safe = ($Token -replace '[^A-Za-z0-9_.-]', '_')
    Save-Window $hwnd ($safe + '-before')
    if (-not [Integrated144Window]::SetCursorPos($point.X, $point.Y)) { throw 'SetCursorPos failed' }
    Start-Sleep -Milliseconds 100
    $cursor = [Integrated144Window+POINT]::new()
    [Integrated144Window]::GetCursorPos([ref]$cursor) | Out-Null
    if ($cursor.X -ne $point.X -or $cursor.Y -ne $point.Y) { throw "Cursor moved before click: $($cursor.X),$($cursor.Y)" }
    Wait-Until {
        if ([Integrated144Window]::GetForegroundWindow() -ne $hwnd) { Enter-ControllerForeground | Out-Null }
        Start-Sleep -Milliseconds 100
        return [Integrated144Window]::GetForegroundWindow() -eq $hwnd
    } "Controller foreground lost before click: actual=$([Integrated144Window]::GetForegroundWindow()) hwnd=$hwnd" 10
    $hit = [Integrated144Window]::WindowFromPoint($cursor)
    $rootHwnd = [Integrated144Window]::GetAncestor($hit, 2)
    $hitPid = [uint32]0
    $rootPid = [uint32]0
    [Integrated144Window]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
    [Integrated144Window]::GetWindowThreadProcessId($rootHwnd, [ref]$rootPid) | Out-Null
    if ($hit -eq [IntPtr]::Zero -or $rootHwnd -ne $hwnd -or $rootPid -ne $controller.Id) {
        throw "OOXML point belongs to another window: hit=$hit root=$rootHwnd hit_pid=$hitPid root_pid=$rootPid controller=$($controller.Id) hwnd=$hwnd"
    }
    $beforeLog = (Read-Log $controllerLog).Length
    [Integrated144Window]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Integrated144Window]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Write-Output "INTEGRATED144_PHYSICAL_CLICK token=$Token slide=$Slide name=$Name shape=$($object.shape_id) x=$($point.X) y=$($point.Y) hwnd=$hwnd hit=$hit hit_pid=$hitPid root_pid=$rootPid dpi=$([Integrated144Window]::GetDpiForWindow($hwnd)) mode=$Mode target_method=$targetMethod"
    if ($Mode -eq 'cancel') {
        Wait-Until {
            $log = Read-Log $controllerLog
            if ($log.Length -le $beforeLog) { return $false }
            return $log.Substring($beforeLog) -match 'HYPERLINK_ACTIVATION[^\r\n]*outcome=ConfirmationRequired'
        } 'External HTTPS did not request Controller confirmation' 30
        Save-Window $hwnd ($safe + '-confirmation')
        [Integrated144Window]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [Integrated144Window]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
    }
    Start-Sleep -Milliseconds 500
    Save-Window $hwnd ($safe + '-after')
    if ($Mode -match 'negative') {
        Assert-NegativeTargetHidden $Name $regions $rect (Join-Path $OutDir ($safe + '-after.png'))
    }
    [Integrated144Window]::SetWindowPos($hwnd, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
}
function Get-NativeContext([switch]$AllowClosed) {
    if (-not $nativeProfile) {
        $first = Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")
        $second = Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")
        $script:nativeIndex = if ($first -match 'COM_OPEN') { 0 } elseif ($second -match 'COM_OPEN') { 1 } else { -1 }
        if ($nativeIndex -lt 0) { throw 'Native COM_OPEN profile not found' }
        $script:nativeProfile = $agentProfiles[$nativeIndex]
        $script:nativeProcess = $processes[$nativeIndex]
    }
    $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
    $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
    if ($pidMatches.Count -eq 0) { throw 'Native PowerPoint PID missing' }
    $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
    $hwnd = [Integrated144Window]::FindSlideShow($pptPid)
    if ($hwnd -eq [IntPtr]::Zero -and -not $AllowClosed) { throw "Native screenClass missing for PID $pptPid" }
    return [pscustomobject]@{ Profile = $nativeProfile; Log = $nativeLog; Pid = $pptPid; Hwnd = $hwnd }
}
function Enter-NativeForeground([IntPtr]$Hwnd) {
    [Integrated144Window]::ShowWindowAsync($Hwnd, 9) | Out-Null
    [Integrated144Window]::BringWindowToTop($Hwnd) | Out-Null
    foreach ($attempt in 1..10) {
        [Integrated144Window]::SetForegroundWindow($Hwnd) | Out-Null
        [Integrated144Window]::SetActiveWindow($Hwnd) | Out-Null
        Start-Sleep -Milliseconds 100
        if ([Integrated144Window]::GetForegroundWindow() -eq $Hwnd) { return }
    }
    throw "Native foreground not confirmed: actual=$([Integrated144Window]::GetForegroundWindow()) expected=$Hwnd"
}
function Prepare-Chairman {
    $context = Get-NativeContext
    Enter-NativeForeground $context.Hwnd
    $logPath = Join-Path $profileRoot "$($context.Profile)\presentator.log"
    try {
        Wait-Until {
            Enter-NativeForeground $context.Hwnd
            $log = Read-Log $logPath
            $preparing = $log.LastIndexOf('CHAIRMAN_INPUT_PREPARING', [StringComparison]::Ordinal)
            $readyAt = $log.LastIndexOf('CHAIRMAN_INPUT_READY', [StringComparison]::Ordinal)
            $fallbackAt = $log.LastIndexOf('CHAIRMAN_INPUT_FALLBACK', [StringComparison]::Ordinal)
            if ($fallbackAt -gt $readyAt) { throw 'Native Chairman explicit input fallback' }
            return $readyAt -ge 0 -and $readyAt -gt $preparing -and $log.Substring($readyAt) -match '^CHAIRMAN_INPUT_READY[^\r\n]*mode=explicit'
        } 'Native Chairman explicit hotkeys not ready' 30
    } catch {
        $log = Read-Log $logPath
        $recent = ($log -split "`r?`n" | Where-Object { $_ -match 'CHAIRMAN_INPUT|HOTKEY_' } | Select-Object -Last 12) -join ' | '
        throw "Chairman readiness failed: foreground=$([Integrated144Window]::GetForegroundWindow()) managed=$($context.Hwnd) pid=$($context.Pid) recent=$recent"
    }
    Write-Output "INTEGRATED144_CHAIRMAN_READY profile=$($context.Profile) pid=$($context.Pid) hwnd=$($context.Hwnd) mode=explicit"
}
function Invoke-NativeKey([string]$Action) {
    Prepare-Chairman
    $context = Get-NativeContext
    Enter-NativeForeground $context.Hwnd
    $key = if ($Action -eq 'previous') { 0x25 } else { 0x27 }
    [Integrated144Window]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Integrated144Window]::keybd_event([byte]$key, 0, 2, [UIntPtr]::Zero)
    Write-Output "INTEGRATED144_NATIVE_KEY action=$Action pid=$($context.Pid) hwnd=$($context.Hwnd) foreground=$([Integrated144Window]::GetForegroundWindow())"
}
function Set-NativePointer($Context, $Source) {
    $app = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application')
    $window = $null
    $windows = $app.SlideShowWindows
    $handles = @()
    for ($index = 1; $index -le [int]$windows.Count; $index += 1) {
        $candidate = $windows.Item($index)
        $handles += [string][int64]$candidate.HWND
        if ([int64]$candidate.HWND -eq [int64]$Context.Hwnd) { $window = $candidate; break }
        if ([int]$candidate.View.Slide.SlideId -ne [int]$Source.persistent_slide_id -or [int]$candidate.View.CurrentShowPosition -ne [int]$Source.slide) { continue }
        $sourcePath = [string]$candidate.Presentation.FullName
        if (-not (Test-Path -LiteralPath $sourcePath)) { continue }
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath $sourcePath).Hash.ToLowerInvariant() -ne $sha256) { continue }
        if ($null -ne $window) { throw 'PowerPoint pointer identity is ambiguous' }
        $window = $candidate
    }
    if ($null -eq $window) { throw "PowerPoint SlideShowWindow not found for HWND=$($Context.Hwnd); count=$($windows.Count); handles=$($handles -join ',')" }
    $previous = [int]$window.View.PointerType
    $window.View.PointerType = 4
    if ([int]$window.View.PointerType -ne 4) { throw 'Native PointerType=4 was not confirmed' }
    return [pscustomobject]@{ Window = $window; Previous = $previous }
}
function Invoke-NativeLink {
    Prepare-Chairman
    $context = Get-NativeContext
    Enter-NativeForeground $context.Hwnd
    $object = Get-Object 1 'MENU_ANIM'
    $rect = [Integrated144Window+RECT]::new()
    if (-not [Integrated144Window]::GetWindowRect($context.Hwnd, [ref]$rect)) { throw 'Native GetWindowRect failed' }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    if ([Math]::Abs($width / [double]$height - 16.0 / 9.0) -gt 0.02) { throw "Native full slide aspect mismatch: $width x $height" }
    $x = [int][Math]::Round($rect.Left + [double]$object.normalized[0] * $width)
    $y = [int][Math]::Round($rect.Top + [double]$object.normalized[1] * $height)
    Save-Window $context.Hwnd 'native-chairman-link-before'
    [Integrated144Window]::SetCursorPos($x, $y) | Out-Null
    Start-Sleep -Milliseconds 100
    $hit = [Integrated144Window]::WindowFromPoint([Integrated144Window+POINT]@{ X = $x; Y = $y })
    $hitPid = [uint32]0
    [Integrated144Window]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
    if ($hit -eq [IntPtr]::Zero -or $hitPid -ne $context.Pid) { throw "Native hyperlink point belongs to another process: $hitPid" }
    $pointer = Set-NativePointer $context $object
    try {
        [Integrated144Window]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [Integrated144Window]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    } finally {
        $pointer.Window.View.PointerType = $pointer.Previous
    }
    Start-Sleep -Milliseconds 500
    Save-Window $context.Hwnd 'native-chairman-link-after'
    Write-Output "INTEGRATED144_NATIVE_LINK name=MENU_ANIM x=$x y=$y pid=$($context.Pid) hwnd=$($context.Hwnd) real_input=true"
}
function Stop-Native {
    $context = Get-NativeContext
    $nativeLog = Read-Log (Join-Path $profileRoot "$($context.Profile)\presentator.log")
    $script:mediaBeforeRecovery = [regex]::Matches($nativeLog, 'MEDIA_ACCEPTED').Count
    $script:triggersBeforeRecovery = [regex]::Matches($nativeLog, 'NATIVE_TRIGGER_EXECUTED').Count
    Write-Output "INTEGRATED144_NATIVE_STOP profile=$($context.Profile) media_before=$mediaBeforeRecovery triggers_before=$triggersBeforeRecovery"
    Close-Owned $nativeProcess
}
function Start-Native {
    if ($nativeIndex -lt 0) { throw 'Native index unknown before restart' }
    $script:nativeProcess = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'agent', '--profile', $agentProfiles[$nativeIndex], '--auto-connect', '--lab'
    ) -PassThru
    $script:processes += $nativeProcess
    Write-Output "INTEGRATED144_NATIVE_START profile=$($agentProfiles[$nativeIndex]) pid=$($nativeProcess.Id)"
}
function Assert-Recovery {
    $log = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
    $media = [regex]::Matches($log, 'MEDIA_ACCEPTED').Count
    $triggers = [regex]::Matches($log, 'NATIVE_TRIGGER_EXECUTED').Count
    if ($mediaBeforeRecovery -lt 0 -or $triggersBeforeRecovery -lt 0) { throw 'Recovery baseline missing' }
    if ($media -ne $mediaBeforeRecovery -or $triggers -ne $triggersBeforeRecovery) {
        throw "Recovery replayed interactive actions: media=$media/$mediaBeforeRecovery triggers=$triggers/$triggersBeforeRecovery"
    }
    Write-Output "INTEGRATED144_RECOVERY_ASSERT media=$media triggers=$triggers stale_replay=false"
}
function Assert-MediaLog {
    $log = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
    foreach ($slide in 8..11) {
        if ($log -notmatch "MEDIA_ACCEPTED[^\r\n]*slide=$slide[^\r\n]*control=Stop") { throw "Native Stop command missing on slide $slide" }
        if ($log -notmatch "MEDIA_ACCEPTED[^\r\n]*slide=$slide[^\r\n]*control=Restart") { throw "Native Restart command missing on slide $slide" }
        if ($log -notmatch "MEDIA_STATUS slide=Some\($slide\)[^\r\n]*state=Some\(Stopped\)") { throw "Native Stopped state missing on slide $slide" }
        if ($log -notmatch "MEDIA_STATUS slide=Some\($slide\)[^\r\n]*state=Some\(Playing\)") { throw "Native Playing state missing on slide $slide" }
    }
    if ($log -notmatch 'MEDIA_MUTE_READBACK[^\r\n]*slide=10[^\r\n]*muted=true' -or
        $log -notmatch 'MEDIA_MUTE_READBACK[^\r\n]*slide=10[^\r\n]*muted=false') {
        throw 'Native MediaFormat.Muted readback missing on slide 10'
    }
    Write-Output 'INTEGRATED144_NATIVE_MEDIA_ASSERT stop=true restart=true playing_readback=true mute_readback=true slides=8,9,10,11'
}
$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_SECOND_FILE = $SecondFile
$env:PRESENTATOR_PROBE_INTEGRATED = '1'
$env:PRESENTATOR_PROBE_INTEGRATED_ROUTES = $Routes
$env:PRESENTATOR_PROBE_CHAIRMAN_READY = $ready
$env:PRESENTATOR_PROBE_CHAIRMAN_DONE = $done
$env:PRESENTATOR_PROBE_CHAIRMAN_CLEAN = '1'
$env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '100'
if ($Smoke) { $env:PRESENTATOR_PROBE_INTEGRATED_SMOKE = '1' }
if ($ConcurrentOnly) { $env:PRESENTATOR_PROBE_INTEGRATED_CONCURRENT_ONLY = '1' }
if ($MediaPhases) { $env:PRESENTATOR_PROBE_INTEGRATED_PHASES = '1' }
if (-not $Standalone) { $env:PRESENTATOR_PROBE_REAL_AGENTS = '1' }
try {
    if (-not $Standalone) {
        $prepare = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'controller', '--profile', $profile,
            '--lab', '--lab-agents', '2', '--lab-port', "$Port", '--lab-prepare-only'
        ) -PassThru
        if (-not $prepare.WaitForExit($TimeoutSeconds * 1000)) { throw 'Lab preparation timeout' }
        if ($prepare.ExitCode -ne 0) { throw "Lab preparation failed: $($prepare.ExitCode)" }
        $prepare = $null
    }
    $controller = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $profile, '--embedded-player-probe'
    ) -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    if (-not $Standalone) {
        Start-Sleep -Milliseconds 700
        foreach ($agentProfile in $agentProfiles) {
            $agent = Start-Process -FilePath $ExePath -ArgumentList @(
                '--mode', 'agent', '--profile', $agentProfile, '--auto-connect', '--lab'
            ) -PassThru
            $processes += $agent
        }
    }
    while (-not $controller.HasExited) {
        if (Test-Path -LiteralPath $ready) {
            $token = (Get-Content -LiteralPath $ready -Raw -Encoding ASCII).Trim()
            if ($token -and $token -ne $lastHandled) {
                $parts = $token.Split(':')
                if ($parts.Count -eq 2 -and $parts[1] -in @('next', 'previous')) {
                    Invoke-NativeKey $parts[1]
                } elseif ($parts.Count -eq 2 -and $parts[1] -eq 'hyperlink') {
                    Invoke-NativeLink
                } elseif ($parts.Count -eq 3 -and $parts[0] -eq 'runtime' -and $parts[1] -eq 'capture') {
                    $controllerHwnd = Enter-ControllerForeground
                    Save-Window $controllerHwnd ($parts[2] + '-operator')
                    $runtimeWindows = @()
                    if ($parts[2] -notmatch '^(scene|video)-') {
                        $runtimeNative = Get-NativeContext
                        $runtimeWindows = @($runtimeNative.Hwnd)
                    } else {
                        foreach ($owned in $processes) {
                            foreach ($class in @('PresentatorAgentNativeStage', 'PresentatorVideo')) {
                                $runtimeHwnd = [Integrated144Window]::FindVisibleClass([uint32]$owned.Id, $class)
                                if ($runtimeHwnd -ne [IntPtr]::Zero) { $runtimeWindows += $runtimeHwnd }
                            }
                        }
                    }
                    if ($runtimeWindows.Count -eq 0 -or $runtimeWindows[0] -eq [IntPtr]::Zero) { throw "Owned Agent stage not found for $($parts[2])" }
                    for ($index = 0; $index -lt $runtimeWindows.Count; $index++) {
                        $runtimeHwnd = $runtimeWindows[$index]
                        [Integrated144Window]::ShowWindowAsync($runtimeHwnd, 9) | Out-Null
                        [Integrated144Window]::SetWindowPos($runtimeHwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
                        Start-Sleep -Milliseconds 150
                        $suffix = if ($index -eq 0) { '-native' } else { "-native-$($index + 1)" }
                        Save-Window $runtimeHwnd ($parts[2] + $suffix)
                        [Integrated144Window]::SetWindowPos($runtimeHwnd, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
                    }
                    Write-Output "RUNTIME1443_CAPTURE name=$($parts[2]) operator_native=true count=$($runtimeWindows.Count)"
                } elseif ($parts.Count -ge 3 -and $parts[0] -eq 'integrated') {
                    $action = $parts[2]
                    if ($action -eq 'click') {
                        Invoke-OoxmlClick $token ([int]$parts[3]) $parts[4] $(if ($parts.Count -gt 5) { $parts[5] } else { '' })
                    } elseif ($action -eq 'capture') {
                        if ($parts[3] -like 'media-*') {
                            $regions = Get-ProbeRegions $token
                            $media = $regions | Where-Object {
                                $null -ne $_.media -and [int]$_.media.slide_number -eq 8 -and $_.matched -eq $true
                            } | Select-Object -Last 1
                            if ($null -eq $media -or [string]$media.target -notmatch 'playing=true:position_ms=([1-9]\d*)') {
                                throw "Media phase is not playing at the current position: $($media.target)"
                            }
                            Write-Output "INTEGRATED144_MEDIA_PHASE name=$($parts[3]) slide=8 position_ms=$($Matches[1])"
                        }
                        $hwnd = Enter-ControllerForeground
                        Save-Window $hwnd ($parts[3] + '-' + $parts[1])
                    } elseif ($action -eq 'prepare-chairman') {
                        Prepare-Chairman
                    } elseif ($action -eq 'native-stop') {
                        Stop-Native
                    } elseif ($action -eq 'native-start') {
                        Start-Native
                    } elseif ($action -eq 'assert-local-media-muted') {
                        $mediaSlide = [int]$parts[3]
                        $expectedMuted = $parts[4]
                        $regions = Get-ProbeRegions $token
                        $mediaRecord = $null
                        for ($index = $regions.Count - 1; $index -ge 0; $index -= 1) {
                            if ($null -ne $regions[$index].media -and [int]$regions[$index].media.slide_number -eq $mediaSlide) {
                                $mediaRecord = $regions[$index]
                                break
                            }
                        }
                        if ($null -eq $mediaRecord) { throw "Current media record missing on slide $mediaSlide" }
                        if ([string]$mediaRecord.target -notmatch "muted=$expectedMuted") {
                            throw "Scoped Native mute changed local OOXML state: $($mediaRecord.target) expected_muted=$expectedMuted"
                        }
                        Write-Output "INTEGRATED144_LOCAL_MUTE slide=$mediaSlide muted=$expectedMuted independent=true"
                    } elseif ($action -eq 'assert-media-stopped') {
                        $mediaSlide = [int]$parts[3]
                        $regions = Get-ProbeRegions $token
                        $mediaRecord = $null
                        for ($index = $regions.Count - 1; $index -ge 0; $index -= 1) {
                            if ($null -ne $regions[$index].media -and [int]$regions[$index].media.slide_number -eq $mediaSlide) {
                                $mediaRecord = $regions[$index]
                                break
                            }
                        }
                        if ($null -eq $mediaRecord) { throw "Current media record missing on slide $mediaSlide" }
                        if ([string]$mediaRecord.target -notmatch 'playing=false:position_ms=0') {
                            throw "LastViewed Auto media mismatch on slide ${mediaSlide}: $($mediaRecord.target); PowerPoint reference=Stopped/0"
                        }
                        Write-Output "INTEGRATED144_LASTVIEWED_MEDIA slide=$mediaSlide playing=false position_ms=0 reference_match=true"
                    } elseif ($action -eq 'assert-recovery') {
                        Assert-Recovery
                    } else {
                        throw "Unknown integrated action: $token"
                    }
                } else {
                    throw "Unknown integrated token: $token"
                }
                Set-Content -LiteralPath $done -Value $token -Encoding ASCII
                $lastHandled = $token
            }
        }
        Start-Sleep -Milliseconds 20
    }
    $controller.WaitForExit()
    $log = Read-Log $controllerLog
    if (($null -ne $controller.ExitCode -and $controller.ExitCode -ne 0) -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK kind=') {
        $match = [regex]::Match($log, 'EMBEDDED_PLAYER_PROBE FAIL: ([^\r\n]+)')
        $detail = if ($match.Success) { $match.Groups[1].Value } else { 'terminal OK marker missing' }
        if ($detail.Length -gt 600) { $detail = $detail.Substring(0, 600) }
        throw "Integrated probe failed: $detail; exit=$($controller.ExitCode)"
    }
    foreach ($route in ([string]$Routes -split '[,\s]+')) {
        if ($route -and $route -ne 'SWITCH' -and $log -notmatch ('INTEGRATED144_ROUTE ' + [regex]::Escape($route) + ' pass')) {
            throw "Integrated route did not pass: $route"
        }
    }
    if ($env:PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE) {
        if ($log -notmatch 'EMBEDDED_PLAYER_PROBE DIRECT_SWITCH close_second=true reopen_first=true') {
            throw 'Direct PPTX-to-video switch lifecycle missing'
        }
    } elseif ($log -notmatch 'EMBEDDED_PLAYER_PROBE MATERIAL_SWITCH A_B_A closed=true') {
        throw 'A-B-A lifecycle missing'
    }
    if ($File -match '\.pptx$' -and $log -notmatch 'INTEGRATED144_STATIC_PREVIEW slide=2 presented=true') { throw 'Static preview after Close missing' }
    if (-not $Standalone -and $File -match '\.pptx$') {
        Get-NativeContext -AllowClosed | Out-Null
        $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
        $rasterIndex = if ($nativeIndex -eq 0) { 1 } else { 0 }
        $rasterLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[$rasterIndex])\presentator.log")
        if ($nativeLog -match 'CHAIRMAN_INPUT_FALLBACK') { throw 'Native Chairman explicit registration failed' }
        if ($Routes -match 'R0' -and $nativeLog -notmatch 'HOTKEY_REGISTRATION mask=0 grab=false active=false') { throw 'Chairman hotkeys were not released' }
        if ($rasterLog -match 'MEDIA_ACCEPTED|NATIVE_TRIGGER_EXECUTED') { throw 'Raster received interactive Native actions' }
        if ($Routes -match 'R3') { Assert-MediaLog }
    }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant() -ne $sha256) { throw 'Original fixture changed' }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $SecondFile).Hash.ToLowerInvariant() -ne $secondSha256) { throw 'Reference Clean fixture changed' }
    $outcome = 'PASS'
    Write-Output "INTEGRATED144_LAB OK profile=$profile routes=$Routes agents=$(if ($Standalone) { 0 } else { 2 }) smoke=$Smoke evidence=$OutDir"
} catch {
    $failure = $_.Exception.Message
    if ($null -ne $controller -and -not $controller.HasExited) {
        try {
            $failureHwnd = Enter-ControllerForeground
            Save-Window $failureHwnd 'failure-controller'
        } catch {
            Write-Output "INTEGRATED144_FAILURE_SCREENSHOT error=$($_.Exception.Message)"
        }
    }
    Write-Output "INTEGRATED144_LAB FAIL error=$failure stack=$($_.ScriptStackTrace)"
} finally {
    [pscustomobject]@{
        Schema = 1
        Outcome = $outcome
        Error = $failure
        Profile = $profile
        Routes = $Routes
        Standalone = $Standalone.IsPresent
        Smoke = $Smoke.IsPresent
        ExePath = $ExePath
        File = $File
        Sha256 = $sha256
        OriginalSha256AfterRun = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
        SecondFile = $SecondFile
        SecondSha256 = $secondSha256
        ControllerLog = $controllerLog
        ControllerLogArchive = Join-Path (Split-Path -Parent $controllerLog) 'presentator.old.log'
        AgentProfiles = if ($Standalone) { @() } else { @($agentProfiles) }
        Evidence = $OutDir
        Timestamp = [DateTimeOffset]::Now.ToString('o')
    } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $OutDir 'result.json') -Encoding UTF8
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    foreach ($name in @(
        'PRESENTATOR_PROBE_FILE', 'PRESENTATOR_PROBE_SECOND_FILE', 'PRESENTATOR_PROBE_INTEGRATED',
        'PRESENTATOR_PROBE_INTEGRATED_ROUTES', 'PRESENTATOR_PROBE_INTEGRATED_SMOKE',
        'PRESENTATOR_PROBE_INTEGRATED_CONCURRENT_ONLY', 'PRESENTATOR_PROBE_INTEGRATED_PHASES',
        'PRESENTATOR_PROBE_REAL_AGENTS', 'PRESENTATOR_PROBE_CHAIRMAN_READY', 'PRESENTATOR_PROBE_CHAIRMAN_DONE',
        'PRESENTATOR_PROBE_CHAIRMAN_CLEAN', 'PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT', 'PRESENTATOR_PROBE_HOLD_MS',
        'PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE', 'PRESENTATOR_PROBE_RUNTIME_STABILITY',
        'PRESENTATOR_PROBE_RESYNC', 'PRESENTATOR_PROBE_SCENES', 'PRESENTATOR_PROBE_AUDIO',
        'PRESENTATOR_PROBE_REPEATED_CLOSE'
    )) { Remove-Item ("Env:" + $name) -ErrorAction SilentlyContinue }
}
if ($outcome -ne 'PASS') { exit 1 }
