param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [string]$AnimationSlides = '',
    [string]$AgentModes = '',
    [string]$ForcedMode = '',
    [switch]$Reopen,
    [switch]$ReturnAuto,
    [switch]$CloseDuringOpen,
    [switch]$Scenes,
    [switch]$Media,
    [switch]$Chairman,
    [string]$SecondFile = '',
    [string]$ThirdFile = '',
    [string]$FourthFile = '',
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
$isPowerPointProbe = [IO.Path]::GetExtension($File).ToLowerInvariant() -in @('.pptx', '.ppsx')
if ($SecondFile) { $SecondFile = (Resolve-Path -LiteralPath $SecondFile).Path }
if ($ThirdFile) { $ThirdFile = (Resolve-Path -LiteralPath $ThirdFile).Path }
if ($FourthFile) { $FourthFile = (Resolve-Path -LiteralPath $FourthFile).Path }
if ($ThirdFile -and -not $SecondFile) { throw 'ThirdFile requires SecondFile' }
if ($FourthFile -and -not $ThirdFile) { throw 'FourthFile requires ThirdFile' }
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = "nav132-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
[string[]]$modeList = if ($AgentModes) { @($AgentModes -split ',' | ForEach-Object { $_.Trim().ToLowerInvariant() }) } else { @('native', 'raster') }
[string[]]$agentProfiles = @(for ($index = 1; $index -le $modeList.Count; $index += 1) {
    "$controllerProfile-lab-agent-{0:D2}" -f $index
})
if (($AnimationSlides -or $Scenes -or $Chairman) -and -not $OutDir) {
    $OutDir = Join-Path $root "target\fix1445-evidence\native-$stamp-$PID"
}
if ($OutDir) { New-Item -ItemType Directory -Force -Path $OutDir | Out-Null }
$processes = @()
$controller = $null
$prepare = $null
$resourceSamples = @()
$lastResourceSample = (Get-Date).AddSeconds(-2)
$chairmanReady = Join-Path $root "target\fix1445-chairman-$PID.ready"
$chairmanDone = Join-Path $root "target\fix1445-chairman-$PID.done"

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HyperlinkGroupInput {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static int VisibleWindows(uint wanted) {
        int count = 0;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            if (pid == wanted && IsWindowVisible(hwnd)) count++;
            return true;
        }, IntPtr.Zero);
        return count;
    }
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
}
'@

