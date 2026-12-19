param(
    [string]$File = '',
    [string]$OutFile = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'tests\fixtures\ooxml\fixtures\hyperlinks-regions.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $OutFile) { $OutFile = Join-Path $root 'target\test-results\native-hyperlink\behavior.json' }
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $OutFile) | Out-Null
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NativeHyperlinkInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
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
$records = @()
function Read-NativePosition([string]$Action) {
    Start-Sleep -Milliseconds 350
    $script:records += [pscustomobject]@{
        Action = $Action
        Slide = $view.CurrentShowPosition
        ClickIndex = $view.GetClickIndex()
        ClickCount = $view.GetClickCount()
        TimestampMs = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    }
}
function Click-Native([string]$Action, [double]$X, [double]$Y) {
    $rect = [NativeHyperlinkInput+RECT]::new()
    $hwnd = [IntPtr]([int64]$show.HWND)
    if (-not [NativeHyperlinkInput]::GetWindowRect($hwnd, [ref]$rect)) {
        $pptPid = 0
        [NativeHyperlinkInput]::GetWindowThreadProcessId([IntPtr]([int64]$ppt.HWND), [ref]$pptPid) | Out-Null
        $hwnd = [NativeHyperlinkInput]::FindSlideShow($pptPid)
        if ($hwnd -eq [IntPtr]::Zero) { throw 'Native PowerPoint screenClass was not found' }
    }
    [NativeHyperlinkInput]::SetForegroundWindow($hwnd) | Out-Null
    if (-not [NativeHyperlinkInput]::GetWindowRect($hwnd, [ref]$rect)) { throw 'Native slideshow GetWindowRect failed' }
    $x = $rect.Left + [int](($X / $pres.PageSetup.SlideWidth) * ($rect.Right - $rect.Left))
    $y = $rect.Top + [int](($Y / $pres.PageSetup.SlideHeight) * ($rect.Bottom - $rect.Top))
    if (-not [NativeHyperlinkInput]::SetCursorPos($x, $y)) { throw 'SetCursorPos failed' }
    Start-Sleep -Milliseconds 80
    [NativeHyperlinkInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [NativeHyperlinkInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Read-NativePosition $Action
    Write-Output "NATIVE_HYPERLINK action=$Action slide=$($view.CurrentShowPosition) click=$($view.GetClickIndex()) x=$x y=$y"
}
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    $pres = $ppt.Presentations.Open($File, 0, 0, 0)
    $show = $pres.SlideShowSettings.Run()
    $view = $show.View
    $deadline = (Get-Date).AddSeconds(10)
    while ($view.CurrentShowPosition -lt 1 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    Read-NativePosition 'open'
    if ($view.CurrentShowPosition -ne 1) { throw 'Native show did not start at slide 1' }
    Click-Native 'next-action-hidden' 650 282
    if ($view.CurrentShowPosition -ne 3) { throw 'Native NextAction did not skip hidden slide 2 and open slide 3' }
    Click-Native 'back-from-next-action' 500 402
    if ($view.CurrentShowPosition -ne 1) { throw 'Native next-action Back did not open slide 1' }
    Click-Native 'hidden-direct-transparent' 320 325
    if ($view.CurrentShowPosition -ne 2) { throw 'Native direct hidden slide link did not open slide 2' }
    Click-Native 'back-from-hidden' 500 402
    if ($view.CurrentShowPosition -ne 1) { throw 'Native hidden slide Back did not open slide 1' }
    Click-Native 'specific-slide-3' 480 197
    if ($view.CurrentShowPosition -ne 3) { throw 'Native specific link did not open slide 3' }
    Click-Native 'current-slide' 480 285
    if ($view.CurrentShowPosition -ne 3) { throw 'Native current-slide link changed slide' }
    Click-Native 'current-slide-repeat' 480 285
    if ($view.CurrentShowPosition -ne 3) { throw 'Native repeated current-slide link changed slide' }
    Click-Native 'previous-action' 292 147
    $view.GotoSlide(4, 0)
    Read-NativePosition 'setup-fourth-slide-via-com'
    Click-Native 'back-from-fourth' 500 402
    if ($view.CurrentShowPosition -ne 1) { throw 'Native fourth-slide Back did not open slide 1' }
    $view.GotoSlide(1, 0)
    Read-NativePosition 'setup-first-slide-via-com'
    Click-Native 'last-viewed-step-1-to-3' 480 197
    Click-Native 'last-viewed-step-3-to-last' 652 147
    if ($view.CurrentShowPosition -ne 5) { throw 'Native Last action did not open slide 5' }
    Click-Native 'last-viewed-step-5-to-1' 500 402
    if ($view.CurrentShowPosition -ne 1) { throw 'Native Back did not open slide 1' }
    Click-Native 'last-viewed-action' 440 282
    if ($view.CurrentShowPosition -ne 5) { throw 'Native LastViewed was replaced by Previous or another target' }
    $records | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $OutFile -Encoding UTF8
    Write-Output "NATIVE_HYPERLINK_BEHAVIOR OK records=$($records.Count)"
} finally {
    if ($null -ne $show) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($null -ne $ppt) { try { $ppt.Quit() } catch {} }
    if ($null -ne $view) { [Runtime.InteropServices.Marshal]::ReleaseComObject($view) | Out-Null }
    if ($null -ne $show) { [Runtime.InteropServices.Marshal]::ReleaseComObject($show) | Out-Null }
    if ($null -ne $pres) { [Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null }
    if ($null -ne $ppt) { [Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null }
}
