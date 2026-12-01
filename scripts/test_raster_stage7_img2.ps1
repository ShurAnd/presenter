# Stage 7.IMG.2: real PowerPoint export and one loopback Fleet Agent, without GUI automation.
param(
    [string]$ProjectDir = ''
)

$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent $PSScriptRoot }
$ProjectDir = (Resolve-Path -LiteralPath $ProjectDir).Path

if (-not (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\POWERPNT.EXE')) {
    Write-Host 'SKIP: PowerPoint is not installed.' -ForegroundColor Yellow
    exit 2
}

Push-Location $ProjectDir
try {
    $env:PRESENTATOR_STAGE12_NATIVE = 'I_UNDERSTAND'
    & cargo.exe test stage7_img2_native_raster_fleet_smoke -- --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "Stage 7.IMG.2 smoke failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Write-Host 'Stage 7.IMG.2 smoke PASS: PPTX + PNG + SHA-256 + reconnect + Native show.' -ForegroundColor Green