function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
    return ''
}
function Save-FailureScreen([string]$Suffix = 'failure') {
    if ($env:PRESENTATOR_PROBE_VISUAL_NO_DESKTOP -eq '1') {
        Write-Output 'DESKTOP_SCREENSHOT SKIPPED controlled visual capture mode'
        return
    }
    $outDir = Join-Path $root 'target\test-results\multi-agent-navigation'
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
function Save-NativeFrame([int]$Sequence, [string]$Marker) {
    $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $path = Join-Path $OutDir ("native-step-{0:D2}.png" -f $Sequence)
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        Write-Output "NATIVE_ANIMATION_FRAME sequence=$Sequence path=$path $Marker"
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
function Enter-GroupForeground([IntPtr]$hwnd) {
    foreach ($attempt in 1..10) {
        $currentThread = [HyperlinkGroupInput]::GetCurrentThreadId()
        $foreground = [HyperlinkGroupInput]::GetForegroundWindow()
        $foregroundPid = [uint32]0
        $controllerPid = [uint32]0
        $foregroundThread = [HyperlinkGroupInput]::GetWindowThreadProcessId($foreground, [ref]$foregroundPid)
        $targetThread = [HyperlinkGroupInput]::GetWindowThreadProcessId($hwnd, [ref]$controllerPid)
        $attachForeground = $foregroundThread -ne 0 -and $foregroundThread -ne $currentThread -and [HyperlinkGroupInput]::AttachThreadInput($currentThread, $foregroundThread, $true)
        $attachTarget = $targetThread -ne 0 -and $targetThread -ne $currentThread -and $targetThread -ne $foregroundThread -and [HyperlinkGroupInput]::AttachThreadInput($currentThread, $targetThread, $true)
        try {
            [HyperlinkGroupInput]::ShowWindowAsync($hwnd, 9) | Out-Null
            [HyperlinkGroupInput]::BringWindowToTop($hwnd) | Out-Null
            [HyperlinkGroupInput]::AllowSetForegroundWindow([uint32]::MaxValue) | Out-Null
            [HyperlinkGroupInput]::SetWindowPos($hwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
            [HyperlinkGroupInput]::SetForegroundWindow($hwnd) | Out-Null
            [HyperlinkGroupInput]::SetActiveWindow($hwnd) | Out-Null
            [HyperlinkGroupInput]::SetFocus($hwnd) | Out-Null
        } finally {
            if ($attachTarget) { [HyperlinkGroupInput]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null }
            if ($attachForeground) { [HyperlinkGroupInput]::AttachThreadInput($currentThread, $foregroundThread, $false) | Out-Null }
        }
        Start-Sleep -Milliseconds 120
        if ([HyperlinkGroupInput]::GetForegroundWindow() -eq $hwnd) { return }
    }
    $actual = [HyperlinkGroupInput]::GetForegroundWindow()
    $actualPid = [uint32]0
    [HyperlinkGroupInput]::GetWindowThreadProcessId($actual, [ref]$actualPid) | Out-Null
    throw "Controller foreground was not confirmed: actual=$actual pid=$actualPid expected=$hwnd"
}
function Sample-Resources([string]$Phase, [switch]$Force) {
    $now = Get-Date
    if (-not $Force -and ($now - $script:lastResourceSample).TotalSeconds -lt 5) { return }
    $script:lastResourceSample = $now
    $roots = @($controller, $processes) | Where-Object { $null -ne $_ -and -not $_.HasExited }
    if ($roots.Count -eq 0) { return }
    $idSet = [System.Collections.Generic.HashSet[int]]::new()
    foreach ($rootProcess in $roots) { [void]$idSet.Add([int]$rootProcess.Id) }
    $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Select-Object ProcessId, ParentProcessId)
    do {
        $added = $false
        foreach ($item in $all) {
            if ($idSet.Contains([int]$item.ParentProcessId) -and $idSet.Add([int]$item.ProcessId)) { $added = $true }
        }
    } while ($added)
    $running = @(Get-Process -Id @($idSet) -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) { return }
    $ram = ($running | Measure-Object WorkingSet64 -Sum).Sum
    $cpu = ($running | Measure-Object CPU -Sum).Sum
    $threads = ($running | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum
    $handles = ($running | Measure-Object HandleCount -Sum).Sum
    $visibleHwnds = 0
    foreach ($item in $running) { $visibleHwnds += [HyperlinkGroupInput]::VisibleWindows([uint32]$item.Id) }
    $row = [PSCustomObject]@{
        timestamp = $now.ToString('o'); phase = $Phase; processes = $running.Count
        ram_bytes = [int64]$ram; cpu_seconds = [double]$cpu
        threads = [int]$threads; handles = [int]$handles; visible_hwnds = [int]$visibleHwnds
    }
    $script:resourceSamples = @($script:resourceSamples) + $row
    Write-Output "RESOURCE_SAMPLE phase=$Phase processes=$($running.Count) ram_mb=$([math]::Round($ram / 1MB, 1)) cpu_seconds=$([math]::Round($cpu, 2)) threads=$threads handles=$handles visible_hwnds=$visibleHwnds"
}

$env:PRESENTATOR_PROBE_FILE = $File
if ($SecondFile) { $env:PRESENTATOR_PROBE_SECOND_FILE = $SecondFile }
if ($ThirdFile) { $env:PRESENTATOR_PROBE_THIRD_FILE = $ThirdFile }
if ($FourthFile) { $env:PRESENTATOR_PROBE_FOURTH_FILE = $FourthFile }
if ($Media) {
    $env:PRESENTATOR_PROBE_MEDIA = '1'
    $env:PRESENTATOR_PROBE_MEDIA_COMMANDS_ONLY = '1'
} elseif ($Hyperlink) {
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
if ($AgentModes) { $env:PRESENTATOR_PROBE_AUTO_GROUP = '1' }
$env:PRESENTATOR_PROBE_AGENT_COUNT = [string]$modeList.Count
if ($ForcedMode) { $env:PRESENTATOR_PROBE_FORCED_DISPLAY_MODE = $ForcedMode }
if ($Reopen) { $env:PRESENTATOR_PROBE_REOPEN = '1' }
if ($ReturnAuto) { $env:PRESENTATOR_PROBE_RETURN_AUTO = '1' }
if ($CloseDuringOpen) { $env:PRESENTATOR_PROBE_CLOSE_DURING_OPEN = '1' }
if ($Scenes) {
    $env:PRESENTATOR_PROBE_SCENES = '1'
    $env:PRESENTATOR_PROBE_SCENE_VISUAL = '1'
}
if ($Chairman) {
    $env:PRESENTATOR_PROBE_SHARED_CHAIRMAN = '1'
    $env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT = '1'
    $env:PRESENTATOR_PROBE_CHAIRMAN_READY = $chairmanReady
    $env:PRESENTATOR_PROBE_CHAIRMAN_DONE = $chairmanDone
}
$env:PRESENTATOR_PROBE_HOLD_MS = '500'
$env:PRESENTATOR_PROBE_STEP_HOLD_MS = $(if ($AnimationSlides) { '1200' } else { '200' })
try {
    $prepareArgs = @(
        '--mode', 'controller', '--profile', $controllerProfile,
        '--lab', '--lab-agents', "$($modeList.Count)", '--lab-port', "$Port", '--lab-prepare-only'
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
    for ($index = 0; $index -lt $agentProfiles.Count; $index += 1) {
        $profile = $agentProfiles[$index]
        $previousMode = $env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE
        if ($AgentModes) { $env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE = $modeList[$index] }
        Write-Output "LAB_AGENT_LAUNCH index=$($index + 1) profile=$profile mode=$($modeList[$index])"
        if ($env:PRESENTATOR_PROBE_IMAGE_RECOVERY) {
            if ($index -eq 0) { $env:PRESENTATOR_PROBE_AGENT_IMAGE_FAILURE = '1' }
            else { Remove-Item Env:PRESENTATOR_PROBE_AGENT_IMAGE_FAILURE -ErrorAction SilentlyContinue }
        }
        $agent = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'agent', '--profile', $profile, '--auto-connect', '--lab'
        ) -PassThru
        $env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE = $previousMode
        $processes += $agent
        if ($env:PRESENTATOR_PROBE_IMAGE_RECOVERY) {
            Remove-Item Env:PRESENTATOR_PROBE_AGENT_IMAGE_FAILURE -ErrorAction SilentlyContinue
        }
    }
    if ($Hyperlink) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_INPUT_READY' } $TimeoutSeconds 'OOXML hyperlink input was not ready'
        $controller.Refresh()
        if ($controller.MainWindowHandle -eq 0) { throw 'Controller main window is unavailable for hyperlink input' }
        [HyperlinkGroupInput]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [HyperlinkGroupInput]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        Enter-GroupForeground $controller.MainWindowHandle
        $found = 0
        $target = $null
        $log = Read-Log $controllerLog
        $lines = [regex]::Matches($log, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')
        foreach ($match in $lines) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.matched -eq $true -and ([string]$region.text).StartsWith($LinkText) -and ($ShapeId -eq 0 -or $region.shape_id -eq $ShapeId)) {
                if ($found -eq $TextOccurrence) { $target = $region; break }
                $found += 1
            }
        }
        if ($null -eq $target) { throw "No matched hyperlink target in Controller log: $LinkText shape=$ShapeId" }
        if (-not [HyperlinkGroupInput]::SetCursorPos([int]$target.x, [int]$target.y)) { throw 'SetCursorPos failed' }
        Enter-GroupForeground $controller.MainWindowHandle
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
        Enter-GroupForeground $controller.MainWindowHandle
        $target = $null
        $matches = [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')
        foreach ($match in $matches) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.action -eq 'trigger' -and $region.matched -eq $true -and ([string]$region.text).StartsWith($TriggerText)) { $target = $region }
        }
        if ($null -eq $target) { throw "No current matched trigger target: $TriggerText" }
        Enter-GroupForeground $controller.MainWindowHandle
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
    if ($AnimationSlides -and ($modeList -contains 'native')) {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds + 90)
        $captured = 0
        while (-not $controller.WaitForExit(250)) {
            Sample-Resources 'animation'
            if ((Get-Date) -ge $deadline) { throw "Targeted Native animation probe timeout. Log: $controllerLog" }
            $steps = [regex]::Matches((Read-Log $controllerLog), 'NATIVE_ANIMATION_STEP [^\r\n]+')
            while ($captured -lt $steps.Count) {
                $marker = $steps[$captured].Value
                $captured += 1
                Start-Sleep -Milliseconds 300
                Save-NativeFrame $captured $marker
            }
        }
        if ($captured -eq 0) { throw 'No confirmed Native animation frames were captured' }
    } elseif ($Chairman) {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds + 120)
        $handled = @{}
        while (-not $controller.WaitForExit(100)) {
            Sample-Resources 'chairman'
            if ((Get-Date) -ge $deadline) { throw "Shared Chairman probe timeout. Log: $controllerLog" }
            if ((Read-Log $controllerLog) -match 'EMBEDDED_PLAYER_PROBE FAIL') { throw 'Controller reported Chairman probe failure' }
            if (Test-Path -LiteralPath $chairmanReady -PathType Leaf) {
                $marker = (Get-Content -LiteralPath $chairmanReady -Raw -Encoding ASCII).Trim()
                if ($marker -match '^\d+:(next|previous)$' -and -not $handled.ContainsKey($marker)) {
                    $agentIndex = -1
                    for ($index = 0; $index -lt $agentProfiles.Count; $index += 1) {
                        $agentLog = Read-Log (Join-Path $profileRoot "$($agentProfiles[$index])\presentator.log")
                        if ($modeList[$index] -eq 'pse' -and $agentLog -match 'CHAIRMAN_RECEIPT[^\r\n]*present=true') {
                            $agentIndex = $index
                            break
                        }
                    }
                    if ($agentIndex -lt 0) { throw 'Chairman PSE Agent was not identified by CHAIRMAN_RECEIPT' }
                    Write-Output "PSE_CHAIRMAN_TARGET index=$agentIndex profile=$($agentProfiles[$agentIndex])"
                    $agentProcess = $processes[$agentIndex]
                    $agentProcess.Refresh()
                    $hwnd = $agentProcess.MainWindowHandle
                    if ($hwnd -eq 0) { throw 'PSE Chairman window HWND is unavailable' }
                    [HyperlinkGroupInput]::ShowWindowAsync($hwnd, 9) | Out-Null
                    $currentThread = [HyperlinkGroupInput]::GetCurrentThreadId()
                    $windowPid = 0
                    $targetThread = [HyperlinkGroupInput]::GetWindowThreadProcessId($hwnd, [ref]$windowPid)
                    $foregroundBefore = [HyperlinkGroupInput]::GetForegroundWindow()
                    $foregroundThread = [HyperlinkGroupInput]::GetWindowThreadProcessId($foregroundBefore, [ref]$windowPid)
                    [HyperlinkGroupInput]::AttachThreadInput($currentThread, $targetThread, $true) | Out-Null
                    [HyperlinkGroupInput]::AttachThreadInput($currentThread, $foregroundThread, $true) | Out-Null
                    [HyperlinkGroupInput]::BringWindowToTop($hwnd) | Out-Null
                    [HyperlinkGroupInput]::SetForegroundWindow($hwnd) | Out-Null
                    [HyperlinkGroupInput]::SetActiveWindow($hwnd) | Out-Null
                    [HyperlinkGroupInput]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null
                    [HyperlinkGroupInput]::AttachThreadInput($currentThread, $foregroundThread, $false) | Out-Null
                    Start-Sleep -Milliseconds 150
                    $actualForeground = [HyperlinkGroupInput]::GetForegroundWindow()
                    $foregroundPid = 0
                    [HyperlinkGroupInput]::GetWindowThreadProcessId($actualForeground, [ref]$foregroundPid) | Out-Null
                    if ($actualForeground -ne $hwnd -and $foregroundPid -ne $agentProcess.Id) { throw "PSE Chairman foreground belongs to another process: actual=$actualForeground pid=$foregroundPid expected=$hwnd agent_pid=$($agentProcess.Id)" }
                    $key = if ($marker.EndsWith(':next')) { 0x27 } else { 0x25 }
                    [HyperlinkGroupInput]::keybd_event($key, 0, 0, [UIntPtr]::Zero)
                    Start-Sleep -Milliseconds 60
                    [HyperlinkGroupInput]::keybd_event($key, 0, 2, [UIntPtr]::Zero)
                    Set-Content -LiteralPath $chairmanDone -Value $marker -Encoding ASCII
                    $writtenMarker = if (Test-Path -LiteralPath $chairmanDone) { (Get-Content -LiteralPath $chairmanDone -Raw -Encoding ASCII).Trim() } else { '<missing>' }
                    Write-Output "PSE_CHAIRMAN_DONE_FILE path=$chairmanDone marker=$writtenMarker expected=$marker"
                    $handled[$marker] = $true
                    Write-Output "PSE_CHAIRMAN_INPUT marker=$marker hwnd=$hwnd foreground=true"
                }
            }
        }
        if ($handled.Count -lt 3) { throw "Expected three PSE Chairman inputs, got $($handled.Count)" }
    } elseif ($Scenes) {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds + 180)
        $captured = 0
        $scenePhase = ''
        $lastCapture = (Get-Date).AddSeconds(-1)
        $phaseChanged = Get-Date
        while (-not $controller.WaitForExit(50)) {
            Sample-Resources 'scenes'
            if ((Get-Date) -ge $deadline) { throw "Scene visual probe timeout. Log: $controllerLog" }
            $currentLog = Read-Log $controllerLog
            if ($currentLog -match 'EMBEDDED_PLAYER_PROBE FAIL') { throw 'Controller reported scene probe failure' }
            $sceneMarkers = [regex]::Matches($currentLog, 'SCENE_OBSERVED kind=(\w+)')
            if ($sceneMarkers.Count -gt 0) {
                $latestPhase = $sceneMarkers[$sceneMarkers.Count - 1].Groups[1].Value
                if ($latestPhase -ne $scenePhase) { $phaseChanged = Get-Date }
                $scenePhase = $latestPhase
            }
            $now = Get-Date
            $capture = $scenePhase -eq 'Timer' -or ($scenePhase -eq 'Background' -and ($now - $phaseChanged).TotalMilliseconds -le 500) -or ($scenePhase -eq 'Clock' -and ($now.Second -ge 58 -or $now.Second -le 2))
            if ($capture -and ($now - $lastCapture).TotalMilliseconds -ge 100) {
                $captured += 1
                Save-NativeFrame $captured "SCENE_FRAME phase=$scenePhase local=$($now.ToString('HH:mm:ss.fff'))"
                $lastCapture = $now
            }
        }
        if ($captured -eq 0) { throw 'No scene frames were captured' }
        $sceneLog = Read-Log $controllerLog
        if ($sceneLog -notmatch 'CLOCK_MINUTE_CHANGED' -or $sceneLog -notmatch 'TIMER_UPDATES') {
            throw 'Scene probe did not cross a minute boundary and several timer updates'
        }
    } else {
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds + 90)
        while (-not $controller.WaitForExit(250)) {
            Sample-Resources 'probe'
            if ((Get-Date) -ge $deadline) { throw "Real multi-Agent probe timeout. Log: $controllerLog" }
        }
    }
    Sample-Resources 'after_close' -Force
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'EMBEDDED_PLAYER_PROBE|NATIVE_ACTION_(SENT|TERMINAL)|OOXML_NAV_OUTCOME'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Real multi-Agent probe failed with exit code $($controller.ExitCode)"
    }
    $actualModes = @([regex]::Matches($log, 'AGENT_ENGINE .* selected=Some\((\w+)\)') | ForEach-Object { $_.Groups[1].Value.ToLowerInvariant() })
    $expectedModes = @(if ($ForcedMode -and $ForcedMode -ne 'auto') { for ($index = 0; $index -lt $modeList.Count; $index += 1) { $ForcedMode.ToLowerInvariant() } } else { $modeList })
    $actualKey = @($actualModes | Sort-Object) -join ','
    $expectedKey = @($expectedModes | Sort-Object) -join ','
    if ($isPowerPointProbe -and -not $CloseDuringOpen -and -not $env:PRESENTATOR_PROBE_RESET_DURING_OPEN -and $actualKey -ne $expectedKey) {
        throw "Actual Agent engines differ from requested: actual=$actualKey expected=$expectedKey"
    }
    if ($ReturnAuto) {
        $autoModes = @([regex]::Matches($log, 'AGENT_ENGINE_AUTO .* actual=Some\((\w+)\)') | ForEach-Object { $_.Groups[1].Value.ToLowerInvariant() })
        $autoKey = @($autoModes | Sort-Object) -join ','
        $preferenceKey = @($modeList | Sort-Object) -join ','
        if ($autoKey -ne $preferenceKey) {
            throw "Return to Agent preferences failed: actual=$autoKey expected=$preferenceKey"
        }
    }
    if ($AnimationSlides -and ($modeList -contains 'native')) {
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
    if (-not $CloseDuringOpen -and -not $env:PRESENTATOR_PROBE_RESET_DURING_OPEN -and $progress -ne $agentProfiles.Count) { throw "Expected $($agentProfiles.Count) per-Agent progress traces, got $progress" }
    $agentLogs = @($agentProfiles | ForEach-Object {
        Read-Log (Join-Path $profileRoot "$_\presentator.log")
    })
    $nativeLog = ($agentLogs | Where-Object { $_ -match 'COM_OPEN' } | Select-Object -First 1)
    $combined = $agentLogs -join "`n"
    for ($index = 0; $index -lt $agentProfiles.Count; $index += 1) {
        $releases = [regex]::Matches($agentLogs[$index], 'PLAYER_RESOURCE_RELEASED[^\r\n]+')
        if ($releases.Count -gt 0) {
            Write-Output "AGENT_RESOURCE_FINAL profile=$($agentProfiles[$index]) $($releases[$releases.Count - 1].Value)"
        }
    }
    $resetMetrics = [regex]::Matches($combined, 'RESET_METRICS[^\r\n]+')
    Write-Output "AGENT_EMERGENCY_METRICS count=$($resetMetrics.Count) last=$(if ($resetMetrics.Count) { $resetMetrics[$resetMetrics.Count - 1].Value } else { 'NONE' })"
    if ($isPowerPointProbe -and -not $CloseDuringOpen -and -not $env:PRESENTATOR_PROBE_RESET_DURING_OPEN -and -not $Hyperlink -and -not $Scenes -and -not $Media -and -not $SecondFile -and -not $Chairman -and -not $ForcedMode -and -not $env:PRESENTATOR_PROBE_SIMPLE_NAVIGATION -and ($modeList -contains 'native') -and $combined -notmatch 'NATIVE_NAV_ACTION_DISPATCHED') {
        throw 'No real NativeAction execution trace was found'
    }
    if (-not $Hyperlink -and -not $CloseDuringOpen -and -not $env:PRESENTATOR_PROBE_RESET_DURING_OPEN -and -not $Scenes -and -not $SecondFile -and ($modeList -contains 'pse') -and $combined -notmatch 'PSE_(ACTION|GOTO)_QUEUED') {
        throw 'No real PSE semantic action trace was found'
    }
    if ($Chairman) {
        foreach ($action in @('next', 'previous')) {
            if ($log -notmatch "SHARED_CHAIRMAN chairman_$action .*mode=explicit") { throw "Missing explicit PSE Chairman outcome: $action" }
        }
        if ($log -notmatch 'SHARED_CHAIRMAN ASSIGN' -or $log -notmatch 'SHARED_CHAIRMAN REVOKE') { throw 'Chairman assignment/revoke evidence is missing' }
    }
    if ($isPowerPointProbe -and $SecondFile -and ($modeList -contains 'pse') -and -not $env:PRESENTATOR_PROBE_IMAGE_RECOVERY -and -not $env:PRESENTATOR_PROBE_MATERIAL_RETURN_MODE -and $log -notmatch 'MATERIAL_RETURN .* actual=Some\(Pse\)') {
        throw 'PSE Agent did not resume PSE after material lifecycle switch'
    }
    if ($Media -and ($modeList -contains 'pse')) {
        foreach ($control in @('Pause', 'Resume', 'Play')) {
            if ($combined -notmatch "PSE_MEDIA_OBSERVED.*control=$control") { throw "PSE media readback missing: $control" }
        }
    }
    if ($Trigger -and ($modeList -contains 'native') -and $nativeLog -notmatch 'NATIVE_TRIGGER_EXECUTED.*visual_change=true') {
        throw 'No confirmed Native trigger visual_change=true trace was found'
    }
    if ($OutDir -and $resourceSamples.Count -gt 0) {
        $resourcePath = Join-Path $OutDir 'resources.csv'
        $resourceSamples | Export-Csv -LiteralPath $resourcePath -NoTypeInformation -Encoding UTF8
        $peak = ($resourceSamples | Measure-Object ram_bytes -Maximum).Maximum
        $first = $resourceSamples[0]
        $last = $resourceSamples[$resourceSamples.Count - 1]
        $seconds = ([datetime]$last.timestamp - [datetime]$first.timestamp).TotalSeconds
        $averageCpu = if ($seconds -gt 0 -and [int]$first.processes -eq [int]$last.processes) {
            ($last.cpu_seconds - $first.cpu_seconds) / $seconds * 100
        } else { $null }
        $cpuText = if ($null -eq $averageCpu) { 'NOT_COMPARABLE' } else { [string][math]::Round($averageCpu, 1) }
        Write-Output "RESOURCE_SUMMARY samples=$($resourceSamples.Count) peak_ram_mb=$([math]::Round($peak / 1MB, 1)) average_cpu_percent=$cpuText path=$resourcePath"
    }
    Write-Output "MULTI_AGENT_NAVIGATION OK profile=$controllerProfile agents=$($agentProfiles.Count) modes=$($modeList -join ',') progress=$progress"
} catch {
    Write-Output "RUNNER_ERROR $($_.Exception.Message) at $($_.InvocationInfo.ScriptLineNumber): $($_.InvocationInfo.Line.Trim())"
    throw
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SECOND_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_THIRD_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_FOURTH_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER_STAGES -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_ANIMATION_SLIDES -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_AUTO_GROUP -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_AGENT_COUNT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_FORCED_DISPLAY_MODE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REOPEN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_RETURN_AUTO -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_MATERIAL_RETURN_MODE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CLOSE_DURING_OPEN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SCENES -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SCENE_VISUAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_MEDIA -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_MEDIA_COMMANDS_ONLY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SHARED_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_READY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_DONE -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $chairmanReady, $chairmanDone -Force -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_LAB_AGENT_DISPLAY_MODE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_STEP_HOLD_MS -ErrorAction SilentlyContinue
}
