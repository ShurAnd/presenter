param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [string]$AnimationSlides = '',
    [string]$OutDir = '',
    [ValidateRange(1, 65535)][int]$Port = 16132,
    [ValidateRange(30, 180)][int]$TimeoutSeconds = 90,
    [switch]$Hyperlink,
    [switch]$Trigger,
    [string]$TriggerText = 'TRIGGER A',
    [string]$LinkText = 'GO TO SLIDE 2',
    [int]$TargetSlide = 2,
    [int]$ShapeId = 0,
    [int]$TextOccurrence = 0
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = "nav132-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
$agentProfiles = @("$controllerProfile-lab-agent-01", "$controllerProfile-lab-agent-02")
if ($AnimationSlides -and -not $OutDir) {
    $OutDir = Join-Path $root "target\fix1444-evidence\native-$stamp-$PID"
}
if ($OutDir) { New-Item -ItemType Directory -Force -Path $OutDir | Out-Null }
$processes = @()
$controller = $null
$prepare = $null

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HyperlinkGroupInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
}
'@

function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
    return ''
}
function Save-FailureScreen([string]$Suffix = 'failure') {
    $outDir = Join-Path $root 'review_packages\Presentator_package142_evidence'
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $path = Join-Path $outDir ("multi-trigger-" + $Suffix + "-" + $PID + '.png')
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    Write-Output "TRIGGER_FAILURE_SCREENSHOT $path"
}
function Save-NativeFrame([int]$Sequence) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $path = Join-Path $OutDir ("native-step-{0:D2}.png" -f $Sequence)
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        Write-Output "NATIVE_ANIMATION_FRAME sequence=$Sequence path=$path"
    } finally {
        $bitmap.Dispose()
    }
}
function Wait-Until([scriptblock]$condition, [int]$seconds, [string]$message) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return }
        if ((Read-Log $controllerLog) -match 'EMBEDDED_PLAYER_PROBE FAIL') {
            Save-FailureScreen
            throw 'Controller reported EMBEDDED_PLAYER_PROBE FAIL'
        }
        Start-Sleep -Milliseconds 250
    }
    throw $message
}
function Close-Owned([System.Diagnostics.Process]$process) {
    if ($null -eq $process -or $process.HasExited) { return }
    $process.CloseMainWindow() | Out-Null
    if (-not $process.WaitForExit(15000)) {
        $process.Kill()
        $process.WaitForExit(5000) | Out-Null
    }
}

