#Requires -Version 5.1
<#
.SYNOPSIS
    Создаёт ZIP рабочих исходников, fixtures, vendor-зависимостей и документации.
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\export_project.ps1
#>
param(
    [string]$ProjectRoot = '',
    [string]$OutputPath = ''
)
$ErrorActionPreference = 'Stop'
if (-not $ProjectRoot) { $ProjectRoot = Split-Path -Parent $PSScriptRoot }
$root = (Resolve-Path -LiteralPath $ProjectRoot).Path
if (-not (Test-Path -LiteralPath (Join-Path $root 'Cargo.toml'))) {
    throw "Cargo.toml not found in $ProjectRoot"
}
if (-not $OutputPath) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $OutputPath = Join-Path (Split-Path -Parent $root) "Presentator-analysis-$stamp.zip"
}
$OutputPath = [IO.Path]::GetFullPath($OutputPath)
if (Test-Path -LiteralPath $OutputPath) { throw "Output already exists: $OutputPath" }
$outputParent = Split-Path -Parent $OutputPath
New-Item -ItemType Directory -Force -Path $outputParent | Out-Null
$stage = Join-Path ([IO.Path]::GetTempPath()) ('presentator-export-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $stage | Out-Null
$manifest = New-Object 'System.Collections.Generic.List[string]'

function Test-Excluded([string]$relative) {
    $path = $relative.Replace('\', '/')
    $parts = $path -split '/'
    if ($parts[0] -in @('.git', 'target', 'review_packages', 'work_packages', 'gen', '.tmp', '.venv-testfiles', 'profiles')) { return $true }
    if ($path -eq 'frontend/dist' -or $path.StartsWith('frontend/dist/')) { return $true }
    if ($parts -contains 'node_modules' -or $parts -contains '__pycache__') { return $true }
    if (@($parts | Where-Object { $_ -like '.selftest*' }).Count -gt 0) { return $true }
    $name = [IO.Path]::GetFileName($path)
    $extension = [IO.Path]::GetExtension($path).ToLowerInvariant()
    if ($name -in @('presentator_settings.json', 'fleet_settings.json', 'fleet_identity.json', 'fleet_trust.json', 'fleet_identity.json.bak', 'fleet_trust.json.bak', 'credentials.json', 'secrets.json', 'id_rsa', 'id_ed25519')) { return $true }
    if ($name -eq '.env' -or $name.StartsWith('.env.')) { return $true }
    if ($extension -in @('.fleet', '.dpapi', '.log', '.har', '.pem', '.key', '.pfx', '.p12', '.crt', '.cer', '.sqlite', '.db', '.diff', '.patch')) { return $true }
    if ($extension -in @('.zip', '.7z', '.rar', '.exe', '.dll', '.pdb') -and -not $path.StartsWith('vendor/')) { return $true }
    return $false
}

try {
    $listed = & git -c core.quotepath=false -C $root ls-files --cached --others --exclude-standard
    if ($LASTEXITCODE -ne 0) { throw 'git ls-files failed' }
    foreach ($entry in $listed) {
        $relative = ([string]$entry).Replace('\', '/')
        if (-not $relative -or $relative.StartsWith('/') -or $relative -match '(^|/)\.\.(/|$)') { continue }
        if (Test-Excluded $relative) { continue }
        $source = Join-Path $root $relative
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { continue }
        $destination = Join-Path $stage $relative
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
        Copy-Item -LiteralPath $source -Destination $destination
        $manifest.Add($relative)
    }
    foreach ($relative in @('vendor/pdfium/pdfium.dll', 'vendor/libmpv/libmpv-2.zip', 'frontend/vendor/ooxml/pptx-vanilla-viewer/dist/index.js')) {
        if ($manifest.Contains($relative)) { continue }
        $source = Join-Path $root $relative
        if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw "Required vendor dependency is missing: $relative" }
        $destination = Join-Path $stage $relative
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
        Copy-Item -LiteralPath $source -Destination $destination
        $manifest.Add($relative)
    }
    $meta = Join-Path $stage '_analysis'
    New-Item -ItemType Directory -Force -Path $meta | Out-Null
    $branch = (& git -C $root branch --show-current | Out-String).Trim()
    $head = (& git -C $root rev-parse HEAD | Out-String).Trim()
    @(
        'Presentator source archive',
        "Branch: $branch",
        "HEAD: $head",
        "Files: $($manifest.Count)",
        'Excluded: Git metadata, build output, node_modules, frontend/dist, review/work packages, logs, profiles, settings, credentials, trust, identity and nested analysis archives.',
        'Necessary vendor dependencies, including committed dist and libmpv archive, are retained.'
    ) | Set-Content -LiteralPath (Join-Path $meta 'README.txt') -Encoding UTF8
    $manifest | Sort-Object | Set-Content -LiteralPath (Join-Path $meta 'FILES.txt') -Encoding UTF8

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $OutputPath, [IO.Compression.CompressionLevel]::Optimal, $false)
    $item = Get-Item -LiteralPath $OutputPath
    Write-Host "Archive: $($item.FullName)" -ForegroundColor Green
    Write-Host "Files: $($manifest.Count); bytes: $($item.Length)"
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
