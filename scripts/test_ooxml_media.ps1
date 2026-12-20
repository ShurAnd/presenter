param(
    [string]$ExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [string]$OutDir = '',
    [switch]$RealAgents,
    [switch]$CapturePhases,
    [ValidateRange(1, 65535)][int]$Port = 16143,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'test_profile.ps1')
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'target\package143-evidence\ooxml' }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'Interactive desktop required' }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class OoxmlMediaWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool attachFlag);
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(uint pid);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hwnd);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    public struct RECT { public int Left, Top, Right, Bottom; }
    public struct POINT { public int X, Y; }
}
'@
$profile = New-TestProfileName ('media143-' + (Get-Date -Format 'HHmmss') + '-' + $PID)
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$profile\presentator.log"
$agentProfiles = @("$profile-lab-agent-01", "$profile-lab-agent-02")
$stdout = Join-Path $OutDir 'controller.out.log'
$stderr = Join-Path $OutDir 'controller.err.log'
$nativePlayingGate = Join-Path $OutDir 'native-playing.gate'
$nativePlayheadGate = Join-Path $OutDir 'native-playhead.gate'
$nativeAudioGate = Join-Path $OutDir 'native-audio-playhead.gate'
$controller = $null
$prepare = $null
$processes = @()
function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
    return ''
}
function Wait-Until([scriptblock]$condition, [string]$message) {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return }
        if ($null -ne $controller -and $controller.HasExited) { throw "Controller exited before condition: $message" }
        Start-Sleep -Milliseconds 25
    }
    throw $message
}
function Get-MediaShapeId([int]$slideId) {
    $shapeId = 0
    foreach ($match in [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $candidate = $match.Groups[1].Value | ConvertFrom-Json
        if ($candidate.action -eq 'media' -and $candidate.matched -eq $true -and $null -ne $candidate.media -and [int]$candidate.media.slide_id -eq $slideId) {
            $shapeId = [int]$candidate.media.shape_id
        }
    }
    if ($shapeId -le 0) { throw "Media Shape.Id is missing for slide_id=$slideId" }
    return $shapeId
}
function Wait-Marker([string]$marker) {
    Wait-Until { (Read-Log $controllerLog).Contains($marker) } "Marker timeout: $marker"
}
function Close-Owned([System.Diagnostics.Process]$process) {
    if ($null -eq $process -or $process.HasExited) { return }
    $process.CloseMainWindow() | Out-Null
    if (-not $process.WaitForExit(15000)) {
        $process.Kill()
        $process.WaitForExit(5000) | Out-Null
    }
}
function Enter-Foreground([IntPtr]$hwnd) {
    foreach ($attempt in 1..10) {
        $currentThread = [OoxmlMediaWindow]::GetCurrentThreadId()
        $foreground = [OoxmlMediaWindow]::GetForegroundWindow()
        $ownerPid = [uint32]0
        $foregroundThread = [OoxmlMediaWindow]::GetWindowThreadProcessId($foreground, [ref]$ownerPid)
        $targetThread = [OoxmlMediaWindow]::GetWindowThreadProcessId($hwnd, [ref]$ownerPid)
        $attachForeground = $foregroundThread -ne 0 -and $foregroundThread -ne $currentThread -and [OoxmlMediaWindow]::AttachThreadInput($currentThread, $foregroundThread, $true)
        $attachTarget = $targetThread -ne 0 -and $targetThread -ne $currentThread -and $targetThread -ne $foregroundThread -and [OoxmlMediaWindow]::AttachThreadInput($currentThread, $targetThread, $true)
        try {
            [OoxmlMediaWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
            [OoxmlMediaWindow]::BringWindowToTop($hwnd) | Out-Null
            if ($attempt -eq 3) {
                $titleRect = [OoxmlMediaWindow+RECT]::new()
                if ([OoxmlMediaWindow]::GetWindowRect($hwnd, [ref]$titleRect)) {
                    $titleX = [int](($titleRect.Left + $titleRect.Right) / 2)
                    $titleY = $titleRect.Top + 12
                    [OoxmlMediaWindow]::SetCursorPos($titleX, $titleY) | Out-Null
                    [OoxmlMediaWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
                    Start-Sleep -Milliseconds 60
                    [OoxmlMediaWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
                }
            }
            [OoxmlMediaWindow]::AllowSetForegroundWindow([uint32]::MaxValue) | Out-Null
            [OoxmlMediaWindow]::SetWindowPos($hwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
            [OoxmlMediaWindow]::SetForegroundWindow($hwnd) | Out-Null
            [OoxmlMediaWindow]::SetActiveWindow($hwnd) | Out-Null
            [OoxmlMediaWindow]::SetFocus($hwnd) | Out-Null
        } finally {
            if ($attachTarget) { [OoxmlMediaWindow]::AttachThreadInput($currentThread, $targetThread, $false) | Out-Null }
            if ($attachForeground) { [OoxmlMediaWindow]::AttachThreadInput($currentThread, $foregroundThread, $false) | Out-Null }
        }
        Start-Sleep -Milliseconds 120
        if ([OoxmlMediaWindow]::GetForegroundWindow() -eq $hwnd) { return }
    }
    throw "Controller foreground was not confirmed: actual=$([OoxmlMediaWindow]::GetForegroundWindow()) expected=$hwnd"
}
function Save-Main([string]$name) {
    $controller.Refresh()
    $rect = [OoxmlMediaWindow+RECT]::new()
    if (-not [OoxmlMediaWindow]::GetWindowRect($controller.MainWindowHandle, [ref]$rect)) { throw 'GetWindowRect failed' }
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
        $graphics.Dispose()
        $bitmap.Save((Join-Path $OutDir ($name + '.png')), [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bitmap.Dispose()
    }
}
function Invoke-MediaClick([string]$stage, [int]$slideId) {
    $marker = "OOXML_MEDIA_INPUT_READY stage=$stage"
    $script:mediaClickSnapshot = ''
    Wait-Until {
        $snapshot = Read-Log $controllerLog
        if ($snapshot.Contains($marker)) {
            $script:mediaClickSnapshot = $snapshot
            return $true
        }
        return $false
    } "Current stage marker is missing: $stage"
    $log = $script:mediaClickSnapshot
    $markerIndex = $log.LastIndexOf($marker, [StringComparison]::Ordinal)
    if ($markerIndex -lt 0) { throw "Current stage marker snapshot is invalid: $stage" }
    $current = $log.Substring(0, $markerIndex)
    $target = $null
    foreach ($match in [regex]::Matches($current, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $candidate = $match.Groups[1].Value | ConvertFrom-Json
        if ($candidate.action -eq 'media' -and $candidate.matched -eq $true -and $null -ne $candidate.media -and [int]$candidate.media.slide_id -eq $slideId) {
            $target = $candidate
        }
    }
    if ($null -eq $target) { throw "Current media DOM rect is missing for ${stage}: slide_id=$slideId" }
    $controller.Refresh()
    [OoxmlMediaWindow]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
    Enter-Foreground $controller.MainWindowHandle
    $x = [int]$target.x
    $y = [int]$target.y
    $point = [OoxmlMediaWindow+POINT]@{ X = $x; Y = $y }
    $hit = [OoxmlMediaWindow]::WindowFromPoint($point)
    $hitPid = [uint32]0
    [OoxmlMediaWindow]::GetWindowThreadProcessId($hit, [ref]$hitPid) | Out-Null
    $rootHwnd = [OoxmlMediaWindow]::GetAncestor($hit, 2)
    if ($hit -eq [IntPtr]::Zero -or $rootHwnd -ne $controller.MainWindowHandle) { throw "Media click target belongs to another window: hit=$hit root=$rootHwnd pid=$hitPid controller=$($controller.Id) hwnd=$($controller.MainWindowHandle)" }
    Save-Main ($stage + '-before')
    [OoxmlMediaWindow]::SetCursorPos($x, $y) | Out-Null
    Start-Sleep -Milliseconds 100
    [OoxmlMediaWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [OoxmlMediaWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    Write-Output "OOXML_MEDIA_INPUT stage=$stage slide_id=$slideId shape=$($target.media.shape_id) x=$x y=$y hwnd=$($controller.MainWindowHandle) hit=$hit dpi=$([OoxmlMediaWindow]::GetDpiForWindow($controller.MainWindowHandle)) real_input=true"
    Start-Sleep -Milliseconds 500
    Save-Main ($stage + '-after')
    [OoxmlMediaWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
}
function Get-AutoVideoPosition {
    $log = Read-Log $controllerLog
    $position = [int64]-1
    foreach ($match in [regex]::Matches($log, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $candidate = $match.Groups[1].Value | ConvertFrom-Json
        if ($candidate.action -ne 'media' -or $candidate.matched -ne $true -or $null -eq $candidate.media) { continue }
        if ([int]$candidate.media.slide_id -ne 256) { continue }
        if ($candidate.target -match 'playing=true:position_ms=(\d+)') {
            $position = [int64]$Matches[1]
        }
    }
    return $position
}
function Capture-VideoPhases {
    if ($RealAgents) { throw '-CapturePhases requires standalone OOXML without overlapping Native windows' }
    foreach ($phase in @(@{ Name = 'green'; Position = 4500 }, @{ Name = 'blue'; Position = 8100 })) {
        Wait-Until {
            if ((Read-Log $controllerLog).Contains('OOXML_MEDIA_INPUT_READY stage=click_video')) {
                throw "OOXML left slide 1 before capturing $($phase.Name) phase"
            }
            (Get-AutoVideoPosition) -ge $phase.Position
        } "OOXML video did not reach $($phase.Name) phase"
        $position = Get-AutoVideoPosition
        Enter-Foreground $controller.MainWindowHandle
        Save-Main ("auto-video-" + $phase.Name)
        Write-Output "OOXML_MEDIA_PHASE name=$($phase.Name) position_ms=$position slide_id=256 real_frame=true"
    }
}
function Assert-MediaTelemetry {
    $log = Read-Log $controllerLog
    $records = @()
    foreach ($match in [regex]::Matches($log, 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $candidate = $match.Groups[1].Value | ConvertFrom-Json
        if ($candidate.action -ne 'media' -or $candidate.matched -ne $true -or $null -eq $candidate.media) { continue }
        if ($candidate.target -notmatch 'playing=(true|false):position_ms=(\d+)') { continue }
        $records += [pscustomobject]@{
            SlideId = [int]$candidate.media.slide_id
            Playing = $Matches[1] -eq 'true'
            Position = [int64]$Matches[2]
        }
    }
    foreach ($slideId in @(256, 257, 258, 259)) {
        $media = @($records | Where-Object { $_.SlideId -eq $slideId })
        if ($media.Count -eq 0) { throw "OOXML media telemetry is missing for slide_id=$slideId" }
        if (-not ($media | Where-Object { $_.Playing -and $_.Position -gt 0 })) { throw "OOXML media did not advance for slide_id=$slideId" }
        if ($slideId -in @(257, 259) -and -not ($media | Where-Object { -not $_.Playing -and $_.Position -eq 0 })) {
            throw "On-click media started prematurely for slide_id=$slideId"
        }
    }
    if ($log -notmatch 'OOXML_MEDIA_OBSERVED stage=auto_video_pause[^\r\n]*playing=false') { throw 'OOXML video Pause was not confirmed' }
    if ($log -notmatch 'OOXML_MEDIA_OBSERVED stage=auto_video_resume[^\r\n]*playing=true') { throw 'OOXML video Resume was not confirmed' }
    if ($log -notmatch 'OOXML_MEDIA_CLICK video=true same_slide=true') { throw 'OOXML video click observation is missing' }
    if ($log -notmatch 'OOXML_MEDIA_CLICK audio=true same_slide=true close_during_play=true') { throw 'OOXML audio click observation is missing' }
    if ($log -notmatch 'EMBEDDED_PLAYER_PROBE OK kind=PowerPoint generation=1 closed=true') { throw 'OOXML Close/resource release was not confirmed' }
    Write-Output "OOXML_MEDIA_TELEMETRY OK records=$($records.Count) autoplay=true onclick_guard=true pause_resume=true close=true"
}
function Wait-NativeMediaObservation(
    [string[]]$profiles,
    [int]$slideNumber,
    [ValidateSet('Ready', 'Playing', 'Playhead')][string]$observation,
    [string]$gate = ''
) {
    $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($profiles[0])\presentator.log")) -match 'COM_OPEN') {
        $profiles[0]
    } else {
        $profiles[1]
    }
    $nativeLog = Join-Path $profileRoot "$nativeProfile\presentator.log"
    $shapeId = Get-MediaShapeId (255 + $slideNumber)
    $state = if ($observation -eq 'Ready') { '' } else { ' state=Some\(Playing\)' }
    $position = if ($observation -eq 'Playhead') { ' position=Some\([1-9]' } else { '' }
    $pattern = "MEDIA_STATUS slide=Some\($slideNumber\) shape=$shapeId$state$position"
    Wait-Until {
        if ((Read-Log $nativeLog) -match $pattern) {
            if ($gate) { Set-Content -LiteralPath $gate -Value 'confirmed' -Encoding ASCII }
            return $true
        }
        return $false
    } "Native media $observation was not confirmed for slide $slideNumber. Log: $nativeLog"
    Write-Output "OOXML_NATIVE_OBSERVED kind=$observation slide=$slideNumber profile=$nativeProfile"
}
if ($CapturePhases -and $RealAgents) { throw '-CapturePhases requires standalone OOXML without overlapping Native windows' }
$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_MEDIA = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = if ($CapturePhases) { '9000' } else { '700' }
if ($RealAgents) {
    $env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
    $env:PRESENTATOR_PROBE_NATIVE_PLAYING_GATE = $nativePlayingGate
    $env:PRESENTATOR_PROBE_NATIVE_PLAYHEAD_GATE = $nativePlayheadGate
    $env:PRESENTATOR_PROBE_NATIVE_AUDIO_GATE = $nativeAudioGate
}
try {
    if ($RealAgents) {
        $prepare = Start-Process -FilePath $ExePath -ArgumentList @(
            '--mode', 'controller', '--profile', $profile,
            '--lab', '--lab-agents', '2', '--lab-port', "$Port", '--lab-prepare-only'
        ) -PassThru
        if (-not $prepare.WaitForExit($TimeoutSeconds * 1000)) { throw 'Headless Lab profile preparation timeout' }
        if ($prepare.ExitCode -ne 0) { throw "Headless Lab profile preparation failed: $($prepare.ExitCode)" }
        $prepare = $null
    }
    $controller = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $profile, '--embedded-player-probe'
    ) -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    if ($RealAgents) {
        Start-Sleep -Milliseconds 700
        foreach ($agentProfile in $agentProfiles) {
            $agent = Start-Process -FilePath $ExePath -ArgumentList @(
                '--mode', 'agent', '--profile', $agentProfile, '--auto-connect', '--lab'
            ) -PassThru
            $processes += $agent
        }
    }
    if ($CapturePhases) { Capture-VideoPhases }
    Wait-Marker 'OOXML_MEDIA_INPUT_READY stage=click_video'
    if ($RealAgents) { Wait-NativeMediaObservation $agentProfiles 2 Ready }
    Invoke-MediaClick 'click_video' 257
    if ($RealAgents) {
        Wait-NativeMediaObservation $agentProfiles 2 Playing $nativePlayingGate
        Wait-NativeMediaObservation $agentProfiles 2 Playhead $nativePlayheadGate
    }
    Wait-Marker 'OOXML_MEDIA_INPUT_READY stage=click_audio'
    if ($RealAgents) { Wait-NativeMediaObservation $agentProfiles 4 Ready }
    Invoke-MediaClick 'click_audio' 259
    if ($RealAgents) {
        Wait-NativeMediaObservation $agentProfiles 4 Playing
        Wait-NativeMediaObservation $agentProfiles 4 Playhead $nativeAudioGate
    }
    if (-not $controller.WaitForExit($TimeoutSeconds * 1000)) { throw 'OOXML media probe did not close' }
    $exitCode = $controller.ExitCode
    if ($null -ne $exitCode -and $exitCode -ne 0) { throw "OOXML media probe failed with exit code $exitCode" }
    Assert-MediaTelemetry
    if ($RealAgents) {
        $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') { $agentProfiles[0] } else { $agentProfiles[1] }
        $rasterProfile = if ($nativeProfile -eq $agentProfiles[0]) { $agentProfiles[1] } else { $agentProfiles[0] }
        $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
        $rasterLog = Read-Log (Join-Path $profileRoot "$rasterProfile\presentator.log")
        $videoShape = Get-MediaShapeId 257
        $audioShape = Get-MediaShapeId 259
        if ($nativeLog -notmatch "MEDIA_STATUS slide=Some\(2\) shape=$videoShape state=Some\(Playing\) position=Some\([1-9]") { throw 'Native video playing position was not confirmed' }
        if ($nativeLog -notmatch "MEDIA_STATUS slide=Some\(4\) shape=$audioShape state=Some\(Playing\) position=Some\([1-9]") { throw 'Native audio playing position was not confirmed' }
        if ($nativeLog -notmatch "MEDIA_STATUS slide=Some\(2\) shape=$videoShape state=Some\(Paused\)") { throw 'Native video Pause was not confirmed' }
        if ($rasterLog -match 'MEDIA_ACCEPTED') { throw 'Raster received embedded media action' }
        Write-Output "OOXML_NATIVE_MEDIA OK native_profile=$nativeProfile video_position=true audio_position=true pause=true raster_static=true"
    }
    Write-Output "OOXML_MEDIA_LAB OK profile=$profile real_agents=$RealAgents evidence=$OutDir"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_MEDIA -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_NATIVE_PLAYING_GATE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_NATIVE_PLAYHEAD_GATE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_NATIVE_AUDIO_GATE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
}