$env:PRESENTATOR_PROBE_FILE = $File
if ($Hyperlink) {
    $env:PRESENTATOR_PROBE_HYPERLINK = '1'
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGETS = [string]$TargetSlide
} elseif ($Trigger) {
    $env:PRESENTATOR_PROBE_TRIGGER = '1'
    $env:PRESENTATOR_PROBE_TRIGGER_STAGES = '1'
} elseif ($AnimationSlides) {
    $env:PRESENTATOR_PROBE_ANIMATION = 'slides'
    $env:PRESENTATOR_PROBE_ANIMATION_SLIDES = $AnimationSlides
} else {
    $env:PRESENTATOR_PROBE_ANIMATION = 'long'
}
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = '500'
$env:PRESENTATOR_PROBE_STEP_HOLD_MS = $(if ($AnimationSlides) { '1200' } else { '200' })
try {
    $prepareArgs = @(
        '--mode', 'controller', '--profile', $controllerProfile,
        '--lab', '--lab-agents', '2', '--lab-port', "$Port", '--lab-prepare-only'
    )
    $prepare = Start-Process -FilePath $ExePath -ArgumentList $prepareArgs -PassThru
    if (-not $prepare.WaitForExit($TimeoutSeconds * 1000)) {
        throw 'Headless Lab profile preparation timeout'
    }
    if ($prepare.ExitCode -ne 0) {
        throw "Headless Lab profile preparation failed with exit code $($prepare.ExitCode)"
    }
    $prepare = $null

    $controller = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $controllerProfile, '--embedded-player-probe'
    ) -PassThru
    Start-Sleep -Milliseconds 700
    foreach ($profile in $agentProfiles) {
        $agent = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'agent', '--profile', $profile, '--auto-connect', '--lab'
        ) -PassThru
        $processes += $agent
    }
    if ($Hyperlink) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_INPUT_READY' } $TimeoutSeconds 'OOXML hyperlink input was not ready'
        $controller.Refresh()
        if ($controller.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable for hyperlink input' }
        [HyperlinkGroupInput]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        foreach ($focusAttempt in 1..10) {
            [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 200
            if ([HyperlinkGroupInput]::GetForegroundWindow() -eq $controller.MainWindowHandle) { break }
            if ($focusAttempt -eq 10) { throw 'Controller foreground HWND was not confirmed for hyperlink input' }
        }
        $found = 0
        $target = $null
        $log = Read-Log $controllerLog
        $lines = [regex]::Matches($log, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')
        foreach ($match in $lines) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.matched -eq $true -and $region.text -eq $LinkText -and ($ShapeId -eq 0 -or $region.shape_id -eq $ShapeId)) {
                if ($found -eq $TextOccurrence) { $target = $region; break }
                $found += 1
            }
        }
        if ($null -eq $target) { throw "No matched hyperlink target in Controller log: $LinkText shape=$ShapeId" }
        if (-not [HyperlinkGroupInput]::SetCursorPos([int]$target.x, [int]$target.y)) { throw 'SetCursorPos failed' }
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        Write-Output "HYPERLINK_GROUP_BEFORE_INPUT foreground=$([HyperlinkGroupInput]::GetForegroundWindow()) controller=$($controller.MainWindowHandle)"
        [HyperlinkGroupInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [HyperlinkGroupInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
        Write-Output "HYPERLINK_GROUP_PHYSICAL_INPUT text=$LinkText shape=$ShapeId occurrence=$TextOccurrence x=$($target.x) y=$($target.y) foreground=$([HyperlinkGroupInput]::GetForegroundWindow()) controller=$($controller.MainWindowHandle)"
        Wait-Until { (Read-Log $controllerLog) -match "OOXML_HYPERLINK_GROUP_OBSERVED stage=1 target=$TargetSlide" } $TimeoutSeconds 'Native+Raster did not observe hyperlink target'
    }
    if ($Trigger) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_TRIGGER_INPUT_READY stage=1' } $TimeoutSeconds 'OOXML trigger input was not ready'
        $controller.Refresh()
        if ($controller.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable for trigger input' }
        [HyperlinkGroupInput]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        Start-Sleep -Milliseconds 250
        if ([HyperlinkGroupInput]::GetForegroundWindow() -ne $controller.MainWindowHandle) { throw 'Controller foreground HWND was not confirmed for trigger input' }
        $target = $null
        $matches = [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')
        foreach ($match in $matches) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.action -eq 'trigger' -and $region.matched -eq $true -and ([string]$region.text).StartsWith($TriggerText)) { $target = $region }
        }
        if ($null -eq $target) { throw "No current matched trigger target: $TriggerText" }
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        [HyperlinkGroupInput]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        Start-Sleep -Milliseconds 100
        if ([HyperlinkGroupInput]::GetForegroundWindow() -ne $controller.MainWindowHandle) { throw 'Controller foreground changed before trigger input' }
        if (-not [HyperlinkGroupInput]::SetCursorPos([int]$target.x, [int]$target.y)) { throw 'SetCursorPos failed' }
        Start-Sleep -Milliseconds 80
        [HyperlinkGroupInput]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
        [HyperlinkGroupInput]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
        Write-Output "TRIGGER_GROUP_PHYSICAL_INPUT text=$TriggerText shape=$($target.shape_id) target=$($target.target) x=$($target.x) y=$($target.y) method=latest_current_dom_rect"
        foreach ($captureAttempt in 1..200) {
            $nativeInput = (Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'PPT_TRIGGER_INPUT'
            $nativeInput = $nativeInput -or ((Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")) -match 'PPT_TRIGGER_INPUT')
            if ($nativeInput) {
                Save-FailureScreen 'input'
                break
            }
            Start-Sleep -Milliseconds 10
        }
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_TRIGGER_OBSERVED stage=1.*native_required=true' } $TimeoutSeconds 'Native trigger visual observation was not confirmed'
    }
    if ($AnimationSlides) {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds + 90)
        $captured = 0
        while (-not $controller.WaitForExit(250)) {
            if ((Get-Date) -ge $deadline) { throw "Targeted Native animation probe timeout. Log: $controllerLog" }
            $steps = [regex]::Matches((Read-Log $controllerLog), 'NATIVE_ANIMATION_STEP slide=')
            while ($captured -lt $steps.Count) {
                $captured += 1
                Start-Sleep -Milliseconds 300
                Save-NativeFrame $captured
            }
        }
        if ($captured -eq 0) { throw 'No confirmed Native animation frames were captured' }
    } elseif (-not $controller.WaitForExit($TimeoutSeconds * 1000 + 90000)) {
        throw "Real multi-Agent probe timeout. Log: $controllerLog"
    }
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'EMBEDDED_PLAYER_PROBE|NATIVE_ACTION_(SENT|TERMINAL)|OOXML_NAV_OUTCOME'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Real multi-Agent probe failed with exit code $($controller.ExitCode)"
    }
    if ($AnimationSlides) {
        foreach ($slide in ($AnimationSlides -split ',')) {
            if ($log -notmatch "NATIVE_ANIMATION_SMOKE slide=$($slide.Trim()) ") {
                throw "Targeted Native animation slide did not pass: $slide"
            }
        }
        if ($log -match 'NATIVE_STALE_BASELINE_WITHHELD') {
            throw 'Targeted Native animation was withheld by stale baseline'
        }
    }
    $progress = ([regex]::Matches($log, 'AGENT_PROGRESS')).Count
    if ($progress -ne 2) { throw "Expected two per-Agent progress traces, got $progress" }
    $firstAgentLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")
    $secondAgentLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")
    $nativeLog = if ($firstAgentLog -match 'COM_OPEN') { $firstAgentLog } else { $secondAgentLog }
    $rasterLog = if ($firstAgentLog -match 'COM_OPEN') { $secondAgentLog } else { $firstAgentLog }
    $combined = $nativeLog + $rasterLog
    if (-not $Hyperlink -and $combined -notmatch 'NATIVE_NAV_ACTION_DISPATCHED') {
        throw 'No real NativeAction execution trace was found'
    }
    if ($Trigger -and $nativeLog -notmatch 'NATIVE_TRIGGER_EXECUTED.*visual_change=true') {
        throw 'No confirmed Native trigger visual_change=true trace was found'
    }
    Write-Output "MULTI_AGENT_NAVIGATION OK profile=$controllerProfile agents=2 mixed=native_raster progress=$progress"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER_STAGES -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION_SLIDES -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_STEP_HOLD_MS -ErrorAction SilentlyContinue
}
