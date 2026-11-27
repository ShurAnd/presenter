
$ErrorActionPreference = "Stop"

$ProjectRoot = $PSScriptRoot
$Timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
$ExportName = "Presentator-analysis-$Timestamp"

$TempDir = Join-Path $env:TEMP $ExportName
$ZipPath = Join-Path (Split-Path $ProjectRoot -Parent) "$ExportName.zip"

$ExcludeDirs = @(
    ".git",
    "target",
    "node_modules",
    "dist",
    "build",
    "coverage",
    "logs",
    ".idea",
    ".vs",
    ".cache",
    "installers"
)

$ExcludeFiles = @(
    "*.exe",
    "*.dll",
    "*.pdb",
    "*.msi",
    "*.zip",
    "*.rar",
    "*.7z",
    "*.log",
    "*.mp4",
    "*.avi",
    "*.mkv",
    "*.pptx",
    "*.pdf",
    "*.dmp",
    "*.pem",
    "*.key",
    "*.pfx",
    "*.p12",
    ".env",
    ".env.*",
    # Секреты — конкретные файлы и форматы, а не любые исходники с «secret» в имени:
    # src/vinteo/credentials.rs (DPAPI-обёртка) должен попадать в архив для анализа.
    "*secrets.json",
    "*secrets.yaml",
    "*secrets.yml",
    "*credentials.json",
    "*credentials.yaml",
    "*credentials.yml",
    "*.kdbx",
    "har_login.json",
    "har_*.json",
    "Export-Project.ps1"
)

Write-Host "====================================" -ForegroundColor Cyan
Write-Host " PRESENTATOR PROJECT EXPORT" -ForegroundColor Cyan
Write-Host "====================================" -ForegroundColor Cyan
Write-Host "Project: $ProjectRoot"

New-Item -ItemType Directory -Path $TempDir -Force | Out-Null

# Copy project sources
Write-Host "`n[1/5] Copying project files..." -ForegroundColor Yellow

$RoboArgs = @(
    $ProjectRoot,
    $TempDir,
    "/E",
    "/XJ",
    "/SL",
    "/R:0",
    "/W:0",
    "/NFL",
    "/NDL",
    "/NJH",
    "/NJS",
    "/NP",
    "/XD"
)

$RoboArgs += $ExcludeDirs
$RoboArgs += "/XF"
$RoboArgs += $ExcludeFiles

& robocopy @RoboArgs

if ($LASTEXITCODE -ge 8) {
    throw "Robocopy failed: $LASTEXITCODE"
}

# Collect environment information
Write-Host "[2/5] Collecting environment info..." -ForegroundColor Yellow

$InfoDir = Join-Path $TempDir "_analysis"
New-Item -ItemType Directory -Path $InfoDir -Force | Out-Null

$Info = @(
    "PRESENTATOR PROJECT INFORMATION"
    "Export date: $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
    ""
    "=== RUST ==="
)

if (Get-Command rustc -ErrorAction SilentlyContinue) {
    $Info += (rustc --version)
}

if (Get-Command cargo -ErrorAction SilentlyContinue) {
    $Info += (cargo --version)
}

if (Get-Command rustup -ErrorAction SilentlyContinue) {
    $Info += ""
    $Info += "=== RUST TOOLCHAINS ==="
    $Info += (rustup toolchain list)
    $Info += ""
    $Info += "=== INSTALLED TARGETS ==="
    $Info += (rustup target list --installed)
}

$Info += ""
$Info += "=== WINDOWS ==="
$Info += [System.Environment]::OSVersion.VersionString

$Info | Out-File `
    (Join-Path $InfoDir "environment.txt") `
    -Encoding utf8

# Generate project structure
Write-Host "[3/5] Generating file structure..." -ForegroundColor Yellow

Get-ChildItem -LiteralPath $TempDir -Recurse -File -Force |
    ForEach-Object {
        $_.FullName.Substring($TempDir.Length + 1)
    } |
    Sort-Object |
    Out-File `
        (Join-Path $InfoDir "project_structure.txt") `
        -Encoding utf8

# Collect Git information
Write-Host "[4/5] Collecting Git information..." -ForegroundColor Yellow

if (Get-Command git -ErrorAction SilentlyContinue) {
    if (Test-Path (Join-Path $ProjectRoot ".git")) {
        Push-Location $ProjectRoot

        try {
            git log -20 --oneline |
                Out-File `
                    (Join-Path $InfoDir "git_history.txt") `
                    -Encoding utf8

            git status --short |
                Out-File `
                    (Join-Path $InfoDir "git_status.txt") `
                    -Encoding utf8

            git branch --show-current |
                Out-File `
                    (Join-Path $InfoDir "git_branch.txt") `
                    -Encoding utf8
        }
        finally {
            Pop-Location
        }
    }
}

# Create archive
Write-Host "[5/5] Creating ZIP archive..." -ForegroundColor Yellow

Add-Type -AssemblyName System.IO.Compression.FileSystem

[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $TempDir,
    $ZipPath,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)

Remove-Item -LiteralPath $TempDir -Recurse -Force

$Archive = Get-Item -LiteralPath $ZipPath
$SizeMB = [math]::Round($Archive.Length / 1MB, 2)

Write-Host "`n====================================" -ForegroundColor Green
Write-Host " EXPORT COMPLETED" -ForegroundColor Green
Write-Host "====================================" -ForegroundColor Green
Write-Host "Archive: $ZipPath"
Write-Host "Size: $SizeMB MB"

Invoke-Item (Split-Path $ZipPath -Parent)
