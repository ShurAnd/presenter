param(
    [string]$ExePath = '',
    [int]$TimeoutSeconds = 60,
    [string]$OutDir = '',
    [switch]$CloseDuringSwitch,
    [switch]$ReloadDuringSwitch
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $ExePath) { $ExePath = Join-Path $root 'target\release\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not [Environment]::UserInteractive) { throw 'An interactive Windows desktop is required.' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class RoleSwitchWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, UIntPtr wparam, UIntPtr lparam);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    public struct RECT { public int Left, Top, Right, Bottom; }
}
'@
function Text([int[]]$codes) { return -join ($codes | ForEach-Object { [char]$_ }) }
$settings = Text @(0x41D,0x430,0x441,0x442,0x440,0x43E,0x439,0x43A,0x438)
$switchAgent = Text @(0x41F,0x435,0x440,0x435,0x439,0x442,0x438,0x20,0x432,0x20,0x440,0x435,0x436,0x438,0x43C,0x20,0x410,0x433,0x435,0x43D,0x442)
$switchController = Text @(0x41F,0x435,0x440,0x435,0x439,0x442,0x438,0x20,0x432,0x20,0x440,0x435,0x436,0x438,0x43C,0x20,0x41E,0x43F,0x435,0x440,0x430,0x442,0x43E,0x440)
$profile = 'role-switch-gui-' + (Get-Date -Format 'HHmmss') + '-' + $PID
$profileDir = Join-Path $env:APPDATA "presenter\profiles\$profile"
$screenshots = if ($OutDir) { $OutDir } else { Join-Path $root 'docs\screenshots' }
New-Item -ItemType Directory -Force -Path $screenshots | Out-Null
function Focus-Main([System.Diagnostics.Process]$process) {
    $process.Refresh()
    if ($process.MainWindowHandle -eq 0) { throw 'Main window is unavailable' }
    [RoleSwitchWindow]::ShowWindowAsync($process.MainWindowHandle, 9) | Out-Null
    [RoleSwitchWindow]::SetForegroundWindow($process.MainWindowHandle) | Out-Null
    Start-Sleep -Milliseconds 150
}
function Find-Ui([int]$processId, [string]$name) {
    $processCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId)
    $nameCondition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::NameProperty, $name)
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Children, $processCondition)
    foreach ($window in $windows) {
        $items = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $nameCondition)
        if ($items.Count -gt 0) { return $items.Item(0) }
    }
    return $null
}
function Wait-Ui([int]$processId, [string]$name) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $item = Find-Ui $processId $name
        if ($null -ne $item) { return $item }
        Start-Sleep -Milliseconds 150
    }
    throw "UI element timeout: $name"
}
function Invoke-Ui([System.Diagnostics.Process]$process, [string]$name) {
    Focus-Main $process
    $item = Wait-Ui $process.Id $name
    try {
        $pattern = $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        if ($null -ne $pattern) {
            $pattern.Invoke()
            return
        }
    } catch { }
    $rect = $item.Current.BoundingRectangle
    if ($null -eq $rect -or $rect.Width -lt 1 -or $rect.Height -lt 1) { throw "UI element has no clickable rectangle: $name" }
    $x = [int]($rect.Left + $rect.Width / 2)
    $y = [int]($rect.Top + $rect.Height / 2)
    [RoleSwitchWindow]::SetCursorPos($x, $y) | Out-Null
    [RoleSwitchWindow]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [RoleSwitchWindow]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
}
function Wait-Title([System.Diagnostics.Process]$process, [string]$prefix) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $process.Refresh()
        if ($process.HasExited) { throw "Process exited during role switch: $($process.ExitCode)" }
        if ([string]$process.MainWindowTitle -like "$prefix*") { return }
        Start-Sleep -Milliseconds 150
    }
    throw "Window title timeout: $prefix; actual=$($process.MainWindowTitle)"
}
function Save-Main([System.Diagnostics.Process]$process, [string]$path) {
    Focus-Main $process
    $process.Refresh()
    $rect = [RoleSwitchWindow+RECT]::new()
    if (-not [RoleSwitchWindow]::GetWindowRect($process.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
}
$process = $null
try {
    $process = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'controller', '--profile', $profile) -PassThru
    [void](Wait-Ui $process.Id $settings)
    Invoke-Ui $process $settings
    [void](Wait-Ui $process.Id $switchAgent)
    $initialHwnd = $process.MainWindowHandle
    Save-Main $process (Join-Path $screenshots 'controller-role-switch-settings.png')
    if ($CloseDuringSwitch) {
        Invoke-Ui $process $switchAgent
        Start-Sleep -Milliseconds 80
        [RoleSwitchWindow]::PostMessage($process.MainWindowHandle, 0x0010, [UIntPtr]::Zero, [UIntPtr]::Zero) | Out-Null
        if (-not $process.WaitForExit(20000)) { throw 'Window close during role switch did not finish the process' }
        if ($process.ExitCode -ne 0) { throw "Close-during-switch exit code: $($process.ExitCode)" }
        $log = Get-Content -LiteralPath (Join-Path $profileDir 'presentator.log') -Raw -Encoding UTF8
        if ($log -notmatch '\[RoleSwitch\] phase=resources_confirmed') { throw 'Close-during-switch did not confirm old role resource release' }
        $settingsPath = Join-Path $profileDir 'presentator_settings.json'
        $savedMode = if (Test-Path -LiteralPath $settingsPath) {
            [string](Get-Content -LiteralPath $settingsPath -Raw -Encoding UTF8 | ConvertFrom-Json).app_mode
        } else { 'controller' }
        if ($savedMode -ne 'controller') { throw 'Close-during-switch unexpectedly started/persisted the new role' }
        Write-Output "ROLE_SWITCH_CLOSE_GUI_OK pid=$($process.Id) resources_confirmed=true new_role_started=false profile=$profile"
        return
    }
    Invoke-Ui $process $switchAgent
    if ($ReloadDuringSwitch) {
        Start-Sleep -Milliseconds 80
        Focus-Main $process
        [System.Windows.Forms.SendKeys]::SendWait('^r')
    } else {
        Start-Sleep -Milliseconds 180
        Save-Main $process (Join-Path $screenshots 'role-switching.png')
    }
    Wait-Title $process 'Presentator Agent'
    [void](Wait-Ui $process.Id $settings)
    Invoke-Ui $process $settings
    [void](Wait-Ui $process.Id $switchController)
    Save-Main $process (Join-Path $screenshots 'agent-role-switch-settings.png')
    $agentConfig = Get-Content -LiteralPath (Join-Path $profileDir 'fleet_settings.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $agentId = [string]$agentConfig.agent.agent_id
    if (-not $agentId) { throw 'AgentId was not created in Agent role' }
    Invoke-Ui $process $switchController
    Wait-Title $process 'Presentator v'
    [void](Wait-Ui $process.Id $settings)
    Invoke-Ui $process $settings
    [void](Wait-Ui $process.Id $switchAgent)
    $process.Refresh()
    if ($process.MainWindowHandle -ne $initialHwnd) { throw 'Role switch replaced the main HWND instead of reusing the Tauri shell' }
    $mainConfig = Get-Content -LiteralPath (Join-Path $profileDir 'presentator_settings.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ([string]$mainConfig.app_mode -ne 'controller') { throw "Saved app_mode is $($mainConfig.app_mode), expected controller" }
    $finalConfig = Get-Content -LiteralPath (Join-Path $profileDir 'fleet_settings.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    if ([string]$finalConfig.agent.agent_id -ne $agentId) { throw 'AgentId changed after Agent -> Controller' }
    [RoleSwitchWindow]::PostMessage($process.MainWindowHandle, 0x0010, [UIntPtr]::Zero, [UIntPtr]::Zero) | Out-Null
    if (-not $process.WaitForExit(20000)) { throw 'Created test process did not exit after WM_CLOSE' }
    if ($process.ExitCode -ne 0) { throw "Created test process exit code: $($process.ExitCode)" }
    if ($ReloadDuringSwitch) {
        $logLines = Get-Content -LiteralPath (Join-Path $profileDir 'presentator.log') -Encoding UTF8
        $bootCount = @($logLines | Where-Object { $_ -match '\[TauriFrontend\] BOOT script executed' }).Count
        if ($bootCount -lt 3) { throw "WebView reload during switch was not observed; BOOT count=$bootCount" }
    }
    $suffix = if ($ReloadDuringSwitch) { ' reload_during_switch=true' } else { '' }
    Write-Output "ROLE_SWITCH_GUI_OK pid=$($process.Id) transitions=2 same_hwnd=true profile=$profile agent_id_stable=true screenshots=3$suffix"
} finally {
    if ($null -ne $process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(15000)) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    }
}
