param(
    [Parameter(Mandatory = $true)][string]$File,
    [Parameter(Mandatory = $true)][string]$Prefix,
    [string]$ExePath = '',
    [string[]]$LinkText = @('GO TO SLIDE 2'),
    [int[]]$TargetSlide = @(2),
    [int[]]$LinkColor = @(0x66CC33),
    [switch]$DuringAnimation,
    [switch]$CheckDedup,
    [int[]]$OffsetX = @(0),
    [int[]]$OffsetY = @(0),
    [int[]]$ShapeId = @(0),
    [int[]]$TextOccurrence = @(0)
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HyperlinkInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
'@
$profile = New-TestProfileName ('hyperlink-' + $Prefix + '-' + (Get-Date -Format 'HHmmss') + '-' + $PID)
$outDir = Join-Path $root 'review_packages\Presentator_package141_evidence'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$stdout = Join-Path $outDir ($Prefix + '.out.log')
$stderr = Join-Path $outDir ($Prefix + '.err.log')
$process = $null
function Wait-Marker([string]$marker) {
    $deadline = (Get-Date).AddSeconds(90)
    while ((Get-Date) -lt $deadline) {
        if ($process.HasExited) { throw "Hyperlink probe exited before ${marker}: $($process.ExitCode)" }
        if ((Test-Path -LiteralPath $stdout) -and (Select-String -LiteralPath $stdout -SimpleMatch $marker -Quiet)) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Marker timeout: $marker"
}
function Find-ProbeTarget {
    if (-not (Test-Path -LiteralPath $stdout)) { return $null }
    $lines = Select-String -LiteralPath $stdout -SimpleMatch 'EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGET '
    $found = 0
    foreach ($line in $lines) {
        $json = $line.Line.Substring($line.Line.IndexOf('{'))
        $region = $json | ConvertFrom-Json
        if ($region.matched -eq $true -and $region.text -eq $CurrentText -and ($CurrentShape -eq 0 -or $region.shape_id -eq $CurrentShape)) {
            if ($found -eq $CurrentOccurrence) {
                return [System.Drawing.RectangleF]::new([single]($region.x - 2), [single]($region.y - 2), 4, 4)
            }
            $found += 1
        }
    }
    return $null
}
function Find-Link {
    $window = [System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    $all = $window.FindAll(
        [System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition
    )
    $diagnostics = @()
    foreach ($element in $all) {
        $name = $element.Current.Name
        $bounds = $element.Current.BoundingRectangle
        $diagnostics += [pscustomobject]@{
            Name = $name
            Type = $element.Current.ControlType.ProgrammaticName
            Left = $bounds.Left
            Top = $bounds.Top
            Width = $bounds.Width
            Height = $bounds.Height
        }
        if ($name -eq $CurrentText -and $bounds.Width -gt 0 -and $bounds.Height -gt 0) {
            return $bounds
        }
    }
    $diagnostics | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $outDir ($Prefix + '.uia.json')) -Encoding UTF8
    return $null
}
function Find-GreenLink {
    $targetR = $CurrentColor -band 0xFF
    $targetG = ($CurrentColor -shr 8) -band 0xFF
    $targetB = ($CurrentColor -shr 16) -band 0xFF
    $rect = [HyperlinkInput+RECT]::new()
    if (-not [HyperlinkInput]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    $script:LastTargetWindow = $rect
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save((Join-Path $outDir ($Prefix + '.before.png')), [System.Drawing.Imaging.ImageFormat]::Png)
    $minX = $bitmap.Width
    $minY = $bitmap.Height
    $maxX = -1
    $maxY = -1
    $count = 0
    for ($y = 0; $y -lt [int]($bitmap.Height * 0.85); $y += 2) {
        for ($x = [int]($bitmap.Width * 0.18); $x -lt [int]($bitmap.Width * 0.82); $x += 2) {
            $color = $bitmap.GetPixel($x, $y)
            if ([math]::Abs($color.R - $targetR) -le 24 -and [math]::Abs($color.G - $targetG) -le 24 -and [math]::Abs($color.B - $targetB) -le 24) {
                $minX = [math]::Min($minX, $x)
                $minY = [math]::Min($minY, $y)
                $maxX = [math]::Max($maxX, $x)
                $maxY = [math]::Max($maxY, $y)
                $count += 1
            }
        }
    }
    $bitmap.Dispose()
    if ($count -lt 100 -or $maxX -le $minX -or $maxY -le $minY) { throw 'The fixture hyperlink color region was not found on the real WebView screenshot' }
    return [System.Drawing.RectangleF]::new($rect.Left + $minX, $rect.Top + $minY, $maxX - $minX + 2, $maxY - $minY + 2)
}
try {
    $env:PRESENTATOR_PROBE_FILE = $File
    $env:PRESENTATOR_PROBE_HYPERLINK = '1'
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGET = [string]$TargetSlide[0]
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGETS = ($TargetSlide -join ',')
    $env:PRESENTATOR_PROBE_HOLD_MS = '1000'
    if ($CheckDedup) { $env:PRESENTATOR_PROBE_HYPERLINK_DEDUP = '1' }
    $process = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'controller', '--profile', $profile, '--embedded-player-probe') -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    for ($stage = 1; $stage -le $TargetSlide.Count; $stage += 1) {
        Wait-Marker "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_INPUT_READY stage=$stage"
        $process.Refresh()
        if ($process.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable' }
        [HyperlinkInput]::ShowWindowAsync($process.MainWindowHandle, 9) | Out-Null
        foreach ($focusAttempt in 1..5) {
            [HyperlinkInput]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 200
            if ([HyperlinkInput]::GetForegroundWindow() -eq $process.MainWindowHandle) { break }
            if ($focusAttempt -eq 5) { throw 'Controller foreground HWND was not confirmed' }
        }
        $CurrentText = $LinkText[[math]::Min($stage - 1, $LinkText.Count - 1)]
        $CurrentColor = $LinkColor[[math]::Min($stage - 1, $LinkColor.Count - 1)]
        $CurrentShape = $ShapeId[[math]::Min($stage - 1, $ShapeId.Count - 1)]
        $CurrentOccurrence = $TextOccurrence[[math]::Min($stage - 1, $TextOccurrence.Count - 1)]
        $method = 'dom_rect_tauri_physical'
        $bounds = $null
        foreach ($probeAttempt in 1..20) {
            $bounds = Find-ProbeTarget
            if ($null -ne $bounds) { break }
            Start-Sleep -Milliseconds 100
        }
        if ($null -eq $bounds) {
            $method = 'screenshot_fixture_region'
            try { $bounds = Find-GreenLink } catch { $bounds = $null }
        }
        foreach ($attempt in 1..4) {
            if ($null -ne $bounds) { break }
            $method = 'uia_bounding_rectangle'
            $bounds = Find-Link
            if ($null -ne $bounds) { break }
            Start-Sleep -Milliseconds 500
        }
        if ($null -eq $bounds) { throw "No real hit target for $CurrentText" }
        $x = [int]($bounds.Left + $bounds.Width / 2) + $OffsetX[[math]::Min($stage - 1, $OffsetX.Count - 1)]
        $y = [int]($bounds.Top + $bounds.Height / 2) + $OffsetY[[math]::Min($stage - 1, $OffsetY.Count - 1)]
        if (-not [HyperlinkInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos failed' }
        if ($DuringAnimation -and $stage -eq 1) {
            [HyperlinkInput]::keybd_event(0x27, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 60
            [HyperlinkInput]::keybd_event(0x27, 0, 2, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 120
        }
        Start-Sleep -Milliseconds 100
        [HyperlinkInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [HyperlinkInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        Write-Output "HYPERLINK_PHYSICAL_INPUT stage=$stage text=$CurrentText shape=$CurrentShape occurrence=$CurrentOccurrence x=$x y=$y method=win32_mouse target_method=$method bounds=$($bounds.Left),$($bounds.Top),$($bounds.Width),$($bounds.Height) window=$($LastTargetWindow.Left),$($LastTargetWindow.Top) foreground=$([HyperlinkInput]::GetForegroundWindow())"
        Wait-Marker "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_OBSERVED stage=$stage"
        $windowRect = [HyperlinkInput+RECT]::new()
        if ([HyperlinkInput]::GetWindowRect($process.MainWindowHandle, [ref]$windowRect)) {
            $bitmap = [System.Drawing.Bitmap]::new($windowRect.Right - $windowRect.Left, $windowRect.Bottom - $windowRect.Top)
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            $graphics.CopyFromScreen($windowRect.Left, $windowRect.Top, 0, 0, $bitmap.Size)
            $graphics.Dispose()
            $suffix = if ($TargetSlide.Count -eq 1) { '' } else { "-stage-$stage" }
            $bitmap.Save((Join-Path $root "docs\screenshots\$Prefix$suffix.png"), [System.Drawing.Imaging.ImageFormat]::Png)
            $bitmap.Dispose()
        }
    }
    Wait-Marker 'EMBEDDED_PLAYER_PROBE OK'
    if (-not $process.WaitForExit(20000)) { throw 'Hyperlink probe did not close' }
    $process.WaitForExit()
    $process.Refresh()
    if ($null -ne $process.ExitCode -and $process.ExitCode -ne 0) { throw "Hyperlink probe exit code $($process.ExitCode)" }
    Write-Output "HYPERLINK_GUI_OK targets=$($TargetSlide -join ',') profile=$Prefix"
} finally {
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGET -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_DEDUP -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    if ($null -ne $process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(15000)) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
}
