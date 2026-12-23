#Requires -Version 5.1
param(
    [Parameter(Mandatory = $true)][string]$File,
    [Parameter(Mandatory = $true)][string]$RunId,
    [string]$ExePath = '',
    [string]$OutDir = '',
    [ValidateRange(3000, 30000)][int]$HoldMs = 10000
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop is required.' }
if (-not $ExePath) { $ExePath = Join-Path $root 'target\release\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $OutDir) { $OutDir = Join-Path $root "target\test-results\visual-lab\$RunId" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdout = Join-Path $OutDir 'controller.out.log'
$stderr = Join-Path $OutDir 'controller.err.log'
$profile = "lab-prod-$RunId"
if ($profile.Length -gt 48) { throw "Profile name is too long: $profile" }
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ProductionRenderWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
}
'@
function Test-NativeForeground([IntPtr]$Hwnd, [uint32]$ProcessId, [string]$AgentProfile, [string]$ExpectedSha) {
    $log = Join-Path $env:APPDATA "presenter\profiles\$AgentProfile\presentator.log"
    if (-not (Test-Path -LiteralPath $log -PathType Leaf)) { return $false }
    $records = @(Select-String -LiteralPath $log -Pattern 'PPT_WINDOW_IDENTITY_CONFIRMED gen=\d+ hwnd=0x([0-9a-f]+) pid=(\d+) file=([0-9a-f]{64})\.pptx' -AllMatches)
    foreach ($record in $records) {
        foreach ($match in $record.Matches) {
            if ($match.Groups[3].Value -ne $ExpectedSha) { continue }
            if ([uint32]::Parse($match.Groups[2].Value) -ne $ProcessId) { continue }
            if ([Convert]::ToInt64($match.Groups[1].Value, 16) -ne $Hwnd.ToInt64()) { continue }
            return $true
        }
    }
    return $false
}
$env:PRESENTATOR_PROBE_FILE = $File
$env:PRESENTATOR_PROBE_REAL_AGENTS = '1'
$env:PRESENTATOR_PROBE_AGENT_COUNT = '1'
$env:PRESENTATOR_PROBE_AUTO_GROUP = '1'
$env:PRESENTATOR_PROBE_HOLD_MS = "$HoldMs"
$process = $null
$agent = $null
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = ([Net.IPEndPoint]$listener.LocalEndpoint).Port
$listener.Stop()
$prepareArgs = @(
    '--mode', 'controller', '--profile', $profile,
    '--lab', '--lab-agents', '1', '--lab-port', "$port", '--lab-prepare-only'
)
$prepare = Start-Process -FilePath $ExePath -ArgumentList $prepareArgs -PassThru
if (-not $prepare.WaitForExit(60000)) { throw 'Lab profile preparation timeout' }
if ($prepare.ExitCode -ne 0) { throw "Lab profile preparation failed: $($prepare.ExitCode)" }
function Wait-Marker([string]$marker) {
    $deadline = (Get-Date).AddSeconds(110)
    while ((Get-Date) -lt $deadline) {
        if ($process.HasExited) { throw "Production probe exited before ${marker}: $($process.ExitCode)" }
        if ((Test-Path -LiteralPath $stdout) -and (Select-String -LiteralPath $stdout -SimpleMatch $marker -Quiet)) { return }
        Start-Sleep -Milliseconds 100
    }
    throw "Marker timeout: $marker"
}
try {
    $arguments = @('--mode', 'controller', '--profile', $profile, '--embedded-player-probe')
    $process = Start-Process -FilePath $ExePath -ArgumentList $arguments -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    Start-Sleep -Milliseconds 700
    $agentProfile = "$profile-lab-agent-01"
    $agent = Start-Process -FilePath $ExePath -ArgumentList @('--mode', 'agent', '--profile', $agentProfile, '--auto-connect', '--lab') -PassThru
    Wait-Marker 'EMBEDDED_PLAYER_PROBE AGENT_ENGINE'
    $ids = @([uint32]$process.Id, [uint32]$agent.Id)
    $foreground = [ProductionRenderWindow]::GetForegroundWindow()
    $foregroundPid = [uint32]::MaxValue
    [ProductionRenderWindow]::GetWindowThreadProcessId($foreground, [ref]$foregroundPid) | Out-Null
    $nativeIdentity = $false
    if ($ids -notcontains $foregroundPid) {
        $expectedSha = (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
        $nativeIdentity = Test-NativeForeground $foreground $foregroundPid $agentProfile $expectedSha
        if ($nativeIdentity) { $ids += $foregroundPid }
    }
    if ($ids -notcontains $foregroundPid) {
        $result = [pscustomobject]@{ status = 'UNKNOWN'; reason = "foreground belongs to PID $foregroundPid, expected owned PIDs $($ids -join ','); native_identity_confirmed=$nativeIdentity" }
        $result | ConvertTo-Json -Compress | Set-Content -LiteralPath (Join-Path $OutDir 'production-render.json') -Encoding UTF8
        throw "Production capture is unavailable: $($result.reason)"
    }
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bitmap = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($bounds.Left, $bounds.Top, 0, 0, $bitmap.Size)
    $graphics.Dispose()
    $screenshot = Join-Path $OutDir 'production-fullscreen.png'
    $bitmap.Save($screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    Wait-Marker 'EMBEDDED_PLAYER_PROBE OK'
    if (-not $process.WaitForExit(20000)) { throw 'Production probe did not close' }
    $process.WaitForExit()
    $process.Refresh()
    $exitCode = [int]$process.ExitCode
    if ($exitCode -ne 0) { throw "Production probe exit code $exitCode" }
    $result = [pscustomobject]@{
        status = 'PASS'
        file = $File
        screenshot = $screenshot
        foreground_pid = $foregroundPid
        native_identity_confirmed = $nativeIdentity
        controller_pid = $process.Id
        profile = $profile
    }
    $result | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $OutDir 'production-render.json') -Encoding UTF8
    Write-Output "PRODUCTION_RENDER_OK file=$File screenshot=$screenshot profile=$profile"
} finally {
    Remove-Item Env:PRESENTATOR_PROBE_FILE -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_REAL_AGENTS -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_AGENT_COUNT -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_AUTO_GROUP -ErrorAction SilentlyContinue
    Remove-Item Env:PRESENTATOR_PROBE_HOLD_MS -ErrorAction SilentlyContinue
    if ($null -ne $agent -and -not $agent.HasExited) {
        $agent.CloseMainWindow() | Out-Null
        if (-not $agent.WaitForExit(10000)) { Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue }
    }
    if ($null -ne $process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(15000)) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
    }
}
