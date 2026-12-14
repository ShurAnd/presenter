# Creates three sequential Appear steps and a second slide for Shared Chairman Lab.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'fixtures\shared-chairman-animations.pptx'

$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
$pres = $ppt.Presentations.Add()
try {
    $pres.PageSetup.SlideSize = 15
    $slide = $pres.Slides.Add(1, 12)
    $title = $slide.Shapes.AddTextbox(1, 40, 20, 880, 40)
    $title.TextFrame.TextRange.Text = 'Shared Chairman - three sequential Appear steps'
    $title.TextFrame.TextRange.Font.Size = 22
    $seq = $slide.TimeLine.MainSequence
    for ($i = 1; $i -le 3; $i++) {
        $shape = $slide.Shapes.AddTextbox(1, 80, 100 + $i * 90, 760, 60)
        $shape.Name = "ChairmanStep$i"
        $shape.TextFrame.TextRange.Text = "Step $i"
        $shape.TextFrame.TextRange.Font.Size = 28
        $effect = $seq.AddEffect($shape, 1, 0, 1)
        $effect.Timing.Duration = 0.5
    }
    $slide.NotesPage.Shapes.Item(2).TextFrame.TextRange.Text = 'Expected: Chairman/Operator alternate steps 1/2/3; the next Operator action opens slide 2.'
    $second = $pres.Slides.Add(2, 12)
    $second.Shapes.AddTextbox(1, 40, 25, 880, 50).TextFrame.TextRange.Text = 'Second slide'
    $pres.SaveAs($out, 24)
    Write-Host "Created $out"
} finally {
    $pres.Close()
    $ppt.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
}
