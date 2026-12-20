#Requires -Version 5.1
param(
    [Parameter(Mandatory = $true)][string]$File,
    [string]$SecondFile = '',
    [string]$ThirdFile = '',
    [string]$FourthFile = '',
    [string]$ExePath = '',
    [string]$AgentModes = 'pse',
    [string]$Prefix = 'stage-host',
    [ValidateRange(5, 60)][int]$CaptureFps = 30,
    [ValidateRange(30, 180)][int]$TimeoutSeconds = 120,
    [ValidateRange(1, 65535)][int]$Port = 16255,
    [int]$X = 80,
    [int]$Y = 80,
    [ValidateRange(64, 1920)][int]$Width = 640,
    [ValidateRange(64, 1080)][int]$Height = 360,
    [string]$OutDir = '',
    [switch]$Reopen,
    [switch]$DirectSwitch,
    [switch]$DuplicateStart,
    [switch]$ResetDuringOpen,
    [switch]$ResetDuringClose,
    [switch]$ForceReset,
    [switch]$Reconnect,
    [switch]$ImageFailure,
    [switch]$RepeatedClose,
    [switch]$NonTopmostUnderlay,
    [ValidateRange(0, 50)][int]$OpenCloseCycles = 0
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop is required.' }
if (-not $ExePath) { $ExePath = Join-Path $root 'target\release\presentator.exe' }
$ExePath = (Resolve-Path -LiteralPath $ExePath).Path
if (-not $OutDir) {
    $OutDir = Join-Path $root "target\test-results\15.5\visual\$Prefix-$(Get-Date -Format 'HHmmss')-$PID"
}
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$functionalLog = Join-Path $OutDir 'functional.log'
$summaryPath = Join-Path $OutDir 'visual-summary.json'

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Drawing, System.Windows.Forms @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Windows.Forms;

public sealed class ControlledUnderlay {
    private Form form;
    private Thread thread;
    private ManualResetEvent ready = new ManualResetEvent(false);

    public void Start(int x, int y, int width, int height, bool topmost) {
        thread = new Thread(() => {
            form = new Form {
                FormBorderStyle = FormBorderStyle.None,
                StartPosition = FormStartPosition.Manual,
                Location = new Point(x, y),
                Size = new Size(width, height),
                BackColor = Color.Magenta,
                TopMost = topmost,
                ShowInTaskbar = false,
                Text = "Presentator controlled visual underlay"
            };
            form.Shown += (sender, args) => ready.Set();
            Application.Run(form);
        });
        thread.IsBackground = true;
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        if (!ready.WaitOne(5000)) throw new TimeoutException("Controlled underlay did not paint");
    }

    public void Stop() {
        if (form != null && form.IsHandleCreated) {
            form.Invoke(new Action(() => form.Close()));
        }
        if (thread != null) thread.Join(2000);
    }
}

public sealed class ControlledCapture {
    private sealed class Sample {
        public DateTime Time;
        public double Ratio;
        public bool Failed;
    }
    private readonly List<Sample> samples = new List<Sample>();
    private long analyzedMs = -1;
    private Thread thread;
    private volatile bool stop;
    private volatile bool recording;
    private bool gated;
    private bool gateActive;
    private bool gateFinished;
    private string profileRoot;
    private int ownerPid;
    private string gatePath;
    private DateTime nextGateProbe = DateTime.MinValue;
    private Stopwatch elapsed = new Stopwatch();
    public long Frames;
    public long ExposedFrames;
    public long FullUnderlayFrames;
    public long CaptureFailures;
    public long AcquisitionFrames;
    public long AcquisitionExposedFrames;
    public long AcquisitionDurationMs;
    public readonly List<string> AcquisitionExposureTimes = new List<string>();
    public readonly List<string> ExposureTimes = new List<string>();
    public bool GateActive { get { return gateActive; } }
    public long ElapsedMs { get { return analyzedMs >= 0 ? analyzedMs : elapsed.ElapsedMilliseconds; } }

    public void Start(int x, int y, int width, int height, int fps, string profiles, int pid) {
        profileRoot = profiles;
        ownerPid = pid;
        thread = new Thread(() => Loop(x, y, width, height, fps));
        thread.IsBackground = true;
        thread.Start();
    }

    public void ResetStats() {
        Frames = ExposedFrames = FullUnderlayFrames = CaptureFailures = 0;
        samples.Clear();
        analyzedMs = -1;
        gateActive = gateFinished = false;
        gated = false;
        elapsed.Reset();
        recording = true;
    }

    private void UpdateGate() {
        if (!gated || gateFinished || DateTime.Now < nextGateProbe) return;
        nextGateProbe = DateTime.Now.AddMilliseconds(100);
        try {
            if (gatePath == null) {
                if (!Directory.Exists(profileRoot)) return;
                string[] directories = Directory.GetDirectories(profileRoot, "nav132-*-" + ownerPid);
                DateTime latest = DateTime.MinValue;
                foreach (string directory in directories) {
                    string candidate = Path.Combine(directory, "presentator.log");
                    if (File.Exists(candidate) && File.GetLastWriteTime(candidate) > latest) {
                        gatePath = candidate;
                        latest = File.GetLastWriteTime(candidate);
                    }
                }
            }
            if (gatePath == null || !File.Exists(gatePath)) return;
            string text;
            using (var stream = new FileStream(gatePath, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete))
            using (var reader = new StreamReader(stream)) text = reader.ReadToEnd();
            if (!gateActive && text.Contains("[ShowRuntime] START")) gateActive = true;
            if (text.Contains("EMBEDDED_PLAYER_PROBE OK")) {
                gateFinished = true;
                elapsed.Stop();
            }
        } catch { }
    }

    private void Record(double ratio, bool failed) {
        if (!recording) return;
        if (samples.Count >= 20000) samples.RemoveAt(0);
        samples.Add(new Sample { Time = DateTime.Now, Ratio = ratio, Failed = failed });
    }

    public void Analyze(DateTime start, DateTime protectedStart, DateTime end) {
        Frames = ExposedFrames = FullUnderlayFrames = CaptureFailures = 0;
        AcquisitionFrames = AcquisitionExposedFrames = 0;
        ExposureTimes.Clear();
        AcquisitionExposureTimes.Clear();
        DateTime from = start;
        DateTime to = end;
        analyzedMs = Math.Max(1, (long)(end - protectedStart).TotalMilliseconds);
        AcquisitionDurationMs = Math.Max(0, (long)(protectedStart - start).TotalMilliseconds);
        foreach (Sample sample in samples) {
            if (sample.Time <= from || sample.Time > to) continue;
            if (sample.Time <= protectedStart) {
                if (!sample.Failed) {
                    AcquisitionFrames++;
                    if (sample.Ratio >= 0.20) {
                        AcquisitionExposedFrames++;
                        AcquisitionExposureTimes.Add(sample.Time.ToString("HH:mm:ss.fff"));
                    }
                }
                continue;
            }
            if (sample.Failed) {
                CaptureFailures++;
                continue;
            }
            Frames++;
            if (sample.Ratio >= 0.20) {
                ExposedFrames++;
                ExposureTimes.Add(sample.Time.ToString("HH:mm:ss.fff"));
            }
            if (sample.Ratio >= 0.80) FullUnderlayFrames++;
        }
    }

    private void Loop(int x, int y, int width, int height, int fps) {
        int delay = Math.Max(1, 1000 / fps);
        while (!stop) {
            UpdateGate();
            if (gated && (!gateActive || gateFinished)) {
                Thread.Sleep(delay);
                continue;
            }
            if (!elapsed.IsRunning) elapsed.Start();
            try {
                using (var bitmap = new Bitmap(width, height))
                using (var graphics = Graphics.FromImage(bitmap)) {
                    graphics.CopyFromScreen(x, y, 0, 0, bitmap.Size);
                    int magenta = 0, total = 0;
                    for (int py = 0; py < height; py += 4) {
                        for (int px = 0; px < width; px += 4) {
                            Color color = bitmap.GetPixel(px, py);
                            if (color.R > 220 && color.B > 220 && color.G < 45) magenta++;
                            total++;
                        }
                    }
                    double ratio = total == 0 ? 0 : (double)magenta / total;
                    Record(ratio, false);
                    Frames++;
                    if (ratio >= 0.20) ExposedFrames++;
                    if (ratio >= 0.80) FullUnderlayFrames++;
                }
            } catch {
                Record(-1, true);
                CaptureFailures++;
            }
            Thread.Sleep(delay);
        }
    }

    public void Stop() {
        stop = true;
        recording = false;
        if (thread != null) thread.Join(3000);
        elapsed.Stop();
    }
}
'@

$underlay = [ControlledUnderlay]::new()
$capture = [ControlledCapture]::new()
$functionalOk = $false
$functionalError = ''
$functionalOutput = @()
$environmentNames = @(
    'PRESENTATOR_PROBE_VISUAL_NO_DESKTOP',
    'PRESENTATOR_PROBE_RESET_DURING_OPEN',
    'PRESENTATOR_PROBE_RESET_DURING_CLOSE',
    'PRESENTATOR_PROBE_FORCE_RESET',
    'PRESENTATOR_PROBE_RECONNECT',
    'PRESENTATOR_PROBE_IMAGE_RECOVERY',
    'PRESENTATOR_PROBE_DUPLICATE_START',
    'PRESENTATOR_PROBE_REPEATED_CLOSE',
    'PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES',
    'PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE',
    'PRESENTATOR_PROBE_SIMPLE_NAVIGATION'
)

try {
    $underlay.Start($X, $Y, $Width, $Height, (-not $NonTopmostUnderlay))
    $profileRoot = Join-Path $env:APPDATA 'presenter\profiles'
    $capture.Start($X, $Y, $Width, $Height, $CaptureFps, $profileRoot, $PID)
    Start-Sleep -Milliseconds 300
    if ($capture.Frames -lt 1 -or $capture.FullUnderlayFrames -lt 1) {
        throw 'Controlled magenta underlay was not detected; visual capture is NOT TESTED.'
    }
    $capture.ResetStats()
    $env:PRESENTATOR_PROBE_VISUAL_NO_DESKTOP = '1'
    if ($ResetDuringOpen) { $env:PRESENTATOR_PROBE_RESET_DURING_OPEN = '1' }
    if ($ResetDuringClose) { $env:PRESENTATOR_PROBE_RESET_DURING_CLOSE = '1'; $env:PRESENTATOR_PROBE_SIMPLE_NAVIGATION = '1' }
    if ($ForceReset) { $env:PRESENTATOR_PROBE_FORCE_RESET = '1' }
    if ($Reconnect) { $env:PRESENTATOR_PROBE_RECONNECT = '1' }
    if ($ImageFailure) { $env:PRESENTATOR_PROBE_IMAGE_RECOVERY = '1' }
    if ($DuplicateStart) { $env:PRESENTATOR_PROBE_DUPLICATE_START = '1' }
    if ($RepeatedClose) { $env:PRESENTATOR_PROBE_REPEATED_CLOSE = '1' }
    if ($DirectSwitch) { $env:PRESENTATOR_PROBE_SWITCH_BEFORE_CLOSE = '1' }
    if ($OpenCloseCycles -gt 0) { $env:PRESENTATOR_PROBE_OPEN_CLOSE_CYCLES = [string]$OpenCloseCycles }

    $runner = Join-Path $PSScriptRoot 'test_multi_agent_navigation.ps1'
    $parameters = @{
        File = $File; ExePath = $ExePath; AgentModes = $AgentModes
        Port = $Port; TimeoutSeconds = $TimeoutSeconds; OutDir = $OutDir
    }
    if ($SecondFile) { $parameters.SecondFile = $SecondFile }
    if ($ThirdFile) { $parameters.ThirdFile = $ThirdFile }
    if ($FourthFile) { $parameters.FourthFile = $FourthFile }
    if ($Reopen) { $parameters.Reopen = $true }
    & $runner @parameters *>&1 | ForEach-Object {
        $functionalOutput = @($functionalOutput) + $_
        $_
    }
    $functionalOutput | Out-File -LiteralPath $functionalLog -Encoding UTF8
    $functionalOk = $true
} catch {
    $functionalError = $_.Exception.Message
    if ($functionalOutput.Count -gt 0) { $functionalOutput | Out-File -LiteralPath $functionalLog -Encoding UTF8 }
} finally {
    $capture.Stop()
    $underlay.Stop()
    foreach ($name in $environmentNames) { Remove-Item "Env:$name" -ErrorAction SilentlyContinue }
}

$activeWindowFound = $false
if ($functionalOk -and (Test-Path -LiteralPath $profileRoot -PathType Container)) {
    $controllerDir = Get-ChildItem -LiteralPath $profileRoot -Directory -Filter "nav132-*-$PID" |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($null -ne $controllerDir) {
        $controllerLogPath = Join-Path $controllerDir.FullName 'presentator.log'
        if (Test-Path -LiteralPath $controllerLogPath -PathType Leaf) {
            $lines = @(Get-Content -LiteralPath $controllerLogPath -Encoding UTF8)
            $startLine = $lines | Where-Object { $_ -match '\[ShowRuntime\] START' } | Select-Object -First 1
            $endLine = $lines | Where-Object { $_ -match 'EMBEDDED_PLAYER_PROBE OK' } | Select-Object -Last 1
            if ($startLine -and $endLine) {
                $format = 'yyyy-MM-dd HH:mm:ss.fff'
                $culture = [Globalization.CultureInfo]::InvariantCulture
                $start = [datetime]::ParseExact($startLine.Substring(0, 23), $format, $culture)
                $end = [datetime]::ParseExact($endLine.Substring(0, 23), $format, $culture)
                $agentDirs = @(Get-ChildItem -LiteralPath $profileRoot -Directory -Filter "$($controllerDir.Name)-lab-agent-*" -ErrorAction SilentlyContinue)
                $agentStart = $null
                $protectedStart = $null
                $controllerStart = $start
                foreach ($agentDir in $agentDirs) {
                    $agentLogPath = Join-Path $agentDir.FullName 'presentator.log'
                    if (-not (Test-Path -LiteralPath $agentLogPath -PathType Leaf)) { continue }
                    $agentLines = @(Get-Content -LiteralPath $agentLogPath -Encoding UTF8)
                    $handoff = $agentLines | Where-Object { $_ -match 'STAGE_HANDOFF_BEGIN' } | Select-Object -First 1
                    if ($handoff) {
                        $handoffAt = [datetime]::ParseExact($handoff.Substring(0, 23), $format, $culture)
                        if ($null -eq $agentStart -or $handoffAt -lt $agentStart) { $agentStart = $handoffAt }
                    }
                    $coverAccepted = $agentLines | Where-Object {
                        $_ -match '\[AgentShow\] OPEN_ACCEPTED|\[AgentShow\] RASTER_OPEN'
                    } | Select-Object -First 1
                    if ($coverAccepted) {
                        $coverAt = [datetime]::ParseExact($coverAccepted.Substring(0, 23), $format, $culture)
                        if ($null -eq $protectedStart -or $coverAt -lt $protectedStart) { $protectedStart = $coverAt }
                    }
                    $terminalLines = @($agentLines | Where-Object {
                        $_ -match 'RESET_RESULT_PUBLISHED|PLAYER_RESOURCE_RELEASED'
                    })
                    foreach ($terminal in $terminalLines) {
                        if ($terminal.Length -lt 23) { continue }
                        $terminalAt = [datetime]::ParseExact($terminal.Substring(0, 23), $format, $culture)
                        if ($terminalAt -ge $controllerStart -and $terminalAt -gt $end) { $end = $terminalAt }
                    }
                }
                if ($null -ne $agentStart -and $agentStart -ge $controllerStart) { $start = $agentStart }
                if ($null -eq $protectedStart -or $protectedStart -lt $start) { $protectedStart = $start }
                $capture.Analyze($start, $protectedStart, $end)
                $activeWindowFound = $true
            }
        }
    }
}

$durationMs = [math]::Max(1, $capture.ElapsedMs)
$resourceSummary = $null
$resourcePath = Join-Path $OutDir 'resources.csv'
if (Test-Path -LiteralPath $resourcePath -PathType Leaf) {
    $samples = @(Import-Csv -LiteralPath $resourcePath)
    if ($samples.Count -gt 0) {
        $first = $samples[0]
        $last = $samples[$samples.Count - 1]
        $resourceSummary = [pscustomobject]@{
            samples = $samples.Count
            processes_first = [int]$first.processes
            processes_last = [int]$last.processes
            processes_peak = [int]($samples | Measure-Object processes -Maximum).Maximum
            working_set_first_bytes = [int64]$first.ram_bytes
            working_set_last_bytes = [int64]$last.ram_bytes
            working_set_peak_bytes = [int64]($samples | Measure-Object ram_bytes -Maximum).Maximum
            threads_first = [int]$first.threads
            threads_last = [int]$last.threads
            threads_peak = [int]($samples | Measure-Object threads -Maximum).Maximum
            handles_first = [int]$first.handles
            handles_last = [int]$last.handles
            visible_hwnds_first = [int]$first.visible_hwnds
            visible_hwnds_last = [int]$last.visible_hwnds
            visible_hwnds_peak = [int]($samples | Measure-Object visible_hwnds -Maximum).Maximum
            path = $resourcePath
        }
    }
}
$outcome = if (-not $functionalOk) { 'FAIL' }
    elseif ($capture.Frames -eq 0) { 'NOT TESTED' }
    elseif ($capture.CaptureFailures -gt 0) { 'UNCONFIRMED' }
    elseif ($capture.ExposedFrames -gt 0) { 'FAIL' }
    else { 'PASS' }
$summary = [pscustomobject]@{
    schema = 1
    package = '15.5'
    scenario = $Prefix
    outcome = $outcome
    functional_ok = $functionalOk
    functional_error = $functionalError
    controlled_rect = @($X, $Y, $Width, $Height)
    underlay_topmost = (-not $NonTopmostUnderlay)
    requested_capture_fps = $CaptureFps
    measured_capture_fps = [math]::Round(($capture.Frames * 1000.0) / $durationMs, 2)
    duration_ms = $durationMs
    active_gate_observed = $activeWindowFound
    acquisition_duration_ms = $capture.AcquisitionDurationMs
    acquisition_checked_frames = $capture.AcquisitionFrames
    acquisition_exposed_underlay_frames = $capture.AcquisitionExposedFrames
    acquisition_exposed_frame_timestamps = @($capture.AcquisitionExposureTimes)
    checked_frames = $capture.Frames
    exposed_underlay_frames = $capture.ExposedFrames
    exposed_frame_timestamps = @($capture.ExposureTimes)
    full_underlay_frames = $capture.FullUnderlayFrames
    capture_failures = $capture.CaptureFailures
    wrong_window_frames = 'NOT MEASURED'
    unconfirmed_coverage_intervals = $capture.CaptureFailures
    saved_screen_images = 0
    resources = $resourceSummary
    functional_log = $functionalLog
    guarantee = 'No exposure detected in sampled protected-continuity frames after initial cover acceptance; acquisition and physical limits are reported separately.'
}
$summary | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $summaryPath -Encoding UTF8
Write-Output "STAGE_HOST_VISUAL outcome=$outcome scenario=$Prefix frames=$($capture.Frames) fps=$($summary.measured_capture_fps) exposed=$($capture.ExposedFrames) acquisition_exposed=$($capture.AcquisitionExposedFrames) capture_failures=$($capture.CaptureFailures) duration_ms=$durationMs saved_images=0 summary=$summaryPath"
if (-not $functionalOk) { throw "Functional visual scenario failed: $functionalError" }
if ($outcome -ne 'PASS') { throw "Visual coverage $outcome; see $summaryPath" }
