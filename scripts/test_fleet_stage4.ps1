#Requires -Version 5.1
<#
Real Windows/PowerPoint smoke test for Fleet stage 4 (remote Open/Close).
Run only on a test desktop with an interactive session and Microsoft PowerPoint.
The script closes only processes it started and never kills foreign PowerPoint.

Automated here: one real Agent and one real PowerPoint process, two materials,
repeated open/close, replacement, close immediately after open, best-effort
close during Starting, repeated Close, five cycles, Agent shutdown during Shown.
Network loss, Controller restart with a surviving independent Agent, cache
clearing through the UI and multi-device tests require a separate session or a
different topology; they are printed as SKIP, never as PASS.

Exit code 0 only when every executed check passed.
#>
param(
    [string]$Exe = '',
    [ValidateRange(1, 65535)][int]$Port = 15912,
    [ValidateRange(10, 300)][int]$TimeoutSeconds = 180,
    [switch]$KeepProfiles,
    [switch]$SkipComSlideCheck,
    [switch]$Stage5
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if ([string]::IsNullOrWhiteSpace($Exe)) { $Exe = Join-Path $root 'target\release\presentator.exe' }
$fixtureA = Join-Path $root 'tests\fixtures\stage12_three_slides.pptx'
foreach ($path in @($Exe, $fixtureA)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Required file is missing: $path" }
}
if (@(Get-Process -Name POWERPNT -ErrorAction SilentlyContinue).Count -ne 0) {
    throw 'Close all PowerPoint processes before this test. The script will not close foreign documents.'
}
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Stage4Window {
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, System.UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr hwnd, ref POINT point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, System.Text.StringBuilder name, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string className, string windowName);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, IntPtr processId);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool attachFlag);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, System.UIntPtr wparam, System.UIntPtr lparam);
    public struct RECT { public int Left, Top, Right, Bottom; }
    public struct POINT { public int X, Y; }
}
'@

$suffix = (Get-Date -Format 'HHmmss') + '-' + $PID
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$screenshots = Join-Path $root 'docs\screenshots'
New-Item -ItemType Directory -Force -Path $screenshots | Out-Null
$tempB = Join-Path $env:TEMP "presentator-stage4-b-$suffix.pptx"

function New-FixtureB([string]$source, [string]$target) {
    Copy-Item -LiteralPath $source -Destination $target -Force
    $zip = [System.IO.Compression.ZipFile]::Open($target, [System.IO.Compression.ZipArchiveMode]::Update)
    try {
        $entry = $zip.GetEntry('ppt/presentation.xml')
        if ($null -eq $entry) { throw 'Cannot create fixture B: ppt/presentation.xml is missing' }
        $reader = New-Object System.IO.StreamReader($entry.Open())
        $xml = $reader.ReadToEnd()
        $reader.Dispose()
        $marker = "<!-- presentator stage4 replacement $suffix -->"
        if (-not $xml.Contains('</p:presentation>')) { throw 'Cannot create fixture B: unexpected presentation.xml' }
        $xml = $xml.Replace('</p:presentation>', "$marker</p:presentation>")
        $entry.Delete()
        $newEntry = $zip.CreateEntry('ppt/presentation.xml')
        $writer = New-Object System.IO.StreamWriter($newEntry.Open())
        $writer.Write($xml)
        $writer.Dispose()
    } finally { $zip.Dispose() }
}
New-FixtureB $fixtureA $tempB

