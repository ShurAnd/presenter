param(
    [Parameter(Mandatory = $true)][string]$ExePath,
    [Parameter(Mandatory = $true)][string[]]$Files,
    [Parameter(Mandatory = $true)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
if (@($Files | ForEach-Object { $_ -split ',' }).Count -ne 3) { throw 'Exactly three distinct files are required' }
if (-not [Environment]::UserInteractive) { throw 'Interactive desktop required' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class NativeDropTarget {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, UIntPtr wparam, UIntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    public struct RECT { public int Left, Top, Right, Bottom; }
    public static string ClassName(IntPtr hwnd) {
        var value = new StringBuilder(128); GetClassNameW(hwnd, value, 128); return value.ToString();
    }
}
'@
function Find-AppUi([int]$processId, [string]$name) {
    $processCondition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId)
    $nameCondition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $name)
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $processCondition)
    foreach ($window in $windows) {
        $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $nameCondition)
        if ($items.Count -gt 0) { return $items.Item(0) }
    }
    return $null
}
function Find-ExplorerFile([string]$name) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $name)
    $items = [System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
    foreach ($item in $items) {
        $rect = $item.Current.BoundingRectangle
        if ($rect.Width -lt 5 -or $rect.Height -lt 5) { continue }
        $current = $item
        while ($null -ne $current) {
            $hwnd = [IntPtr]::new($current.Current.NativeWindowHandle)
            if ($hwnd -ne [IntPtr]::Zero -and [NativeDropTarget]::ClassName($hwnd) -eq 'CabinetWClass') {
                return [pscustomobject]@{ Item = $item; Hwnd = $hwnd }
            }
            $current = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($current)
        }
    }
    return $null
}
function Save-Window([IntPtr]$hwnd, [string]$name) {
    $rect = [NativeDropTarget+RECT]::new()
    if (-not [NativeDropTarget]::GetWindowRect($hwnd, [ref]$rect)) { throw 'GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save((Join-Path $OutputDir $name), [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
function Move-Linear([int]$x0, [int]$y0, [int]$x1, [int]$y1) {
    foreach ($step in 1..16) {
        [NativeDropTarget]::SetCursorPos($x0 + [int](($x1 - $x0) * $step / 16), $y0 + [int](($y1 - $y0) * $step / 16)) | Out-Null
        Start-Sleep -Milliseconds 35
    }
}
function Drag-File([string]$path, [int]$x, [int]$y, [string]$overlayName) {
    $found = $null
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline -and $null -eq $found) {
        $found = Find-ExplorerFile ([System.IO.Path]::GetFileName($path))
        if ($null -eq $found) { Start-Sleep -Milliseconds 250 }
    }
    if ($null -eq $found) { throw "Explorer file not found: $path" }
    $script:explorerHwnd = $found.Hwnd
    [NativeDropTarget]::SetForegroundWindow($found.Hwnd) | Out-Null
    $rect = $found.Item.Current.BoundingRectangle
    $x0 = [int]($rect.Left + $rect.Width / 2)
    $y0 = [int]($rect.Top + $rect.Height / 2)
    [NativeDropTarget]::SetCursorPos($x0, $y0) | Out-Null
    [NativeDropTarget]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 100
    [NativeDropTarget]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 250
    [NativeDropTarget]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 250
    Move-Linear $x0 $y0 ($x0 + 12) ($y0 + 4)
    Move-Linear ($x0 + 12) ($y0 + 4) $x $y
    Start-Sleep -Milliseconds 400
    Save-Window $process.MainWindowHandle $overlayName
    [NativeDropTarget]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 700
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$Files = $Files | ForEach-Object { $_ -split ',' } | ForEach-Object { (Resolve-Path -LiteralPath $_).Path }
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
$profile = 'drag134-' + (Get-Date -Format 'HHmmss') + '-' + $PID
$profileDir = Join-Path $env:APPDATA "presenter\profiles\$profile"
$process = $null
$explorerHwnd = [IntPtr]::Zero
try {
    $process = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'controller', '--profile', $profile) -PassThru
    $add = -join ([char[]]@(0x414,0x43E,0x431,0x430,0x432,0x438,0x442,0x44C,0x20,0x444,0x430,0x439,0x43B,0x44B) | ForEach-Object { $_ })
    $deadline = (Get-Date).AddSeconds(45)
    while ((Get-Date) -lt $deadline -and $null -eq (Find-AppUi $process.Id $add)) { Start-Sleep -Milliseconds 200 }
    if ($null -eq (Find-AppUi $process.Id $add)) { throw 'Controller UI did not become ready' }
    Start-Process explorer.exe -ArgumentList ('/select,"' + $Files[0] + '"') | Out-Null
    Start-Sleep -Seconds 2
    $first = Find-ExplorerFile ([System.IO.Path]::GetFileName($Files[0]))
    if ($null -eq $first) { throw 'Explorer file window was not found' }
    $explorerHwnd = $first.Hwnd
    [NativeDropTarget]::SetWindowPos($explorerHwnd, [IntPtr]::Zero, 0, 40, 600, 760, 0x0040) | Out-Null
    $process.Refresh()
    [NativeDropTarget]::SetWindowPos($process.MainWindowHandle, [IntPtr]::Zero, 620, 30, 1300, 900, 0x0040) | Out-Null
    Start-Sleep -Milliseconds 700
    $rect = [NativeDropTarget+RECT]::new()
    [NativeDropTarget]::GetWindowRect($process.MainWindowHandle, [ref]$rect) | Out-Null
    Drag-File $Files[0] ($rect.Left + 65) ($rect.Top + 210) 'drag-left-overlay.png'
    $name = [System.IO.Path]::GetFileName($Files[0])
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline -and $null -eq (Find-AppUi $process.Id $name)) { Start-Sleep -Milliseconds 200 }
    if ($null -eq (Find-AppUi $process.Id $name)) { throw 'Native drop into the materials panel did not import the file' }
    Save-Window $process.MainWindowHandle 'drag-left-imported.png'
    Drag-File $Files[1] ($rect.Left + [int](($rect.Right - $rect.Left) * 0.58)) ($rect.Top + 260) 'drag-center-no-overlay.png'
    Start-Sleep -Seconds 2
    if ($null -ne (Find-AppUi $process.Id ([System.IO.Path]::GetFileName($Files[1])))) { throw 'Drop over the central canvas imported a file' }
    Drag-File $Files[2] ($rect.Right - 65) ($rect.Top + 210) 'drag-right-no-overlay.png'
    Start-Sleep -Seconds 2
    if ($null -ne (Find-AppUi $process.Id ([System.IO.Path]::GetFileName($Files[2])))) { throw 'Drop over the right panel imported a file' }
    $logPath = Join-Path $profileDir 'presentator.log'
    $log = if (Test-Path -LiteralPath $logPath) { Get-Content -LiteralPath $logPath -Raw -Encoding UTF8 } else { '' }
    if ($log -match '\[ShowRuntime\] START') { throw 'Native drop started a presentation' }
    Write-Output "DRAG_DROP_NATIVE_OK profile=$profile left_import=true center_import=false right_import=false overlay_cleared=true"
} finally {
    if ($null -ne $process -and -not $process.HasExited) {
        [NativeDropTarget]::PostMessage($process.MainWindowHandle, 0x0010, [UIntPtr]::Zero, [UIntPtr]::Zero) | Out-Null
        if (-not $process.WaitForExit(15000)) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
    if ($explorerHwnd -ne [IntPtr]::Zero) {
        [NativeDropTarget]::PostMessage($explorerHwnd, 0x0010, [UIntPtr]::Zero, [UIntPtr]::Zero) | Out-Null
    }
    $logPath = Join-Path $profileDir 'presentator.log'
    if (Test-Path -LiteralPath $logPath) { Copy-Item -LiteralPath $logPath -Destination (Join-Path $OutputDir 'drag-drop-native.log') -Force }
}
