# Creates the compact package 14.2 trigger corpus through PowerPoint COM.
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$fixtures = Join-Path $root 'fixtures'
$created = @()
$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1

function Add-Text($slide, [string]$text, [double]$left, [double]$top, [double]$width, [double]$height, [int]$size = 24) {
    $shape = $slide.Shapes.AddTextbox(1, $left, $top, $width, $height)
    $shape.TextFrame.TextRange.Text = $text
    $shape.TextFrame.TextRange.Font.Size = $size
    $shape.TextFrame.TextRange.Font.Bold = -1
    return $shape
}

function Add-Button($slide, [string]$name, [string]$text, [double]$left, [double]$top, [int]$color) {
    $shape = $slide.Shapes.AddShape(1, $left, $top, 300, 120)
    $shape.Name = $name
    $shape.Fill.ForeColor.RGB = $color
    $shape.Line.ForeColor.RGB = 0x202020
    $shape.TextFrame.TextRange.Text = $text
    $shape.TextFrame.TextRange.Font.Size = 25
    $shape.TextFrame.TextRange.Font.Bold = -1
    $shape.TextFrame.TextRange.Font.Color.RGB = 0xFFFFFF
    return $shape
}

function Add-Target($slide, [string]$name, [string]$text, [double]$left, [double]$top, [int]$color) {
    $shape = $slide.Shapes.AddShape(9, $left, $top, 250, 150)
    $shape.Name = $name
    $shape.Fill.ForeColor.RGB = $color
    $shape.Line.Visible = 0
    $shape.TextFrame.TextRange.Text = $text
    $shape.TextFrame.TextRange.Font.Size = 23
    $shape.TextFrame.TextRange.Font.Bold = -1
    return $shape
}

function Add-MainDummy($slide) {
    $dummy = $slide.Shapes.AddShape(1, 2000, 1500, 10, 10)
    $dummy.Name = 'MainSequenceDummy'
    $dummy.Fill.Visible = 0
    $dummy.Line.Visible = 0
    $null = $slide.TimeLine.MainSequence.AddEffect($dummy, 1, 0, 1)
}

function Add-Trigger($slide, $button, $target, [int]$effect) {
    $sequence = $slide.TimeLine.InteractiveSequences.Add()
    $added = $sequence.AddEffect($target, $effect, 0, 4)
    $added.Timing.TriggerShape = $button
    return @{ Sequence = $sequence; Effect = $added }
}

function Save-Deck($pres, [string]$name, [string]$purpose) {
    $path = Join-Path $fixtures ($name + '.pptx')
    $pres.SaveAs($path, 24)
    $pres.Close()
    $script:created += @{ name = $name + '.pptx'; purpose = $purpose }
}

