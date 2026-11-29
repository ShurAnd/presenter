param([string]$ProjectRoot = $PSScriptRoot)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $ProjectRoot).Path
if (-not (Test-Path (Join-Path $root 'Cargo.toml'))) { throw 'Cargo.toml not found. Put this script in the project root.' }
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$zip = Join-Path (Split-Path $root -Parent) "Presentator-analysis-$stamp.zip"
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ('Presentator-export-' + [guid]::NewGuid().ToString('N'))
$dirs = @('.git','target','node_modules','.vs','.idea','dist','build','cache','profiles','logs','__pycache__')
$files = @('*.exe','*.dll','*.pdb','*.obj','*.rlib','*.zip','*.rar','*.7z','*.log','*.har','.env','.env.*','*.pem','*.key','*.pfx','*.p12','*.fleet','fleet_settings.json','fleet_identity.json','fleet_trust.json','fleet_identity.json.bak','fleet_trust.json.bak','presentator_settings.json','settings.json','credentials.json','secrets.json','*.dpapi','*.sqlite','*.db')
try {
    New-Item -ItemType Directory -Path $stage | Out-Null
    & robocopy $root $stage /E /XJ /R:1 /W:1 /XD $dirs /XF $files /NFL /NDL /NJH /NJS /NP
    if ($LASTEXITCODE -ge 8) { throw "Robocopy failed: $LASTEXITCODE" }
    $meta = Join-Path $stage '_analysis'
    New-Item -ItemType Directory -Path $meta -Force | Out-Null
    if (Get-Command git -ErrorAction SilentlyContinue) {
        @('Branch:', (& git -C $root branch --show-current), 'Commit:', (& git -C $root rev-parse HEAD), 'Status:', (& git -C $root status --short)) | Set-Content -LiteralPath (Join-Path $meta 'environment.txt') -Encoding UTF8
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [System.IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip)
    Write-Host "Archive: $zip" -ForegroundColor Green
    Write-Host ('Size: {0:N2} MB' -f ((Get-Item -LiteralPath $zip).Length / 1MB))
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
