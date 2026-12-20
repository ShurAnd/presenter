#Requires -Version 5.1
param(
    [Parameter(ParameterSetName = 'RunDir', Mandatory = $true)]
    [string]$RunDir,

    [Parameter(ParameterSetName = 'Manifest', Mandatory = $true)]
    [string]$Manifest,

    [switch]$Wait,

    [ValidateRange(1, 120)]
    [int]$TimeoutSeconds = 25
)

$ErrorActionPreference = 'Stop'
if ($PSCmdlet.ParameterSetName -eq 'Manifest') {
    $Manifest = (Resolve-Path -LiteralPath $Manifest).Path
    $RunDir = Split-Path -Parent $Manifest
}
$RunDir = [IO.Path]::GetFullPath($RunDir)
$manifestPath = Join-Path $RunDir 'manifest.json'
$labPid = 0
if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
    $state = Get-Content -LiteralPath $manifestPath -Encoding UTF8 -Raw | ConvertFrom-Json
    $labPid = [int]$state.lab_pid
}
$request = [pscustomobject]@{
    schema = 1
    action = 'shutdown'
    request_id = [guid]::NewGuid().ToString('N')
} | ConvertTo-Json -Compress
$temporary = Join-Path $RunDir 'shutdown.request.tmp'
Set-Content -LiteralPath $temporary -Value $request -Encoding UTF8
Move-Item -LiteralPath $temporary -Destination (Join-Path $RunDir 'shutdown.request') -Force
Write-Host "Visual Lab shutdown requested: $RunDir"
if ($Wait -and $labPid -gt 0) {
    $process = Get-Process -Id $labPid -ErrorAction SilentlyContinue
    if ($null -ne $process -and -not $process.WaitForExit($TimeoutSeconds * 1000)) {
        throw "Visual Lab PID $labPid did not exit within $TimeoutSeconds s. No process was killed by image name."
    }
    Write-Host 'Visual Lab process exited.'
}