try {
    $pres = $ppt.Presentations.Add()
    $pres.PageSetup.SlideSize = 15
    $slide = $pres.Slides.Add(1, 12)
    $null = Add-Text $slide 'TWO INDEPENDENT TRIGGERS' 55 30 850 55 28
    $a = Add-Button $slide 'TriggerA' 'TRIGGER A' 65 140 0xC75A00
    $b = Add-Button $slide 'TriggerB' 'TRIGGER B' 595 140 0x007A78
    $targetA = Add-Target $slide 'TargetA' 'A VISIBLE' 90 350 0x2A9D30
    $targetB = Add-Target $slide 'TargetB' 'B VISIBLE' 620 350 0x2A9D30
    $null = Add-Trigger $slide $a $targetA 1
    $null = Add-Trigger $slide $b $targetB 1
    Add-MainDummy $slide
    $null = Add-Text ($pres.Slides.Add(2, 12)) 'SLIDE 2 — ORDINARY NAVIGATION' 80 220 800 80 32
    Save-Deck $pres 'triggers-basic' 'Two large independent click triggers reveal two initially hidden objects.'

    $pres = $ppt.Presentations.Add()
    $pres.PageSetup.SlideSize = 15
    $slide = $pres.Slides.Add(1, 12)
    $null = Add-Text $slide 'GROUP + REPEAT + HIDE' 55 30 850 55 28
    $groupButton = Add-Button $slide 'TriggerGroup' 'PLAY GROUP' 70 130 0x6A4AAD
    $groupA = Add-Target $slide 'GroupTargetA' 'GROUP A' 90 340 0x2A9D30
    $groupB = Add-Target $slide 'GroupTargetB' 'GROUP B' 385 340 0xC75A00
    $sequence = $slide.TimeLine.InteractiveSequences.Add()
    $first = $sequence.AddEffect($groupA, 1, 0, 4)
    $first.Timing.TriggerShape = $groupButton
    $null = $sequence.AddEffect($groupB, 10, 0, 2)
    $last = $sequence.AddEffect($groupA, 1, 0, 4)
    $last.Exit = -1
    $last.Timing.TriggerShape = $groupButton
    $null = Add-Text ($pres.Slides.Add(2, 12)) 'REPEAT FIXTURE — SLIDE 2' 80 220 800 80 32
    Save-Deck $pres 'triggers-repeat' 'One trigger starts an entrance plus a with-previous effect; the next activation hides A; PowerPoint restart semantics apply afterwards.'

    $pres = $ppt.Presentations.Add()
    $pres.PageSetup.SlideSize = 15
    $slide = $pres.Slides.Add(1, 12)
    $null = Add-Text $slide 'TRIGGER + MAIN SEQUENCE' 55 30 850 55 28
    $button = Add-Button $slide 'TriggerNavigation' 'TRIGGER ONLY' 65 125 0x007A78
    $target = Add-Target $slide 'TriggeredObject' 'TRIGGERED' 90 340 0x2A9D30
    $null = Add-Trigger $slide $button $target 1
    $mainTarget = Add-Target $slide 'MainSequenceObject' 'MAIN NEXT' 590 340 0xC75A00
    $null = $slide.TimeLine.MainSequence.AddEffect($mainTarget, 1, 0, 1)
    $null = Add-Text ($pres.Slides.Add(2, 12)) 'SLIDE 2 — PREVIOUS RETURNS TO TRIGGERS' 65 220 830 80 29
    $null = Add-Text ($pres.Slides.Add(3, 12)) 'SLIDE 3 — END' 80 220 800 80 32
    Save-Deck $pres 'triggers-navigation' 'A trigger must not advance the main sequence; ordinary Next starts its entrance and then changes slides; Previous revisits the trigger slide.'

    $pres = $ppt.Presentations.Add()
    $pres.PageSetup.SlideSize = 15
    $slide = $pres.Slides.Add(1, 12)
    $null = Add-Text $slide 'VISIBILITY AND Z-ORDER' 55 30 850 55 28
    $covered = Add-Button $slide 'CoveredTrigger' 'COVERED TRIGGER' 55 130 0x007A78
    $coveredTarget = Add-Target $slide 'CoveredTarget' 'MUST STAY HIDDEN' 90 340 0x2A9D30
    $null = Add-Trigger $slide $covered $coveredTarget 1
    $blocker = $slide.Shapes.AddShape(1, 45, 115, 340, 160)
    $blocker.Name = 'OpaqueBlocker'
    $blocker.Fill.ForeColor.RGB = 0x3030C0
    $blocker.TextFrame.TextRange.Text = 'BLOCKER'
    $blocker.TextFrame.TextRange.Font.Size = 28
    $blocker.TextFrame.TextRange.Font.Bold = -1
    $hidden = Add-Button $slide 'InitiallyHiddenTrigger' 'INITIALLY HIDDEN' 430 130 0x6A4AAD
    $hiddenTarget = Add-Target $slide 'HiddenTarget' 'HIDDEN TRIGGER RAN' 460 340 0x2A9D30
    $null = Add-Trigger $slide $hidden $hiddenTarget 1
    $null = $slide.TimeLine.MainSequence.AddEffect($hidden, 1, 0, 1)
    $null = Add-Text ($pres.Slides.Add(2, 12)) 'VISIBILITY FIXTURE — SLIDE 2' 80 220 800 80 32
    Save-Deck $pres 'triggers-visibility' 'An opaque topmost shape blocks its covered trigger; an initially hidden trigger becomes available only after the ordinary main-sequence reveal.'
} finally {
    $ppt.Quit()
}

$manifest = [ordered]@{
    schema = 1
    package = '14.2'
    files = @($created | ForEach-Object {
        $path = Join-Path $fixtures $_.name
        [ordered]@{
            name = $_.name
            purpose = $_.purpose
            bytes = (Get-Item $path).Length
            sha256 = (Get-FileHash -Algorithm SHA256 $path).Hash.ToLowerInvariant()
        }
    })
}
$manifest | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $fixtures 'triggers-manifest.json')
$created | ForEach-Object { Write-Host "Created $($_.name)" }
