# Stage 5.2.1: real PowerPoint preview acceptance.
# Opens PowerPoint COM for headless slide export; no slideshow except the
# explicit local-show compatibility test. Run on an isolated test desktop.
param(
    [string]$ProjectDir = '',
    [string]$LogDir = '',
    [switch]$SkipLargeDeck
)
$ErrorActionPreference = 'Stop'
if (-not $ProjectDir) { $ProjectDir = Split-Path -Parent $PSScriptRoot }
$ProjectDir = (Resolve-Path -LiteralPath $ProjectDir).Path
if (-not $LogDir) { $LogDir = Join-Path $env:TEMP ('presentator_stage5_2_logs_' + (Get-Date -Format 'yyyyMMdd_HHmmss')) }
New-Item -ItemType Directory -Force -Path $LogDir | Out-Null
$LogDir = (Resolve-Path -LiteralPath $LogDir).Path

if (-not (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\POWERPNT.EXE')) {
    Write-Host 'SKIP: PowerPoint is not installed.' -ForegroundColor Yellow
    exit 2
}

$env:PRESENTATOR_STAGE12_NATIVE = 'I_UNDERSTAND'
$failed = 0
function Run-NativeTest([string]$name, [string]$logName) {
    Write-Host "== $name"
    $log = Join-Path $LogDir $logName
    $stdout = Join-Path $LogDir ($logName + '.stdout.tmp')
    $stderr = Join-Path $LogDir ($logName + '.stderr.tmp')
    $p = Start-Process -FilePath 'cargo.exe' -ArgumentList @('test', $name, '--', '--ignored', '--nocapture') `
        -NoNewWindow -Wait -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    Get-Content -LiteralPath $stdout, $stderr -ErrorAction SilentlyContinue | Set-Content -LiteralPath $log -Encoding UTF8
    Remove-Item -LiteralPath $stdout, $stderr -Force -ErrorAction SilentlyContinue
    Get-Content -LiteralPath $log -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ }
    if ($p.ExitCode -ne 0) {
        Write-Host "FAIL: $name" -ForegroundColor Red
        $script:failed++
    } else {
        Write-Host "PASS: $name" -ForegroundColor Green
    }
}

Push-Location $ProjectDir
try {
    Run-NativeTest 'stage5_2_native_preview_exports_without_slideshow' 'preview_export_4_3_16_9.log'
    Run-NativeTest 'stage5_2_native_preview_waits_for_active_local_show' 'preview_local_show_defer.log'
    Run-NativeTest 'stage5_2_native_preview_engine_cold_and_warm_cache' 'preview_engine_cache.log'
    Run-NativeTest 'stage5_2_native_preview_attaches_user_document_without_closing_it' 'preview_user_document.log'
    Run-NativeTest 'stage5_2_native_preview_rapid_a_b_a' 'preview_rapid_aba.log'
    Run-NativeTest 'stage5_2_native_preview_shutdown_with_active_document' 'preview_shutdown_active.log'

    if (-not $SkipLargeDeck) {
        $large = Join-Path $env:TEMP 'presentator_stage5_2_100.pptx'
        $src = Join-Path $ProjectDir 'tests/fixtures/3.0/pptx_5_slides.pptx'
        $ppt = New-Object -ComObject PowerPoint.Application
        try {
            if (Test-Path -LiteralPath $large) { Remove-Item -LiteralPath $large -Force }
            $pres = $ppt.Presentations.Open($src, $true, $false, $false)
            $base = $pres.Slides.Count
            while ($pres.Slides.Count -lt 100) {
                $idx = (($pres.Slides.Count) % $base) + 1
                $pres.Slides.Item($idx).Duplicate() | Out-Null
            }
            $pres.SaveAs($large, 24)
            $pres.Close()
        } finally {
            $ppt.Quit()
            [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
        }
        $env:PRESENTATOR_STAGE5_2_LARGE_PPTX = $large
        $env:PRESENTATOR_STAGE5_2_LARGE_SLIDES = '100'
        Run-NativeTest 'stage5_2_native_preview_large_deck' 'preview_large_100.log'
        Run-NativeTest 'stage5_2_native_preview_large_deck_navigation' 'preview_large_navigation.log'
    }
} finally {
    Pop-Location
}

Write-Host "Logs: $LogDir"
if ($failed -gt 0) {
    Write-Host "$failed preview test(s) FAILED" -ForegroundColor Red
    exit 1
}
Write-Host 'All preview native tests PASS' -ForegroundColor Green
