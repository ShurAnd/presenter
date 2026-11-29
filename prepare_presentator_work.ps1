#requires -Version 5.1
param(
    [string]$ProjectRoot = (Get-Location).Path,
    [switch]$IncludeCoverage,
    [switch]$IncludeTestLogs
)
$ErrorActionPreference = 'Stop'
$ProjectRoot = (Resolve-Path -LiteralPath $ProjectRoot).Path
if (-not (Test-Path -LiteralPath (Join-Path $ProjectRoot 'Cargo.toml'))) { throw "Cargo.toml not found in $ProjectRoot. Run from Presentator root or specify -ProjectRoot." }
$stamp = Get-Date -Format 'yyyyMMdd_HHmmss'
$outDir = Join-Path $ProjectRoot 'work_packages'
New-Item -ItemType Directory -Path $outDir -Force | Out-Null
$tmp = Join-Path $env:TEMP ("Presentator_Work_{0}_{1}" -f $stamp, $PID)
New-Item -ItemType Directory -Path $tmp -Force | Out-Null
$archive = Join-Path $outDir ("Presentator_for_Work_{0}.zip" -f $stamp)
$excludeDirs = @('.git','target','node_modules','.vs','.idea','.vscode','review_packages','work_packages','dist','build','release','__pycache__')
$excludeNames = @('.env','.env.local','.env.production','.env.development','id_rsa','id_ed25519','credentials.json','secrets.json','config.local.json','settings.local.json')
$excludeExts = @('.exe','.dll','.pdb','.obj','.o','.rlib','.rmeta','.mp4','.mov','.avi','.mkv','.pdf','.ppt','.pptx','.zip','.7z','.rar','.pem','.pfx','.p12','.key','.sqlite','.db')
$allowRoots = @('src','tests','benches','scripts','assets','vendor')
$allowTop = @('Cargo.toml','Cargo.lock','build.rs','rust-toolchain.toml','rust-toolchain','README.md','.gitignore','.cargo/config.toml')
$manifest = New-Object 'System.Collections.Generic.List[string]'
function Copy-RelativeFile([string]$relative) {
    $relative = $relative.Replace('/','\')
    $source = Join-Path $ProjectRoot $relative
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { return }
    $dest = Join-Path $tmp $relative
    New-Item -ItemType Directory -Path (Split-Path $dest -Parent) -Force | Out-Null
    Copy-Item -LiteralPath $source -Destination $dest -Force
    $script:manifest.Add($relative.Replace('\','/'))
}
foreach ($f in $allowTop) { Copy-RelativeFile $f }
# Collect documentation and patch/test inventory files from the project root.
Get-ChildItem -LiteralPath $ProjectRoot -File -Force | Where-Object {
    $_.Extension -in @('.md','.patch','.csv','.txt') -and $_.Name -notmatch '(?i)(secret|password|credential|token|private|\.env)'
} | ForEach-Object { Copy-RelativeFile $_.Name }
foreach ($root in $allowRoots) {
    $path = Join-Path $ProjectRoot $root
    if (-not (Test-Path -LiteralPath $path -PathType Container)) { continue }
    Get-ChildItem -LiteralPath $path -File -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object {
        $relative = $_.FullName.Substring($ProjectRoot.Length).TrimStart('\','/')
        $parts = $relative -split '[\\/]'
        if (@($parts | Where-Object { $_ -in $excludeDirs }).Count -gt 0) { return }
        if ($_.Name -in $excludeNames -or $_.Name -match '(?i)(secret|credential|private[_-]?key|password|token)' ) { return }
        if ($_.Extension.ToLowerInvariant() -in $excludeExts) { return }
        if ($_.Length -gt 20MB) { return }
        Copy-RelativeFile $relative
    }
}
# Include the latest coverage ZIP as an unchanged archive (only on request).
if ($IncludeCoverage) {
    $coverage = Join-Path $ProjectRoot 'target/Presentator_stage13_coverage.zip'
    if (-not (Test-Path -LiteralPath $coverage)) {
        $coverage = Get-ChildItem -LiteralPath (Join-Path $ProjectRoot 'target') -Filter '*coverage*.zip' -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
    if ($coverage -and (Test-Path -LiteralPath $coverage)) {
        $dest = Join-Path $tmp 'reports/latest_coverage.zip'
        New-Item -ItemType Directory -Path (Split-Path $dest -Parent) -Force | Out-Null
        Copy-Item -LiteralPath $coverage -Destination $dest
        $manifest.Add('reports/latest_coverage.zip')
    } else { Write-Warning 'Coverage ZIP not found; continue without it.' }
}
if ($IncludeTestLogs) {
    $logsDir = Join-Path $ProjectRoot 'target/presentator-coverage/stage13-logs'
    if (Test-Path -LiteralPath $logsDir) {
        Get-ChildItem -LiteralPath $logsDir -File | Where-Object { $_.Extension -in @('.log','.txt') -and $_.Length -le 5MB } | ForEach-Object {
            $dest = Join-Path $tmp ('reports/logs/' + $_.Name)
            New-Item -ItemType Directory -Path (Split-Path $dest -Parent) -Force | Out-Null
            Copy-Item -LiteralPath $_.FullName -Destination $dest
            $manifest.Add('reports/logs/' + $_.Name)
        }
    }
}
$infoDir = Join-Path $tmp '_handoff'
New-Item -ItemType Directory -Path $infoDir -Force | Out-Null
$info = @(
    'Presentator handoff for ChatGPT Work',
    ('Created: ' + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss')),
    ('Project directory: ' + $ProjectRoot),
    'Status: Stage 13 complete. Stage 14 planned: reliability/failure paths, PowerPoint/video/render/main.rs, branch coverage.',
    'Last known merged coverage: 69.31% lines, 69.61% functions; 371 safe tests + 4 separately run native/stress tests passed.',
    'Please inspect source and coverage report, propose safe stage 14 changes and provide a replacement ZIP.',
    'Do not modify production behavior just to increase coverage; preserve functioning features.',
    'No GUI automation until meaningful test coverage plan is completed.'
)
$info | Set-Content -LiteralPath (Join-Path $infoDir 'HANDOFF_README.txt') -Encoding UTF8
$manifest | Sort-Object | Set-Content -LiteralPath (Join-Path $infoDir 'FILE_MANIFEST.txt') -Encoding UTF8
try { (& git -C $ProjectRoot status --short 2>&1 | Out-String) | Set-Content -LiteralPath (Join-Path $infoDir 'git_status.txt') -Encoding UTF8 } catch {}
try { (& git -C $ProjectRoot log -8 --pretty=format:'%h %s' 2>&1 | Out-String) | Set-Content -LiteralPath (Join-Path $infoDir 'git_recent_commits.txt') -Encoding UTF8 } catch {}
try { (& rustc --version 2>&1 | Out-String) | Set-Content -LiteralPath (Join-Path $infoDir 'rust_version.txt') -Encoding UTF8 } catch {}
try { (& cargo --version 2>&1 | Out-String) | Set-Content -LiteralPath (Join-Path $infoDir 'cargo_version.txt') -Encoding UTF8 } catch {}
try {
    Compress-Archive -Path (Join-Path $tmp '*') -DestinationPath $archive -CompressionLevel Optimal -Force
    Write-Host "Created: $archive" -ForegroundColor Green
    Write-Host "Files: $($manifest.Count) + handoff metadata"
    Write-Host 'Review the archive for sensitive information before uploading to ChatGPT Work.'
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
