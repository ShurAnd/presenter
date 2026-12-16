param(
    [string]$File = '',
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $File) { $File = Join-Path $root 'review_packages\package144_input\Presentator_144_Integrated_Test.pptx' }
$File = (Resolve-Path -LiteralPath $File).Path
if (-not $OutDir) { $OutDir = Join-Path $root 'target\package144-evidence\native-mute' }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
if (-not [Environment]::UserInteractive) { throw 'Interactive Windows desktop required' }
$ownsApplication = -not [bool](Get-Process -Name POWERPNT -ErrorAction SilentlyContinue)
$sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
$copy = Join-Path $OutDir 'Presentator_144_Integrated_Test.runtime-copy.pptx'
Copy-Item -LiteralPath $File -Destination $copy -Force
$ppt = $null
$pres = $null
$show = $null
$view = $null
$format = $null
$outcome = 'FAIL'
$failure = ''
$record = $null
try {
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    if (-not $ownsApplication -and $ppt.Presentations.Count -ne 0) { throw 'Existing PowerPoint has presentations; refusing to share them with the diagnostic' }
    $pres = $ppt.Presentations.Open($copy, -1, 0, 0)
    $settings = $pres.SlideShowSettings
    $settings.ShowPresenterView = 0
    $show = $settings.Run()
    $view = $show.View
    $view.GotoSlide(10, 0)
    Start-Sleep -Milliseconds 1800
    $player = $view.Player(6)
    $stateBefore = [int]$player.State
    $positionBefore = [double]$player.CurrentPosition
    [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null
    if ($stateBefore -ne 0 -or $positionBefore -le 0) { throw "Auto audio is not playing: state=$stateBefore position=$positionBefore" }
    $shape = $pres.Slides.Item(10).Shapes | Where-Object { $_.Id -eq 6 } | Select-Object -First 1
    if ($null -eq $shape) { throw 'Media Shape.Id=6 missing' }
    $format = $shape.MediaFormat
    $initialMuted = [bool]$format.Muted
    $volume = [double]$format.Volume
    $format.Muted = $true
    $actualMuted = [bool]$format.Muted
    if (-not $actualMuted) { throw 'MediaFormat.Muted readback did not become true' }
    Start-Sleep -Milliseconds 700
    $player = $view.Player(6)
    $stateMuted = [int]$player.State
    $positionMuted = [double]$player.CurrentPosition
    [Runtime.InteropServices.Marshal]::ReleaseComObject($player) | Out-Null
    $playerContinues = $stateMuted -eq 0 -and $positionMuted -gt $positionBefore
    $format.Muted = $false
    $actualUnmuted = -not [bool]$format.Muted
    if (-not $actualUnmuted) { throw 'MediaFormat.Muted readback did not become false' }
    $record = [pscustomobject]@{
        Slide = 10
        PersistentSlideId = 258
        ShapeId = 6
        InitialMuted = $initialMuted
        MutedReadback = $actualMuted
        UnmutedReadback = $actualUnmuted
        Volume = $volume
        StateBefore = $stateBefore
        PositionBeforeMs = $positionBefore
        StateMuted = $stateMuted
        PositionMutedMs = $positionMuted
        PlayerContinues = $playerContinues
        AudibleOutputConfirmed = $false
    }
    $outcome = 'PASS'
    Write-Output "NATIVE144_MUTE OK initial=$initialMuted muted=$actualMuted unmuted=$actualUnmuted volume=$volume state=$stateMuted position_ms=$positionMuted"
} catch {
    $failure = $_.Exception.Message
    Write-Output "NATIVE144_MUTE FAIL error=$failure stack=$($_.ScriptStackTrace)"
} finally {
    if ($null -ne $format -and $null -ne $record) { try { $format.Muted = $record.InitialMuted } catch {} }
    [pscustomobject]@{
        Schema = 1
        Outcome = $outcome
        Error = $failure
        File = $File
        Sha256 = $sha256
        OriginalSha256AfterRun = (Get-FileHash -Algorithm SHA256 -LiteralPath $File).Hash.ToLowerInvariant()
        Result = $record
    } | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $OutDir 'native-mute.json') -Encoding UTF8
    if ($null -ne $view) { try { $view.Exit() } catch {} }
    if ($null -ne $pres) { try { $pres.Close() } catch {} }
    if ($ownsApplication -and $null -ne $ppt) { try { $ppt.Quit() } catch {} }
    foreach ($object in @($format, $view, $show, $pres, $ppt)) {
        if ($null -ne $object) { [Runtime.InteropServices.Marshal]::ReleaseComObject($object) | Out-Null }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
if ($outcome -ne 'PASS') { exit 1 }