function Get-UiText([int[]]$codes) { return -join ($codes | ForEach-Object { [char]$_ }) }
$openButton = Get-UiText @(0x417,0x430,0x43F,0x443,0x441,0x442,0x438,0x442,0x44C,0x20,0x433,0x440,0x443,0x43F,0x43F,0x443)
$closeButton = Get-UiText @(0x417,0x430,0x43A,0x440,0x44B,0x442,0x44C,0x20,0x433,0x440,0x443,0x43F,0x43F,0x443)
$targetPanel = Get-UiText @(0x426,0x435,0x43B,0x438,0x20,0x43F,0x43E,0x43A,0x430,0x437,0x430)
$selectAllAgents = Get-UiText @(0x412,0x44B,0x431,0x440,0x430,0x442,0x44C,0x20,0x432,0x441,0x435,0x445) + ' Agent'
$synchronizeButton = Get-UiText @(0x421,0x438,0x43D,0x445,0x440,0x43E,0x43D,0x438,0x437,0x438,0x440,0x43E,0x432,0x430,0x442,0x44C)
$nextButton = (Get-UiText @(0x412,0x43F,0x435,0x440,0x451,0x434,0x20,0x25B6))
$prevButton = (Get-UiText @(0x25C0,0x20,0x41D,0x430,0x437,0x430,0x434))
# PowerShell 5.1 reads this script as ASCII; UI text is built from code points.
$itemA = [System.IO.Path]::GetFileName($fixtureA)
$itemB = [System.IO.Path]::GetFileName($tempB)
# Agent opens the verified cache object objects/<sha>.<ext>; PowerPoint reports
# that cache name, not the original Controller file name.
$docA = (Get-FileHash -LiteralPath $fixtureA -Algorithm SHA256).Hash.ToLowerInvariant() + '.pptx'
$docB = (Get-FileHash -LiteralPath $tempB -Algorithm SHA256).Hash.ToLowerInvariant() + '.pptx'

