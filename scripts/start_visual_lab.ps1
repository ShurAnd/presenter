#Requires -Version 5.1
<#
    Starts the real Presentator Visual Test Lab: Tauri Operator plus 1–3 real
    Fleet Agent processes in a non-overlapping 2x2 layout. No build is performed
    unless -Build is supplied explicitly.
#>
param(
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Release',

    [string]$Exe = '',
    [string]$TestLabExe = '',

    [ValidateRange(1, 3)]
    [int]$Agents = 3,

    [string[]]$Engines = @('PSE', 'Native', 'Raster'),

    [string]$Monitor = '',

    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9_-]{0,31}$')]
    [string]$RunId = '',

    [ValidateRange(0, 65535)]
    [int]$Port = 0,

    [string]$OutDir = '',
    [switch]$NoDialogs,
    [switch]$Wait,
    [switch]$Build,
    [switch]$Automation
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop is required.' }
$Engines = @($Engines | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($Engines.Count -ne $Agents) { throw "Engines must contain exactly $Agents value(s), got $($Engines.Count)." }
$normalizedEngines = @($Engines | ForEach-Object {
    $engine = $_.Trim().ToLowerInvariant()
    if ($engine -notin @('pse', 'native', 'raster')) {
        throw "Unsupported Visual Lab engine '$_'. Supported: PSE, Native, Raster."
    }
    $engine
})
$configurationExplicit = $PSBoundParameters.ContainsKey('Configuration')
if ([string]::IsNullOrWhiteSpace($Exe)) {
    if (-not $configurationExplicit -and -not $Build) {
        $release = Join-Path $root 'target\release\presentator.exe'
        $debug = Join-Path $root 'target\debug\presentator.exe'
        if (Test-Path -LiteralPath $release -PathType Leaf) { $Configuration = 'Release' }
        elseif (Test-Path -LiteralPath $debug -PathType Leaf) { $Configuration = 'Debug' }
    }
    $Exe = Join-Path $root "target\$($Configuration.ToLowerInvariant())\presentator.exe"
}
$Exe = [IO.Path]::GetFullPath($Exe)
if ([string]::IsNullOrWhiteSpace($TestLabExe)) {
    $TestLabExe = Join-Path $root "target\$($Configuration.ToLowerInvariant())\presentator-test-lab.exe"
}
$TestLabExe = [IO.Path]::GetFullPath($TestLabExe)

if ($Build) {
    if ($Configuration -eq 'Release') {
        & (Join-Path $PSScriptRoot 'build_release.ps1')
        if ($LASTEXITCODE -ne 0) { throw "Release build failed with code $LASTEXITCODE" }
        & cargo build --locked --release -p presentator-visual-lab --bin presentator-test-lab
    } else {
        & cargo build --locked --bin presentator --features custom-protocol
        if ($LASTEXITCODE -ne 0) { throw "Debug Presentator build failed with code $LASTEXITCODE" }
        & cargo build --locked -p presentator-visual-lab --bin presentator-test-lab
    }
    if ($LASTEXITCODE -ne 0) { throw "Visual Test Lab build failed with code $LASTEXITCODE" }
}
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) {
    throw "Presentator EXE not found: $Exe. Use -Build or scripts\build_release.ps1."
}
if (-not (Test-Path -LiteralPath $TestLabExe -PathType Leaf)) {
    throw "Visual Test Lab EXE not found: $TestLabExe. Use -Build."
}
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $root 'target\test-results\visual-lab'
}
$OutDir = [IO.Path]::GetFullPath($OutDir)
if ([string]::IsNullOrWhiteSpace($RunId)) {
    $RunId = 'vl-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + "-$PID"
}
$runDir = Join-Path $OutDir $RunId
if (Test-Path -LiteralPath $runDir) { throw "Run directory already exists: $runDir" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$stdoutPath = Join-Path $OutDir ".$RunId.stdout.log"
$stderrPath = Join-Path $OutDir ".$RunId.stderr.log"

$arguments = @(
    '--exe', $Exe,
    '--agents', "$Agents",
    '--engines', ($normalizedEngines -join ','),
    '--out', $OutDir,
    '--run-id', $RunId
)
if ($Monitor) { $arguments += @('--monitor', $Monitor) }
if ($Port -gt 0) { $arguments += @('--port', "$Port") }
if ($Automation) { $arguments += '--automation' }

Write-Host "Visual Lab EXE : $TestLabExe"
Write-Host "Presentator   : $Exe"
Write-Host "Agents        : $Agents ($($normalizedEngines -join ', '))"
Write-Host "Run directory : $runDir"
$lab = Start-Process -FilePath $TestLabExe -ArgumentList $arguments -PassThru `
    -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
try {
    $manifestPath = Join-Path $runDir 'manifest.json'
    $deadline = (Get-Date).AddSeconds(75)
    $manifest = $null
    while ((Get-Date) -lt $deadline) {
        if ($lab.HasExited) {
            throw "Visual Test Lab exited early with code $($lab.ExitCode). See $runDir\test-lab.log"
        }
        if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
            try { $manifest = Get-Content -LiteralPath $manifestPath -Encoding UTF8 -Raw | ConvertFrom-Json } catch { }
            if ($null -ne $manifest -and $manifest.state -eq 'failed') {
                throw "Visual Lab failed: $($manifest.last_error)"
            }
            if ($null -ne $manifest -and $manifest.ready) { break }
        }
        Start-Sleep -Milliseconds 250
    }
    if ($null -eq $manifest -or -not $manifest.ready) {
        throw "Visual Lab did not reach factual ready state within 75 s. Manifest: $manifestPath"
    }
    Write-Host "VISUAL_LAB READY run_id=$RunId controller_pid=$($manifest.controller_pid) manifest=$manifestPath"
    if ($Wait) {
        $lab.WaitForExit()
        Write-Host "Visual Test Lab exited with code $($lab.ExitCode)."
        exit $lab.ExitCode
    }
} catch {
    $launchDiagnostics = (@($stdoutPath, $stderrPath) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | ForEach-Object {
        "$_`n$(Get-Content -LiteralPath $_ -Raw -ErrorAction SilentlyContinue)"
    }) -join "`n"
    if (Test-Path -LiteralPath $runDir -PathType Container) {
        & (Join-Path $PSScriptRoot 'stop_visual_lab.ps1') -RunDir $runDir -Wait -TimeoutSeconds 20
    }
    if (-not $lab.HasExited) {
        $lab.Kill()
        $lab.WaitForExit(5000) | Out-Null
    }
    if (-not [string]::IsNullOrWhiteSpace($launchDiagnostics)) {
        throw "$($_.Exception.Message)`n$launchDiagnostics"
    }
    throw
} finally {
    $runDirExists = Test-Path -LiteralPath $runDir -PathType Container
    $logDir = if ($runDirExists) { $runDir } else { $OutDir }
    $logPrefix = if ($runDirExists) { 'test-lab' } else { "$RunId.failed-launch" }
    foreach ($stream in @('stdout', 'stderr')) {
        $source = if ($stream -eq 'stdout') { $stdoutPath } else { $stderrPath }
        if (Test-Path -LiteralPath $source -PathType Leaf) {
            Move-Item -LiteralPath $source -Destination (Join-Path $logDir "$logPrefix.$stream.log") -Force
        }
    }
}
