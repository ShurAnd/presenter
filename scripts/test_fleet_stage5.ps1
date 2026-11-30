#Requires -Version 5.1
param(
    [string]$Exe = '',
    [ValidateRange(1, 65535)][int]$Port = 15913,
    [ValidateRange(10, 300)][int]$TimeoutSeconds = 180,
    [switch]$KeepProfiles,
    [switch]$SkipComSlideCheck
)

$arguments = @{
    Stage5 = $true
    Port = $Port
    TimeoutSeconds = $TimeoutSeconds
    KeepProfiles = $KeepProfiles
    SkipComSlideCheck = $SkipComSlideCheck
}
if (-not [string]::IsNullOrWhiteSpace($Exe)) { $arguments.Exe = $Exe }
& (Join-Path $PSScriptRoot 'test_fleet_stage4.ps1') @arguments
exit $LASTEXITCODE
