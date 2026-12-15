param(
    [string]$ExePath = '',
    [string]$AgentExePath = '',
    [Parameter(Mandatory = $true)][string]$File,
    [ValidateRange(1, 65535)][int]$Port = 16134,
    [ValidateRange(60, 240)][int]$TimeoutSeconds = 150,
    [switch]$DeferPhysical,
    [switch]$Animation,
    [switch]$Explicit,
    [switch]$Concurrent,
    [switch]$Burst,
    [switch]$Hyperlink,
    [switch]$Trigger,
    [switch]$Clean
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $ExePath) { $ExePath = Join-Path $root 'target\debug\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$agentExe = if ($AgentExePath) { (Resolve-Path -LiteralPath $AgentExePath).Path } else { $ExePath }
if ($Concurrent -or $Burst -or $Trigger -or $Clean) { $Explicit = $true }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive desktop required' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class SharedChairmanWindow {
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetActiveWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hwnd, StringBuilder text, int count);
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    public static IntPtr FindSlideShow(uint wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, param) => {
            uint pid; GetWindowThreadProcessId(hwnd, out pid);
            var cls = new StringBuilder(64); GetClassNameW(hwnd, cls, 64);
            if (pid == wanted && IsWindowVisible(hwnd) && cls.ToString() == "screenClass") {
                found = hwnd; return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@
$stamp = Get-Date -Format 'HHmmss'
$controllerProfile = "shared1341-$stamp-$PID"
$profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
$controllerLog = Join-Path $profileRoot "$controllerProfile\presentator.log"
$agentProfiles = @("$controllerProfile-lab-agent-01", "$controllerProfile-lab-agent-02")
$ready = Join-Path $env:TEMP "presentator-shared-chairman-ready-$PID.txt"
$done = Join-Path $env:TEMP "presentator-shared-chairman-done-$PID.txt"
$processes = @()
$controller = $null
$prepare = $null
$chairmanPreparedCount = 0
function Read-Log([string]$path) {
    if (Test-Path -LiteralPath $path) { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 }
    return ''
}
function Wait-Until([scriptblock]$condition, [int]$seconds, [string]$message) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        if (& $condition) { return }
        if ($null -ne $controller -and $controller.HasExited) { throw "Controller exited before condition: $message" }
        Start-Sleep -Milliseconds 20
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
function Invoke-NativePrevious([IntPtr]$hwnd) {
    [SharedChairmanWindow]::mouse_event(0x08, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [SharedChairmanWindow]::mouse_event(0x10, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::MenuItem
    )
    $items = [System.Windows.Automation.AutomationElement]::RootElement.FindAll(
        [System.Windows.Automation.TreeScope]::Descendants,
        $condition
    )
    $names = @()
    foreach ($item in $items) {
        $name = $item.Current.Name
        $names += $name
        if ($name -match '^(Previous|Предыдущ|Назад)') {
            $pattern = $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
            $pattern.Invoke()
            Write-Host "SHARED_CHAIRMAN_PREVIOUS_MENU name=$name invoke=true"
            return 2
        }
    }
    if ($items.Count -ge 2) {
        $item = $items[1]
        $pattern = $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
        $pattern.Invoke()
        Write-Host "SHARED_CHAIRMAN_PREVIOUS_MENU index=1 invoke=true"
        return 2
    }
    Write-Output "SHARED_CHAIRMAN_PREVIOUS_MENU items=$($names -join '|')"
    return 0
}
function Prepare-ChairmanExplicitInput {
    Wait-Until {
        $first = Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")
        $second = Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")
        $first -match 'COM_OPEN' -or $second -match 'COM_OPEN'
    } $TimeoutSeconds 'Native COM_OPEN was not published before Chairman preparation'
    $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') { $agentProfiles[0] } else { $agentProfiles[1] }
    $nativeLogPath = Join-Path $profileRoot "$nativeProfile\presentator.log"
    $preparation = $chairmanPreparedCount + 1
    Wait-Until { [regex]::Matches((Read-Log $nativeLogPath), 'CHAIRMAN_INPUT_PREPARING').Count -ge $preparation } 30 "Chairman input preparation $preparation did not start"
    $nativeLog = Read-Log $nativeLogPath
    $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
    if ($pidMatches.Count -eq 0) { throw 'Native PowerPoint PID is missing during Chairman preparation' }
    $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
    $hwnd = [SharedChairmanWindow]::FindSlideShow($pptPid)
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Native slideshow HWND is missing during Chairman preparation' }
    [SharedChairmanWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
    [SharedChairmanWindow]::BringWindowToTop($hwnd) | Out-Null
    [SharedChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
    [SharedChairmanWindow]::SetActiveWindow($hwnd) | Out-Null
    Write-Output "SHARED_CHAIRMAN_PREPARE_INPUT profile=$nativeProfile pid=$pptPid hwnd=$hwnd foreground=$([SharedChairmanWindow]::GetForegroundWindow())"
    Wait-Until {
        $log = Read-Log $nativeLogPath
        [regex]::Matches($log, 'CHAIRMAN_INPUT_READY[^\r\n]*mode=explicit').Count -ge $preparation -or
            [regex]::Matches($log, 'CHAIRMAN_INPUT_FALLBACK').Count -ge $preparation
    } 30 "Explicit hotkeys were not registered with Native foreground for preparation $preparation"
    $nativeLog = Read-Log $nativeLogPath
    if ([regex]::Matches($nativeLog, 'CHAIRMAN_INPUT_FALLBACK').Count -ge $preparation -or
        [regex]::Matches($nativeLog, 'CHAIRMAN_INPUT_READY[^\r\n]*mode=explicit').Count -lt $preparation) {
        $foreground = [SharedChairmanWindow]::GetForegroundWindow()
        $foregroundPid = [uint32]0
        [SharedChairmanWindow]::GetWindowThreadProcessId($foreground, [ref]$foregroundPid) | Out-Null
        $registration = ($nativeLog -split "`r?`n" | Where-Object { $_ -match 'HOTKEY_|CHAIRMAN_INPUT_' }) -join ' | '
        throw "Explicit Chairman preparation failed: foreground=$foreground foreground_pid=$foregroundPid managed=$hwnd managed_pid=$pptPid registration=$registration"
    }
    $script:chairmanPreparedCount = $preparation
}
function Invoke-OperatorTrigger {
    Wait-Until { (Read-Log $controllerLog) -match 'OOXML_TRIGGER_INPUT_READY stage=1' } $TimeoutSeconds 'Operator trigger input was not ready'
    $controller.Refresh()
    [SharedChairmanWindow]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
    [SharedChairmanWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
    [SharedChairmanWindow]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
    Start-Sleep -Milliseconds 200
    if ([SharedChairmanWindow]::GetForegroundWindow() -ne $controller.MainWindowHandle) { throw 'Controller foreground was not confirmed for Operator trigger' }
    $target = $null
    foreach ($match in [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
        $region = $match.Groups[1].Value | ConvertFrom-Json
        if ($region.action -eq 'trigger' -and $region.matched -eq $true -and $region.shape_id -eq 3 -and ([string]$region.text).StartsWith('TRIGGER A')) { $target = $region }
    }
    if ($null -eq $target) { throw 'Current Trigger A Shape.Id=3 DOM rect is missing' }
    [SharedChairmanWindow]::SetCursorPos([int]$target.x, [int]$target.y) | Out-Null
    [SharedChairmanWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [SharedChairmanWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
    [SharedChairmanWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
    Write-Output "SHARED_CHAIRMAN_OPERATOR_TRIGGER text=$($target.text) shape=$($target.shape_id) target=$($target.target) real_input=true"
    Wait-Until { (Read-Log $controllerLog) -match 'OOXML_TRIGGER_OBSERVED stage=1.*native_required=true' } $TimeoutSeconds 'Native trigger visual observation was not confirmed'
    Prepare-ChairmanExplicitInput
}
$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_SHARED_CHAIRMAN = '1'
$env:PRESENTATOR_PROBE_CHAIRMAN_READY = $ready
$env:PRESENTATOR_PROBE_CHAIRMAN_DONE = $done
if ($DeferPhysical) { $env:PRESENTATOR_PROBE_DEFER_PHYSICAL = '1' }
if ($Animation) { $env:PRESENTATOR_PROBE_CHAIRMAN_ANIMATION = '1' }
if ($Explicit) { $env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT = '1' }
if ($Clean) { $env:PRESENTATOR_PROBE_CHAIRMAN_CLEAN = '1' }
if ($Concurrent) { $env:PRESENTATOR_PROBE_CHAIRMAN_CONCURRENT = '1' }
if ($Burst) { $env:PRESENTATOR_PROBE_CHAIRMAN_BURST = '1' }
if ($Hyperlink) {
    $env:PRESENTATOR_PROBE_HYPERLINK = '1'
    $env:PRESENTATOR_PROBE_HYPERLINK_TARGETS = '3'
}
if ($Trigger) {
    $env:PRESENTATOR_PROBE_TRIGGER = '1'
    $env:PRESENTATOR_PROBE_TRIGGER_STAGES = '1'
}
$env:PRESENTATOR_PROBE_HOLD_MS = '300'
try {
    $prepare = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $controllerProfile,
        '--lab', '--lab-agents', '2', '--lab-port', "$Port", '--lab-prepare-only'
    ) -PassThru
    if (-not $prepare.WaitForExit($TimeoutSeconds * 1000)) {
        throw 'Headless Lab profile preparation timeout'
    }
    if ($prepare.ExitCode -ne 0) {
        throw "Headless Lab profile preparation failed with exit code $($prepare.ExitCode)"
    }
    Write-Output "SHARED_CHAIRMAN_PREPARE gui=none agents=2"
    $prepare = $null
    $controller = Start-Process -FilePath $ExePath -ArgumentList @(
        '--mode', 'controller', '--profile', $controllerProfile, '--embedded-player-probe'
    ) -PassThru
    Start-Sleep -Milliseconds 700
    foreach ($profile in $agentProfiles) {
        $agent = Start-Process -FilePath $agentExe -ArgumentList @(
            '--mode', 'agent', '--profile', $profile, '--auto-connect', '--lab'
        ) -PassThru
        $processes += $agent
    }
    if ($Hyperlink) {
        Wait-Until { (Read-Log $controllerLog) -match 'OOXML_HYPERLINK_INPUT_READY stage=1' } $TimeoutSeconds 'Operator hyperlink input was not ready'
        $controller.Refresh()
        [SharedChairmanWindow]::ShowWindowAsync($controller.MainWindowHandle, 9) | Out-Null
        [SharedChairmanWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        foreach ($focusAttempt in 1..10) {
            [SharedChairmanWindow]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
            Start-Sleep -Milliseconds 150
            if ([SharedChairmanWindow]::GetForegroundWindow() -eq $controller.MainWindowHandle) { break }
            if ($focusAttempt -eq 10) { throw 'Controller foreground HWND was not confirmed for Operator hyperlink' }
        }
        $target = $null
        foreach ($match in [regex]::Matches((Read-Log $controllerLog), 'OOXML_HYPERLINK_TARGET (\{[^\r\n]+\})')) {
            $region = $match.Groups[1].Value | ConvertFrom-Json
            if ($region.matched -eq $true -and $region.text -eq 'GO TO SLIDE 3') { $target = $region; break }
        }
        if ($null -eq $target) { throw 'Matched Operator hyperlink target GO TO SLIDE 3 is missing' }
        [SharedChairmanWindow]::SetCursorPos([int]$target.x, [int]$target.y) | Out-Null
        [SharedChairmanWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-1), 0, 0, 0, 0, 0x53) | Out-Null
        [SharedChairmanWindow]::SetForegroundWindow($controller.MainWindowHandle) | Out-Null
        Write-Output "SHARED_CHAIRMAN_BEFORE_OPERATOR_HYPERLINK foreground=$([SharedChairmanWindow]::GetForegroundWindow()) controller=$($controller.MainWindowHandle)"
        [SharedChairmanWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 80
        [SharedChairmanWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
        [SharedChairmanWindow]::SetWindowPos($controller.MainWindowHandle, [IntPtr]::new(-2), 0, 0, 0, 0, 0x53) | Out-Null
        Write-Output "SHARED_CHAIRMAN_OPERATOR_HYPERLINK text=GO TO SLIDE 3 x=$($target.x) y=$($target.y) real_input=true"
        Prepare-ChairmanExplicitInput
    }
    if ($Trigger) {
        Prepare-ChairmanExplicitInput
    }
    if ($Explicit -and -not $Hyperlink -and -not $Trigger) {
        Prepare-ChairmanExplicitInput
    }
    $physicalInputs = if ($DeferPhysical) {
        @()
    } elseif ($Burst) {
        @('1:burst')
    } elseif ($Concurrent) {
        @('1:next')
    } elseif ($Hyperlink) {
        @('1:next', '2:previous', '3:hyperlink')
    } elseif ($Trigger) {
        @('1:next', '2:previous', '3:next', '4:previous')
    } elseif ($Clean) {
        @('1:next', '2:previous')
    } elseif ($Animation) {
        @('1:next', '2:next')
    } else {
        @('1:next', '2:previous', '3:next')
    }
    foreach ($physicalInput in $physicalInputs) {
        $parts = $physicalInput.Split(':')
        $inputNumber = [int]$parts[0]
        $action = $parts[1]
        if ($Trigger -and $inputNumber -eq 3) {
            Invoke-OperatorTrigger
        }
        if ($Concurrent) {
            Wait-Until {
                $first = Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")
                $second = Read-Log (Join-Path $profileRoot "$($agentProfiles[1])\presentator.log")
                ($first -match 'PowerPoint[^\r\n]*\(\D*\d+\)') -or ($second -match 'PowerPoint[^\r\n]*\(\D*\d+\)')
            } 30 'Native PowerPoint PID was not published before concurrent input'
            $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') {
                $agentProfiles[0]
            } else {
                $agentProfiles[1]
            }
            $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
            $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
            if ($pidMatches.Count -eq 0) { throw 'Native PowerPoint PID is missing before concurrent input' }
            $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
            Wait-Until {
                [SharedChairmanWindow]::FindSlideShow($pptPid) -ne [IntPtr]::Zero
            } 30 'Native slideshow HWND was not published before concurrent input'
            $hwnd = [SharedChairmanWindow]::FindSlideShow($pptPid)
            if ($hwnd -eq [IntPtr]::Zero) { throw 'Native slideshow HWND is missing before concurrent input' }
            [SharedChairmanWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
            [SharedChairmanWindow]::BringWindowToTop($hwnd) | Out-Null
            [SharedChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
            [SharedChairmanWindow]::SetActiveWindow($hwnd) | Out-Null
            Start-Sleep -Milliseconds 50
        }
        Wait-Until {
            (Test-Path -LiteralPath $ready -PathType Leaf) -and
                (Get-Content -LiteralPath $ready -Raw -Encoding ASCII).Trim() -eq $physicalInput
        } $TimeoutSeconds "Chairman input $physicalInput was not requested by the probe"
        $nativeProfile = if ((Read-Log (Join-Path $profileRoot "$($agentProfiles[0])\presentator.log")) -match 'COM_OPEN') {
            $agentProfiles[0]
        } else {
            $agentProfiles[1]
        }
        $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
        $pidMatches = [regex]::Matches($nativeLog, 'PowerPoint[^\r\n]*\(\D*(\d+)\)')
        Write-Output "SHARED_CHAIRMAN_NATIVE_LOG chars=$($nativeLog.Length) pid_matches=$($pidMatches.Count)"
        if ($pidMatches.Count -eq 0) { throw 'Native PowerPoint PID is missing from the Agent log' }
        $pptPid = [uint32]$pidMatches[$pidMatches.Count - 1].Groups[1].Value
        $hwnd = [SharedChairmanWindow]::FindSlideShow($pptPid)
        if ($hwnd -eq [IntPtr]::Zero) { throw "Native PowerPoint screenClass was not found for PID $pptPid" }
        if (-not $Concurrent) {
            [SharedChairmanWindow]::ShowWindowAsync($hwnd, 9) | Out-Null
            [SharedChairmanWindow]::BringWindowToTop($hwnd) | Out-Null
            [SharedChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
            [SharedChairmanWindow]::SetActiveWindow($hwnd) | Out-Null
            Start-Sleep -Milliseconds 350
            [SharedChairmanWindow]::SetCursorPos(940, 520) | Out-Null
            Start-Sleep -Milliseconds 60
            [SharedChairmanWindow]::SetCursorPos(960, 540) | Out-Null
        }
        $key = if ($action -eq 'previous') { 0x25 } else { 0x27 }
        if ($action -eq 'hyperlink') {
            $rect = [SharedChairmanWindow+RECT]::new()
            if (-not [SharedChairmanWindow]::GetWindowRect($hwnd, [ref]$rect)) { throw 'Native slideshow GetWindowRect failed for hyperlink' }
            $x = $rect.Left + [int]((480.0 / 720.0) * ($rect.Right - $rect.Left))
            $y = $rect.Top + [int]((197.0 / 405.0) * ($rect.Bottom - $rect.Top))
            [SharedChairmanWindow]::SetForegroundWindow($hwnd) | Out-Null
            $bitmap = [System.Drawing.Bitmap]::new($rect.Right - $rect.Left, $rect.Bottom - $rect.Top)
            $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
            $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
            $graphics.Dispose()
            $evidenceDir = Join-Path $root 'review_packages\Presentator_package141_evidence'
            New-Item -ItemType Directory -Force -Path $evidenceDir | Out-Null
            $bitmap.Save((Join-Path $evidenceDir "package141-shared-native-before-$PID.png"), [System.Drawing.Imaging.ImageFormat]::Png)
            $bitmap.Dispose()
            [SharedChairmanWindow]::SetCursorPos($x, $y) | Out-Null
            Start-Sleep -Milliseconds 80
            [SharedChairmanWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 80
            [SharedChairmanWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
            $sent = 2
            Write-Output "SHARED_CHAIRMAN_NATIVE_HYPERLINK text=GO TO SLIDE 3 x=$x y=$y rect=$($rect.Left),$($rect.Top),$($rect.Right),$($rect.Bottom) real_input=true explicit_mouse=false"
        } elseif ($action -eq 'burst') {
            foreach ($index in 1..2) {
                [SharedChairmanWindow]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero)
                Start-Sleep -Milliseconds 50
                [SharedChairmanWindow]::keybd_event([byte]$key, 0, 2, [UIntPtr]::Zero)
                Start-Sleep -Milliseconds 50
            }
            $sent = 4
        } elseif ($Explicit) {
            [SharedChairmanWindow]::keybd_event([byte]$key, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 80
            [SharedChairmanWindow]::keybd_event([byte]$key, 0, 2, [UIntPtr]::Zero)
            $sent = 2
        } elseif ($action -eq 'next') {
            [SharedChairmanWindow]::mouse_event(0x02, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 80
            [SharedChairmanWindow]::mouse_event(0x04, 0, 0, 0, [UIntPtr]::Zero)
            $sent = 2
        } else {
            $sent = Invoke-NativePrevious $hwnd
        }
        $expectedEvents = if ($action -eq 'burst') { 4 } else { 2 }
        if ($sent -ne $expectedEvents) { throw "Native input failed for ${physicalInput}: events=$sent" }
        Set-Content -LiteralPath $done -Value $physicalInput -Encoding ASCII
        Write-Output "SHARED_CHAIRMAN_INPUT input=$inputNumber pid=$pptPid hwnd=$hwnd foreground=$([SharedChairmanWindow]::GetForegroundWindow()) action=$action key=$key events=$sent"
    }
    if (-not $controller.WaitForExit($TimeoutSeconds * 1000)) {
        throw "Shared Chairman probe timeout. Log: $controllerLog"
    }
    $log = Read-Log $controllerLog
    $markers = ($log -split "`r?`n" | Where-Object {
        $_ -match 'SHARED_CHAIRMAN|CHAIRMAN_NAV|OOXML_CHAIRMAN|OOXML_NAV_(INTENT|OUTCOME)|NATIVE_NAV_(ACTION|SYNC)'
    }) -join "`n"
    Write-Output $markers
    if ($controller.ExitCode -ne 0 -or $log -notmatch 'EMBEDDED_PLAYER_PROBE OK') {
        throw "Shared Chairman probe failed with exit code $($controller.ExitCode)"
    }
    $syncCount = [regex]::Matches($log, 'OOXML_CHAIRMAN_SYNC ').Count
    if ($Explicit) {
        $acceptedCount = [regex]::Matches($log, 'INTERACTIVE_INTENT_ACCEPTED ').Count
        $admissionCount = [regex]::Matches($log, 'INTERACTIVE_INTENT_ADMISSION[^\r\n]*outcome=Accepted').Count
        $nativeLog = Read-Log (Join-Path $profileRoot "$nativeProfile\presentator.log")
        $expectedIntents = if ($Burst) { 2 } elseif ($Hyperlink) { $physicalInputs.Count - 1 } else { $physicalInputs.Count }
        if ($acceptedCount -ne $expectedIntents -or $admissionCount -ne $expectedIntents) {
            throw "Expected $expectedIntents accepted explicit intents, got coordinator=$acceptedCount admission=$admissionCount"
        }
        if ($nativeLog -notmatch 'CHAIRMAN_INPUT_READY' -or $nativeLog -match 'CHAIRMAN_INPUT_FALLBACK') {
            throw 'Native Agent did not confirm explicit hotkey input mode'
        }
        if ($nativeLog -notmatch 'HOTKEY_REGISTRATION mask=0 grab=false active=false') {
            throw 'Native Chairman hotkeys were not unregistered at show close'
        }
        if ([regex]::Matches($nativeLog, 'INTERACTIVE_INTENT_QUEUED ').Count -ne $expectedIntents) {
            throw 'Native explicit input count does not match physical inputs'
        }
    } elseif (-not $DeferPhysical -and $syncCount -ne $physicalInputs.Count) {
        throw "Expected $($physicalInputs.Count) OOXML Chairman corrections, got $syncCount"
    }
    if ($Hyperlink -and $log -notmatch 'SHARED_CHAIRMAN chairman_hyperlink input=3 slide=3 click=Some\(0\).*mode=observation') {
        throw 'Native hyperlink did not produce the accepted observation correction'
    }
    Write-Output "SHARED_CHAIRMAN_LAB OK profile=$controllerProfile agents=2 physical_inputs=$($physicalInputs.Count) physical_deferred=$DeferPhysical animation=$Animation explicit=$Explicit concurrent=$Concurrent burst=$Burst hyperlink=$Hyperlink ooxml_corrections=$syncCount"
} finally {
    if ($null -ne $controller) { Close-Owned $controller }
    foreach ($process in $processes) { Close-Owned $process }
    if ($null -ne $prepare) { Close-Owned $prepare }
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_SHARED_CHAIRMAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_READY -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_DONE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_DEFER_PHYSICAL -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_ANIMATION -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_EXPLICIT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_CLEAN -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_CONCURRENT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_CHAIRMAN_BURST -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HYPERLINK_TARGETS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_TRIGGER_STAGES -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $ready -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $done -Force -ErrorAction SilentlyContinue
}