function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Encoding UTF8 -Raw }
    return ''
}
function Get-LogLines([string]$path) {
    if (Test-Path -LiteralPath $path) { return @(Get-Content -LiteralPath $path -Encoding UTF8) }
    return @()
}
function Get-LogMark([string]$path) { return (Get-LogLines $path).Count }
function Wait-LogAfter([string]$path, [int]$mark, [string]$pattern, [string]$what) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $lines = Get-LogLines $path
        $tail = ($lines | Select-Object -Skip $mark) -join "`n"
        if ($tail -match $pattern) { return }
        Start-Sleep -Milliseconds 200
    }
    $lines = Get-LogLines $path
    $sample = ($lines | Select-Object -Last 4) -join "`n"
    throw "Timeout waiting for ${what}. mark=$mark count=$($lines.Count). Log: $path`n$sample"
}
function Wait-Log([string]$path, [string]$pattern, [string]$what) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if ((Read-Log $path) -match $pattern) { return }
        Start-Sleep -Milliseconds 200
    }
    throw "Timeout waiting for ${what}. Log: $path"
}
$script:lastOpenButtonY = $null
function Get-BlueButtonCenter([System.Diagnostics.Process]$process) {
    $process.Refresh()
    $rect = [Stage4Window+RECT]::new()
    if (-not [Stage4Window]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { return $null }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    $bitmap = [System.Drawing.Bitmap]::new($width, $height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $minX = $width; $maxX = 0; $minY = $height; $maxY = 0
    for ($y = [int]($height * 0.6); $y -lt $height; $y++) {
        for ($x = [int]($width * 0.6); $x -lt $width; $x++) {
            $c = $bitmap.GetPixel($x, $y)
            if ($c.B -gt 150 -and $c.B -gt ($c.R + 40) -and $c.B -gt ($c.G + 20)) {
                if ($x -lt $minX) { $minX = $x }
                if ($x -gt $maxX) { $maxX = $x }
                if ($y -lt $minY) { $minY = $y }
                if ($y -gt $maxY) { $maxY = $y }
            }
        }
    }
    $bitmap.Dispose()
    if ($maxX -le 0) { return $null }
    $script:lastOpenButtonY = $rect.Top + [int](($minY + $maxY) / 2)
    return @{
        X = $rect.Left + [int](($minX + $maxX) / 2)
        Y = $rect.Top + [int](($minY + $maxY) / 2)
        Left = $rect.Left
        Top = $rect.Top
        Width = $width
        Height = $height
    }
}
function Invoke-Button([int]$processId, [string]$name) {
    $processCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId)
    $nameCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $name)
    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $windows = $root.FindAll([System.Windows.Automation.TreeScope]::Children, $processCondition)
    $targetRect = $null
    foreach ($window in $windows) {
        $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $nameCondition)
        foreach ($item in $items) {
            try {
                $pattern = $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
                if ($null -ne $pattern) {
                    $pattern.Invoke()
                    return
                }
            } catch { }
            $rect = $item.Current.BoundingRectangle
            if ($null -ne $rect -and $rect.Width -gt 1 -and $rect.Height -gt 1) {
                $targetRect = $rect
                break
            }
        }
        if ($null -ne $targetRect) { break }
    }
    $process = Get-Process -Id $processId -ErrorAction Stop
    $rect = [Stage4Window+RECT]::new()
    if (-not [Stage4Window]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed for button fallback' }
    Focus-Window $process
    if ($null -ne $targetRect) {
        $x = [int]($targetRect.Left + $targetRect.Width / 2)
        $y = [int]($targetRect.Top + $targetRect.Height / 2)
        Write-Host "UI Automation element '$name' found; clicking its bounding rectangle"
    } else {
        if ($name -eq $openButton) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.781)
            $fraction = if ($script:groupStarted) { 0.815 } else { 0.875 }
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * $fraction)
            Write-Host "Remote Open fallback at ($x,$y)"
        } elseif ($name -eq $closeButton) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.915)
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * 0.815)
        } elseif ($name -eq $targetPanel) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.25)
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * 0.234)
        } elseif ($name -eq $selectAllAgents) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.25)
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * 0.350)
        } elseif ($name -eq $synchronizeButton) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.307)
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * 0.571)
        } elseif ($name -eq $nextButton -or $name -eq $prevButton) {
            $fraction = if ($name -eq $nextButton) { 0.340 } else { 0.260 }
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * $fraction)
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * 0.815)
        } elseif ($name -eq $itemA) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.50)
            $fraction = if ($script:targetsReady) { 0.315 } else { 0.240 }
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * $fraction)
        } elseif ($name -eq $itemB) {
            $x = $rect.Left + [int](($rect.Right - $rect.Left) * 0.50)
            $fraction = if ($script:targetsReady) { 0.385 } else { 0.310 }
            $y = $rect.Top + [int](($rect.Bottom - $rect.Top) * $fraction)
        } else {
            throw "No coordinate fallback for button: $name"
        }
        Write-Host "UI Automation element '$name' is unavailable; window=($($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom)) click=($x,$y)"
    }
    $clicks = 1
    for ($click = 0; $click -lt $clicks; $click++) {
        Click-Window $process.MainWindowHandle $x $y
        Start-Sleep -Milliseconds 250
    }
}
function Click-Window([IntPtr]$hwnd, [int]$screenX, [int]$screenY) {
    [Stage4Window]::SetWindowPos($hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x0001 -bor 0x0002 -bor 0x0040) | Out-Null
    [Stage4Window]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 120
    $screenPoint = [Stage4Window+POINT]::new()
    $screenPoint.X = $screenX
    $screenPoint.Y = $screenY
    $under = [Stage4Window]::WindowFromPoint($screenPoint)
    if ($under -eq $hwnd) {
        [Stage4Window]::SetCursorPos($screenX, $screenY) | Out-Null
        Start-Sleep -Milliseconds 80
        [Stage4Window]::mouse_event(2, 0, 0, 0, [System.UIntPtr]::Zero)
        Start-Sleep -Milliseconds 120
        [Stage4Window]::mouse_event(4, 0, 0, 0, [System.UIntPtr]::Zero)
    } else {
        Write-Host "Window under click is $under, not $hwnd; sending window message"
        $point = [Stage4Window+POINT]::new()
        $point.X = $screenX
        $point.Y = $screenY
        if (-not [Stage4Window]::ScreenToClient($hwnd, [ref]$point)) { throw 'ScreenToClient failed' }
        $lparam = [System.UIntPtr]::new([uint64]((($point.Y -band 0xFFFF) -shl 16) -bor ($point.X -band 0xFFFF)))
        [Stage4Window]::PostMessage($hwnd, 0x0200, [System.UIntPtr]::Zero, $lparam) | Out-Null
        Start-Sleep -Milliseconds 80
        [Stage4Window]::PostMessage($hwnd, 0x0201, [System.UIntPtr]::new(1), $lparam) | Out-Null
        Start-Sleep -Milliseconds 120
        [Stage4Window]::PostMessage($hwnd, 0x0202, [System.UIntPtr]::Zero, $lparam) | Out-Null
    }
    Start-Sleep -Milliseconds 150
}
function Focus-Window([System.Diagnostics.Process]$process) {
    $process.Refresh()
    $hwnd = $process.MainWindowHandle
    if ($hwnd -eq 0) { throw "Process has no main window: $($process.Id)" }
    [Stage4Window]::ShowWindowAsync($hwnd, 9) | Out-Null
    # A topmost full-screen slideshow would otherwise stay above the Controller.
    # The script does not hide PowerPoint; it only raises the window it must click.
    [Stage4Window]::SetWindowPos($hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x0001 -bor 0x0002 -bor 0x0040) | Out-Null
    [Stage4Window]::SetForegroundWindow($hwnd) | Out-Null
    Start-Sleep -Milliseconds 500
}
function Close-Agent([int]$processId) {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId)
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Children, $condition)
    foreach ($window in $windows) {
        if ([string]$window.Current.Name -like 'Presentator Agent*') {
            [Stage4Window]::PostMessage([System.IntPtr]$window.Current.NativeWindowHandle, 0x0010, [System.UIntPtr]::Zero, [System.UIntPtr]::Zero) | Out-Null
            return
        }
    }
    throw "Root Agent window was not found for WM_CLOSE (PID $processId)"
}
function Save-Desktop([string]$path) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
function Save-Window([System.Diagnostics.Process]$process, [string]$path) {
    $process.Refresh()
    $rect = [Stage4Window+RECT]::new()
    if (-not [Stage4Window]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    $bitmap = [System.Drawing.Bitmap]::new($width, $height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
function Get-SlidePosition {
    if ($SkipComSlideCheck) { return -1 }
    try {
        $ppt = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application')
        $windows = $ppt.SlideShowWindows
        if ($windows.Count -ge 1) { return [int]$windows.Item(1).View.CurrentShowPosition }
    } catch { }
    return -1
}
function Get-ManagedPresentationNames {
    try {
        $ppt = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application')
        $names = @()
        $count = [int]$ppt.Presentations.Count
        for ($i = 1; $i -le $count; $i++) { $names += [string]$ppt.Presentations.Item($i).Name }
        return $names
    } catch {
        return $null
    }
}
function Assert-ManagedDocument([string]$name, [bool]$expected, [string]$stage) {
    $names = Get-ManagedPresentationNames
    if ($null -eq $names) {
        if (-not $expected) {
            Write-Host "PASS document '$name' absent at $stage (PowerPoint has no running document)"
            return
        }
        throw "Cannot enumerate PowerPoint documents at ${stage}: COM is unavailable"
    }
    $present = $names -contains $name
    if ($present -ne $expected) {
        throw "PowerPoint document '$name' presence=$present at ${stage}, expected=$expected. Documents: $($names -join ', ')"
    }
    Write-Host "PASS document '$name' present=$present at $stage"
}

function Wait-SlidePosition([int]$expected, [string]$pathSlide1, [string]$pathSlide2) {
    if ($SkipComSlideCheck) { Write-Host "SKIP COM slide position: disabled by parameter"; return }
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        $position = Get-SlidePosition
        if ($position -eq $expected) { Write-Host "PASS COM slide position = $position"; return }
        Start-Sleep -Milliseconds 250
    }
    # Fallback: the desktop image must change. This is weaker than COM position
    # and is never reported as proof of the exact slide number.
    if (-not [string]::IsNullOrWhiteSpace($pathSlide1) -and -not [string]::IsNullOrWhiteSpace($pathSlide2) -and (Test-Path $pathSlide2)) {
        $h1 = (Get-FileHash $pathSlide1 -Algorithm SHA256).Hash
        $h2 = (Get-FileHash $pathSlide2 -Algorithm SHA256).Hash
        if ($h1 -ne $h2) { Write-Host "PASS desktop image changed (COM slide position unavailable)"; return }
    }
    throw "Could not confirm slide position $expected via COM"
}

function Get-SlideCount {
    if ($SkipComSlideCheck) { return -1 }
    try {
        $ppt = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application')
        if ($ppt.SlideShowWindows.Count -ge 1) {
            return [int]$ppt.SlideShowWindows.Item(1).Presentation.Slides.Count
        }
    } catch { }
    return -1
}
# Controller UI is captured for manual review when UI Automation has no egui elements.
function Invoke-ControllerGoto([int]$number) {
    Focus-Window $controller
    [System.Windows.Forms.SendKeys]::SendWait("$number{ENTER}")
    Start-Sleep -Milliseconds 250
}

function Get-ClosePhase([string]$tail) {
    $close = $tail.IndexOf('[AgentShow] CLOSE_REQUESTED')
    if ($close -lt 0) { return 'no_close' }
    $shown = $tail.IndexOf('[AgentShow] SHOWN')
    $com = $tail.IndexOf('[AgentShow] COM_OPEN')
    if ($shown -ge 0 -and $shown -lt $close) { return 'shown_before_close' }
    if ($com -ge 0 -and $com -lt $close) { return 'after_com_before_shown' }
    return 'before_com_open'
}

function Invoke-Open([string]$item, [string]$label) {
    for ($attempt = 1; $attempt -le 2; $attempt++) {
        $mark = Get-LogMark $agentLog
        Focus-Window $controller
        Invoke-Button $controller.Id $item
        Start-Sleep -Milliseconds 500
        Invoke-Button $controller.Id $openButton
        Write-Host "ACTION Open $label ($item), attempt $attempt"
        Start-Sleep -Seconds 1
        $tail = ((Get-LogLines $agentLog) | Select-Object -Skip $mark) -join "`n"
        if ($tail -match '\[AgentShow\] (OPEN_ACCEPTED|OPEN_QUEUED|REPEAT_OPEN_ACK)') { return }
        if ($attempt -eq 2) {
            try { Save-Window $controller (Join-Path $env:TEMP 'stage4_open_fail.png') } catch { }
        }
    }
    throw "Open command for '$label' was not observed in the Agent log"
}
function Invoke-OpenFast([string]$item, [string]$label) {
    Focus-Window $controller
    Invoke-Button $controller.Id $item
    Start-Sleep -Milliseconds 400
    Invoke-Button $controller.Id $openButton
    Write-Host "ACTION Open $label ($item), immediate close follows"
    Start-Sleep -Milliseconds 150
}
function Invoke-Close([string]$label) {
    for ($attempt = 1; $attempt -le 2; $attempt++) {
        $mark = Get-LogMark $agentLog
        Focus-Window $controller
        Invoke-Button $controller.Id $closeButton
        Write-Host "ACTION Close $label, attempt $attempt"
        Start-Sleep -Seconds 1
        $tail = ((Get-LogLines $agentLog) | Select-Object -Skip $mark) -join "`n"
        if ($tail -match '\[AgentShow\] (CLOSE_REQUESTED|IDLE|CLOSE_FAILED)') { return }
        if ($attempt -eq 2) {
            try { Save-Window $controller (Join-Path $env:TEMP 'stage4_close_fail.png') } catch { }
        }
    }
    throw "Close command for '$label' was not observed in the Agent log"
}

$results = New-Object System.Collections.Generic.List[string]
function Pass([string]$text) { $results.Add("PASS $text"); Write-Host "PASS $text" }
function Skip([string]$text) { $results.Add("SKIP $text"); Write-Host "SKIP $text" }

$profile = "stage4-$suffix"
$controllerDir = Join-Path $profileRoot $profile
$controllerLog = Join-Path $controllerDir 'presentator.log'
$agentProfile = "$profile-lab-agent-01"
$agentDir = Join-Path $profileRoot $agentProfile
$agentLog = Join-Path $agentDir 'presentator.log'
$arguments = @(
    '--mode', 'controller', '--ui', 'legacy', '--profile', $profile, '--lab', '--lab-agents', '1',
    '--lab-port', "$Port", '--add', $fixtureA, '--add', $tempB
)
$controller = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru
$scriptStart = $controller.StartTime
$agent = $null
try {
    Wait-Log $controllerLog 'AGENT_ONLINE' 'Agent registration'
    Wait-Log $agentLog 'FILE_READY' 'first real PPTX transfer and cache publication'
    Wait-Log $agentLog 'FILE_READY' 'second real PPTX transfer and cache publication'
    Wait-Log $controllerLog 'PRESENTATION_STATE.*phase=Idle' 'initial presentation state'
    $spawn = Select-String -LiteralPath $controllerLog -Pattern 'FLEET_LAB_SPAWN.*pid=(\d+)' | Select-Object -Last 1
    if ($null -eq $spawn) { throw 'Agent PID was not reported by LabManager' }
    $agentPid = [int]$spawn.Matches[0].Groups[1].Value
    $agent = Get-Process -Id $agentPid -ErrorAction Stop
    Focus-Window $controller
    Invoke-Button $controller.Id $itemA
    Invoke-Button $controller.Id $targetPanel
    if ($Stage5) { Save-Window $controller (Join-Path $screenshots 'stage5_targets_expanded.png') }
    Invoke-Button $controller.Id $selectAllAgents
    if ($Stage5) {
        Save-Window $controller (Join-Path $screenshots 'stage5_controller_targets.png')
    } else {
        Save-Window $controller (Join-Path $screenshots 'stage4_controller.png')
    }
    Invoke-Button $controller.Id $targetPanel
    $script:targetsReady = $true
    Pass 'Agent online, both materials ready, all Agents explicitly selected'

    # 1. Open A and confirm Shown.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemA 'A (first)'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' 'actual PowerPoint slideshow A'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Shown' 'Controller Shown for A'
    Start-Sleep -Seconds 1
    Save-Desktop (Join-Path $screenshots 'stage4_powerpoint_slide1.png')
    Wait-SlidePosition 1 (Join-Path $screenshots 'stage4_powerpoint_slide1.png') $null
    Assert-ManagedDocument $docA $true 'A Shown'
    Pass 'Open A -> Shown (real PowerPoint window)'
    $script:groupStarted = $true

    [System.Windows.Forms.SendKeys]::SendWait('{RIGHT}')
    Start-Sleep -Seconds 1
    Save-Desktop (Join-Path $screenshots 'stage4_powerpoint_slide2.png')
    Wait-SlidePosition 2 (Join-Path $screenshots 'stage4_powerpoint_slide1.png') (Join-Path $screenshots 'stage4_powerpoint_slide2.png')
    Pass 'Local Right key changes slide; navigation still works'

    if ($Stage5) {
        if ((Get-SlideCount) -ne 3) { throw 'Actual PowerPoint slide count is not 3' }
        Pass 'Actual slide count read through PowerPoint COM = 3'
        Invoke-Button $controller.Id $targetPanel
        Save-Window $controller (Join-Path $screenshots 'stage5_controller_desynchronized.png')
        Pass 'Local Agent navigation changed the actual position; desync captured for UI review'
        Invoke-Button $controller.Id $synchronizeButton
        Wait-SlidePosition 1 $null $null
        Pass 'Manual synchronization restores the Controller target slide'

        Invoke-Button $controller.Id $nextButton
        Wait-SlidePosition 2 $null $null
        Pass 'Controller Next performs absolute GoToSlide(2)'
        Invoke-Button $controller.Id $prevButton
        Wait-SlidePosition 1 $null $null
        Pass 'Controller Prev performs absolute GoToSlide(1)'
        Invoke-ControllerGoto 3
        Wait-SlidePosition 3 $null $null
        Pass 'Controller GoTo reaches the requested last slide'
        Invoke-ControllerGoto 4
        Wait-SlidePosition 3 $null $null
        Pass 'Out-of-range slide is rejected without changing the actual position'
        Invoke-ControllerGoto 1
        Wait-SlidePosition 1 $null $null
        Pass 'Controller GoTo reaches the first slide'
        foreach ($number in @(2, 3, 1, 2)) { Invoke-ControllerGoto $number }
        Wait-SlidePosition 2 $null $null
        Pass 'Rapid navigation converges to the latest requested slide'
        Focus-Window $controller
        [System.Windows.Forms.SendKeys]::SendWait('{END}')
        Wait-SlidePosition 3 $null $null
        Pass 'End key goes to the last known group slide'
        [System.Windows.Forms.SendKeys]::SendWait('{HOME}')
        Wait-SlidePosition 1 $null $null
        Pass 'Home key goes to the first slide'
        Focus-Window $controller
        Save-Window $controller (Join-Path $screenshots 'stage5_controller_synchronized.png')
        Invoke-Button $controller.Id $targetPanel
    }

    # 2. Remote close A.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Close 'A'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] IDLE' 'confirmed close of A'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Idle' 'Controller Idle after A'
    Assert-ManagedDocument $docA $false 'A Idle'
    Pass 'Remote close A -> Idle'

    # 3. Open A again in the same session.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemA 'A (repeat)'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' 'repeat show A'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Shown' 'Controller Shown for repeat A'
    Pass 'Repeat Open A in the same session'

    # 4. Replace active A with B.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemB 'B (replacement)'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' 'show B after replacement'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] PREVIOUS_RELEASED' 'confirmed release of A before B is shown'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Shown' 'Controller Shown for B'
    Assert-ManagedDocument $docA $false 'B Shown / A released'
    Assert-ManagedDocument $docB $true 'B Shown / B open'
    Pass 'Replace active A with B; previous A released before Shown B'

    # 5. Replace B back with A.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemA 'A (replace B)'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' 'show A after replacing B'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] PREVIOUS_RELEASED' 'confirmed release of B'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Shown' 'Controller Shown for A after B'
    Assert-ManagedDocument $docB $false 'A Shown / B released'
    Assert-ManagedDocument $docA $true 'A Shown / A open'
    Pass 'Replace B back with A'

    # 6. Close immediately after Open. The Close command must be accepted even
    #    before Shown/Preparing is observed by the operator.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-OpenFast $itemB 'B (immediate close)'
    Invoke-Close 'B immediately'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Idle' 'Idle after immediate close'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] IDLE' 'Agent Idle after immediate close'
    $tail = ((Get-LogLines $agentLog) | Select-Object -Skip $agentMark) -join "`n"
    switch (Get-ClosePhase $tail) {
        'before_com_open' { Pass 'Close before COM Open' }
        'after_com_before_shown' { Pass 'Close after COM Open before Shown' }
        'shown_before_close' { Skip 'Close immediately after Open reached Shown first; normal close only, not launch cancellation' }
        default { throw 'Immediate Close was not found in the Agent log' }
    }

    # 7. Close after COM Open starts but before Shown.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemA 'A (close after COM start)'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] COM_OPEN' 'COM Open started before close'
    Invoke-Close 'A after COM start'
    Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Idle' 'Idle after close during start'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] IDLE' 'Agent Idle after close during start'
    $tail = ((Get-LogLines $agentLog) | Select-Object -Skip $agentMark) -join "`n"
    switch (Get-ClosePhase $tail) {
        'after_com_before_shown' { Pass 'Close after COM Open before Shown' }
        'before_com_open' { Pass 'Close before COM Open' }
        'shown_before_close' { Skip 'Close after COM start reached Shown first; normal close only, not launch cancellation' }
        default { throw 'Close after COM start was not found in the Agent log' }
    }

    # 8. Repeated Close, including after Idle.
    $mark = Get-LogMark $controllerLog
    try { Invoke-Close 'A again (Idle)' } catch { Write-Host "Repeated Close was not clickable: $($_.Exception.Message)" }
    Start-Sleep -Seconds 2
    $tail = ((Get-LogLines $controllerLog) | Select-Object -Skip $mark) -join "`n"
    if ($tail -match 'phase=Shown') { throw 'Repeated Close unexpectedly started a show' }
    Pass 'Repeated Close after Idle is safe'

    # 9. Five sequential Open/Close cycles in one session.
    for ($cycle = 1; $cycle -le 5; $cycle++) {
        $mark = Get-LogMark $controllerLog
        $agentMark = Get-LogMark $agentLog
        Invoke-Open $itemA "cycle $cycle open"
        Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' "cycle $cycle show"
        Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Shown' "cycle $cycle Controller Shown"
        $mark = Get-LogMark $controllerLog
        $agentMark = Get-LogMark $agentLog
        Invoke-Close "cycle $cycle close"
        Wait-LogAfter $agentLog $agentMark '\[AgentShow\] IDLE' "cycle $cycle Idle"
        Wait-LogAfter $controllerLog $mark 'PRESENTATION_STATE.*phase=Idle' "cycle $cycle Controller Idle"
    }
    Pass 'Five sequential Open/Close cycles in one session'
    Assert-ManagedDocument $docA $false 'after five cycles'
    Assert-ManagedDocument $docB $false 'after five cycles'

    # 10. Cache integrity after confirmed close.
    $objects = Join-Path $agentDir 'cache\objects'
    $cached = @(Get-ChildItem -LiteralPath $objects -File | Where-Object { $_.Extension -in '.pptx', '.ppsx' })
    if ($cached.Count -lt 2) { throw "Expected both cached presentations, found $($cached.Count)" }
    $sourceHash = (Get-FileHash $fixtureA -Algorithm SHA256).Hash
    $sourceBHash = (Get-FileHash $tempB -Algorithm SHA256).Hash
    $cacheHashes = @($cached | ForEach-Object { (Get-FileHash $_.FullName -Algorithm SHA256).Hash })
    if ($cacheHashes -notcontains $sourceHash) { throw 'Cached A SHA-256 differs from the source' }
    if ($cacheHashes -notcontains $sourceBHash) { throw 'Cached B SHA-256 differs from the source' }
    Pass 'Cached A/B SHA-256 match the sources after confirmed closes'
    Skip 'Cache clear forbidden during an active show: requires UI click/manual check'
    Skip 'Cache clear after confirmed close: requires UI click/manual check'

    Focus-Window $agent
    Save-Window $agent (Join-Path $screenshots 'stage4_agent.png')
    Focus-Window $controller

    # 11. Agent shutdown during an active show.
    $mark = Get-LogMark $controllerLog
    $agentMark = Get-LogMark $agentLog
    Invoke-Open $itemA 'A before Agent shutdown'
    Wait-LogAfter $agentLog $agentMark '\[AgentShow\] SHOWN' 'show before Agent shutdown'
    Close-Agent $agent.Id
    if (-not $agent.WaitForExit(120000)) { throw 'Agent did not close during the active show within 120 s' }
    Wait-LogAfter $controllerLog $mark 'AGENT_OFFLINE' 'Controller Offline after Agent shutdown'
    Pass 'Agent shutdown during Shown -> Controller Offline'

    Skip 'Network loss while Shown / reconnect without repeat Open: needs a real network-break session'
    Skip 'Controller restart with a surviving independent Agent: lab children share the controller job'
    Skip 'Agent -> Controller reconnect with active show: needs independent Windows session/device'
    Skip 'Two or more physical Agents: needs independent devices/sessions'
    Skip 'Cache clear during show and after Idle through the real UI buttons: covered by unit tests, UI click not automated'
    Skip 'Multi-monitor placement: deferred by project scope'

    # No foreign PowerPoint may remain; the Agent may keep at most its own host.
    $ppt = @(Get-Process -Name POWERPNT -ErrorAction SilentlyContinue)
    if ($ppt.Count -gt 1) { throw "Unexpected PowerPoint processes remain: $($ppt.Count)" }
    Pass 'No extra PowerPoint processes after the completed scenarios'

    $controller.CloseMainWindow() | Out-Null
    if (-not $controller.WaitForExit(120000)) { throw 'Controller did not close within 120 s' }
    Write-Host ''
    if ($Stage5) { Write-Host 'STAGE 5 REAL POWERPOINT SMOKE TEST COMPLETED' } else { Write-Host 'STAGE 4 REAL POWERPOINT SMOKE TEST COMPLETED' }
    $results | ForEach-Object { Write-Host $_ }
    if ($results -contains 'FAIL') { throw 'One or more presentation checks failed' }
} finally {
    foreach ($process in @($agent, $controller)) {
        if ($null -ne $process) {
            try {
                $process.Refresh()
                if (-not $process.HasExited) {
                    $process.CloseMainWindow() | Out-Null
                    if (-not $process.WaitForExit(120000)) {
                        $process.Kill()
                        $process.WaitForExit(5000) | Out-Null
                    }
                }
            } catch { }
        }
    }
    # The script refused to start with any POWERPNT process, so every
    # PowerPoint that started after this run belongs to the test Agent.
    Get-Process -Name POWERPNT -ErrorAction SilentlyContinue | Where-Object {
        try { $_.StartTime -ge $scriptStart } catch { $false }
    } | ForEach-Object {
        try { $_.Kill(); $_.WaitForExit(5000) | Out-Null } catch { }
    }
    if (-not $KeepProfiles) {
        foreach ($dir in @($controllerDir, $agentDir)) {
            if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
        }
        if (Test-Path -LiteralPath $tempB) { Remove-Item -LiteralPath $tempB -Force -ErrorAction SilentlyContinue }
    }
}
