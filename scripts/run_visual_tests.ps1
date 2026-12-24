#Requires -Version 5.1
param(
    [ValidateSet('quick', 'dual-pse', 'agent-session', 'reconciliation', 'automatic-reconciliation', 'render', 'lifecycle', 'full', 'switching-stress', 'performance', 'fault-injection')]
    [string]$Suite = 'quick',

    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Release',

    [string]$Scenario = '',
    [string]$RunId = '',
    [string]$Monitor = '',
    [string[]]$Engines = @('PSE', 'Native', 'PSE'),
    [int]$Transitions = 0,
    [switch]$Build
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$scenarioPath = Join-Path $root "tests\fixtures\visual-lab\$Suite.json"
if (-not (Test-Path -LiteralPath $scenarioPath -PathType Leaf)) {
    throw "Visual Lab suite not found: $scenarioPath"
}
if ($Suite -eq 'full') {
    $merged = Get-Content -LiteralPath $scenarioPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $merged.scenarios = @()
    foreach ($name in @('quick', 'render', 'lifecycle', 'full')) {
        $part = Get-Content -LiteralPath (Join-Path $root "tests\fixtures\visual-lab\$name.json") -Raw -Encoding UTF8 | ConvertFrom-Json
        $merged.scenarios += @($part.scenarios)
    }
    $inputDir = Join-Path $root 'target\test-results\visual-lab\.inputs'
    New-Item -ItemType Directory -Force -Path $inputDir | Out-Null
    $scenarioPath = Join-Path $inputDir "full-merged-$([guid]::NewGuid().ToString('N')).json"
    [IO.File]::WriteAllText($scenarioPath, ($merged | ConvertTo-Json -Depth 30), [Text.UTF8Encoding]::new($false))
}
$Engines = @($Engines | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($Engines.Count -lt 1 -or $Engines.Count -gt 3) { throw 'Engines must contain 1..3 values.' }
if ($Transitions -ne 0) {
    if ($Transitions -lt 1 -or $Transitions -gt 100) { throw 'Transitions must be in 1..100.' }
    $document = Get-Content -LiteralPath $scenarioPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $changed = $false
    foreach ($item in $document.scenarios) {
        foreach ($step in $item.steps) {
            if ($step.type -eq 'switching_stress') {
                $step.params.transitions = $Transitions
                $changed = $true
            }
        }
    }
    if (-not $changed) { throw "Suite '$Suite' has no switching_stress action." }
    $inputDir = Join-Path $root 'target\test-results\visual-lab\.inputs'
    New-Item -ItemType Directory -Force -Path $inputDir | Out-Null
    $scenarioPath = Join-Path $inputDir "$Suite-$Transitions-$([guid]::NewGuid().ToString('N')).json"
    [IO.File]::WriteAllText($scenarioPath, ($document | ConvertTo-Json -Depth 30), [Text.UTF8Encoding]::new($false))
}
if ($Scenario) {
    $document = Get-Content -LiteralPath $scenarioPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $selected = @($document.scenarios | Where-Object { $_.id -eq $Scenario })
    if ($selected.Count -ne 1) { throw "Scenario '$Scenario' not found in $scenarioPath" }
    $document.scenarios = $selected
    $inputDir = Join-Path $root 'target\test-results\visual-lab\.inputs'
    New-Item -ItemType Directory -Force -Path $inputDir | Out-Null
    $scenarioPath = Join-Path $inputDir "$Suite-$Scenario-$([guid]::NewGuid().ToString('N')).json"
    [IO.File]::WriteAllText($scenarioPath, ($document | ConvertTo-Json -Depth 30), [Text.UTF8Encoding]::new($false))
}
$scenarioPath = [IO.Path]::GetFullPath($scenarioPath)
if (-not $RunId) {
    $RunId = "vl-$Suite-" + (Get-Date -Format 'yyyyMMdd-HHmmss') + "-$PID"
}
$env:PRESENTATOR_VISUAL_LAB_SCENARIO = $scenarioPath
try {
    $arguments = @{
        Configuration = $Configuration
        RunId = $RunId
        Engines = $Engines
        Agents = $Engines.Count
        NoDialogs = $true
        Automation = $true
        Wait = $true
        Build = $Build
    }
    if ($Monitor) { $arguments.Monitor = $Monitor }
    & (Join-Path $PSScriptRoot 'start_visual_lab.ps1') @arguments
    $labExit = $LASTEXITCODE
    $runDir = Join-Path $root "target\test-results\visual-lab\$RunId"
    $resultsPath = Join-Path $runDir 'results.json'
    if (-not (Test-Path -LiteralPath $resultsPath -PathType Leaf)) {
        throw "Visual Lab results missing: $resultsPath (lab exit $labExit)"
    }
    $results = Get-Content -LiteralPath $resultsPath -Raw -Encoding UTF8 | ConvertFrom-Json
    Write-Host "VISUAL_LAB_RESULTS status=$($results.status) suite=$Suite run_id=$RunId elapsed_ms=$($results.elapsed_ms) results=$resultsPath"
    if ($labExit -ne 0) { exit $labExit }
    if ($results.status -in @('FAIL', 'UNCONFIRMED', 'UNKNOWN', 'NOT_TESTED')) { exit 2 }
    exit 0
} finally {
    Remove-Item Env:PRESENTATOR_VISUAL_LAB_SCENARIO -ErrorAction SilentlyContinue
}
