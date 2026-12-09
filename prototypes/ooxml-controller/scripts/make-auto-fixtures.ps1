# Synthetic automatic-animation fixtures for FIX 2.1.1.
# PowerPoint is only the authoring tool; the prototype has no COM dependency.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$fixtures = Join-Path $root 'fixtures'

function New-Deck {
    param([string]$Path, [scriptblock]$Build)
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    $pres = $ppt.Presentations.Add()
    try {
        $pres.PageSetup.SlideSize = 15 # 16:9
        & $Build $pres
        $pres.SaveAs($Path, 24)
        Write-Host "Created $Path"
    } finally {
        $pres.Close()
        $ppt.Quit()
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
    }
}

function Add-TextAnimationSlide {
    param($pres, [bool]$WithSecondSlide)
    $slide = $pres.Slides.Add(1, 12)
    $title = $slide.Shapes.AddTextbox(1, 50, 35, 860, 55)
    $title.TextFrame.TextRange.Text = 'Automatic text animation'
    $title.TextFrame.TextRange.Font.Size = 26
    $title.TextFrame.TextRange.Font.Bold = -1
    $box = $slide.Shapes.AddTextbox(1, 110, 170, 740, 240)
    $box.TextFrame.TextRange.Text = "This text appears automatically.`rIt must finish in place when Next is pressed.`rThe slide must not change on that click."
    $box.TextFrame.TextRange.Font.Size = 28
    # msoAnimEffectFade = 10, trigger 2 = msoAnimTriggerWithPrevious:
    # the first build auto-plays when the slide opens.
    $effect = $slide.TimeLine.MainSequence.AddEffect($box, 10, 0, 2)
    $effect.Timing.Duration = 3
    $slide.NotesPage.Shapes.Item(2).TextFrame.TextRange.Text = 'Expected: auto fade starts on entry; Next during it completes the text and stays; the next Next goes to slide 2.'
    if ($WithSecondSlide) {
        $second = $pres.Slides.Add(2, 12)
        $second.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Second slide'
    }
}

New-Deck (Join-Path $fixtures 'auto-text.pptx') {
    param($pres)
    Add-TextAnimationSlide $pres $true
}

New-Deck (Join-Path $fixtures 'auto-text-last.pptx') {
    param($pres)
    Add-TextAnimationSlide $pres $false
}

# Auto chain: first auto (with previous), second auto (after previous),
# third only by click. This checks that auto starts are registered without
# turning the whole chain into a user click.
New-Deck (Join-Path $fixtures 'auto-chain.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    $slide.Shapes.AddTextbox(1, 50, 25, 860, 50).TextFrame.TextRange.Text = 'Automatic chain + click'
    $first = $slide.Shapes.AddTextbox(1, 100, 130, 760, 60)
    $first.TextFrame.TextRange.Text = '1. automatic (with previous)'
    $first.TextFrame.TextRange.Font.Size = 28
    $second = $slide.Shapes.AddTextbox(1, 100, 230, 760, 60)
    $second.TextFrame.TextRange.Text = '2. automatic (after previous)'
    $second.TextFrame.TextRange.Font.Size = 28
    $third = $slide.Shapes.AddTextbox(1, 100, 330, 760, 60)
    $third.TextFrame.TextRange.Text = '3. user click'
    $third.TextFrame.TextRange.Font.Size = 28
    $e1 = $slide.TimeLine.MainSequence.AddEffect($first, 10, 0, 2)  # with previous
    $e1.Timing.Duration = 2
    $e2 = $slide.TimeLine.MainSequence.AddEffect($second, 10, 0, 3) # after previous
    $e2.Timing.Duration = 2
    $e3 = $slide.TimeLine.MainSequence.AddEffect($third, 10, 0, 1)  # on click
    $e3.Timing.Duration = 2
    $slide.NotesPage.Shapes.Item(2).TextFrame.TextRange.Text = 'Expected: first two appear automatically; Next during an auto effect completes it in place; the third needs a separate click.'
    $secondSlide = $pres.Slides.Add(2, 12)
    $secondSlide.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Second slide'
}
