# Stage 7.IMG.1: short real PowerPoint smoke without GUI automation.
param(
    [string]$ProjectDir = '',
    [string]$OutputDir = ''
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent $PSScriptRoot }
$ProjectDir = (Resolve-Path -LiteralPath $ProjectDir).Path
if (-not $OutputDir) { $OutputDir = Join-Path $ProjectDir 'target/stage7-img-smoke' }
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
$OutputDir = (Resolve-Path -LiteralPath $OutputDir).Path

if (-not (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\POWERPNT.EXE')) {
    Write-Host 'SKIP: PowerPoint is not installed.' -ForegroundColor Yellow
    exit 2
}

Push-Location $ProjectDir
try {
    $env:PRESENTATOR_STAGE12_NATIVE = 'I_UNDERSTAND'
    $env:PRESENTATOR_STAGE7_IMG_OUTPUT = $OutputDir
    $tests = @(
        'stage7_img_native_raster_export_and_cache',
        'stage5_2_native_preview_exports_without_slideshow',
        'stage5_2_native_preview_waits_for_active_local_show'
    )
    foreach ($test in $tests) {
        Write-Host "== $test"
        & cargo.exe test $test -- --ignored --nocapture
        if ($LASTEXITCODE -ne 0) { throw "$test failed with exit code $LASTEXITCODE" }
    }
} finally {
    Pop-Location
}

Write-Host "Stage 7.IMG.1 smoke PASS. PNG: $OutputDir" -ForegroundColor Green
