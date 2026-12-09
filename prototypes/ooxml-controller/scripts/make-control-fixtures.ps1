# Additional synthetic fixtures for the package 2.1 control tests.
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

# A1/A2: one long (3 s) entrance animation on the first and on the only slide.
New-Deck (Join-Path $fixtures 'long-animation.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    $title = $slide.Shapes.AddTextbox(1, 40, 25, 880, 50)
    $title.TextFrame.TextRange.Text = 'Long animation - first slide'
    $title.TextFrame.TextRange.Font.Size = 26
    $shape = $slide.Shapes.AddShape(9, 330, 190, 300, 220)
    $shape.Fill.ForeColor.RGB = 0x66CC33
    $shape.Fill.Transparency = 0.25
    $effect = $slide.TimeLine.MainSequence.AddEffect($shape, 10, 0, 1)
    $effect.Timing.Duration = 3
    $slide.NotesPage.Shapes.Item(2).TextFrame.TextRange.Text = 'Expected: first Next starts a 3 s Fade; a Next during it finishes the fade and stays; the following Next opens slide 2.'
    $second = $pres.Slides.Add(2, 12)
    $second.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Second slide'
}
New-Deck (Join-Path $fixtures 'long-animation-last.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    $slide.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Long animation - only slide'
    $shape = $slide.Shapes.AddShape(9, 330, 190, 300, 220)
    $shape.Fill.ForeColor.RGB = 0x33CCE6
    $shape.Fill.Transparency = 0.25
    $effect = $slide.TimeLine.MainSequence.AddEffect($shape, 10, 0, 1)
    $effect.Timing.Duration = 3
    $slide.NotesPage.Shapes.Item(2).TextFrame.TextRange.Text = 'Expected: Next starts the fade; Next during it finishes it and stays; the show does not close.'
}

# F: 35 simple slides, enough to cross the old 30-thumbnail limit.
New-Deck (Join-Path $fixtures 'many-slides.pptx') {
    param($pres)
    for ($i = 1; $i -le 35; $i += 1) {
        $slide = $pres.Slides.Add($i, 12)
        $box = $slide.Shapes.AddTextbox(1, 50, 70, 860, 80)
        $box.TextFrame.TextRange.Text = "Slide $i of 35"
        $box.TextFrame.TextRange.Font.Size = 32
        $box.TextFrame.TextRange.Font.Bold = -1
        $note = $slide.NotesPage.Shapes.Item(2)
        $note.TextFrame.TextRange.Text = 'Thumbnail laziness fixture.'
    }
}

# F: 105 simple slides, 100+ thumbnail/lazy-window test.
New-Deck (Join-Path $fixtures 'many-slides-105.pptx') {
    param($pres)
    for ($i = 1; $i -le 105; $i += 1) {
        $slide = $pres.Slides.Add($i, 12)
        $box = $slide.Shapes.AddTextbox(1, 50, 70, 860, 80)
        $box.TextFrame.TextRange.Text = "Slide $i of 105"
        $box.TextFrame.TextRange.Font.Size = 32
        $box.TextFrame.TextRange.Font.Bold = -1
    }
}

# E2: internal slide hyperlink on a shape (ppActionHyperlink, SubAddress=2).
New-Deck (Join-Path $fixtures 'internal-link.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    $slide.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Internal hyperlink'
    $shape = $slide.Shapes.AddShape(1, 300, 220, 360, 120)
    $shape.Fill.ForeColor.RGB = 0x66CC33
    $shape.TextFrame.TextRange.Text = 'GO TO SLIDE 2'
    $shape.TextFrame.TextRange.Font.Size = 28
    try {
        $shape.ActionSettings(1).Action = 7
        $shape.ActionSettings(1).Hyperlink.SubAddress = '2'
        Write-Host 'Internal hyperlink set'
    } catch {
        Write-Host "Internal hyperlink failed: $($_.Exception.Message)"
    }
    $second = $pres.Slides.Add(2, 12)
    $second.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Second slide reached by link'
}
