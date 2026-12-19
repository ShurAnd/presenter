# Creates the synthetic Wheel scenario used by the OOXML feasibility prototype.
# PowerPoint is only a fixture generator here; the prototype itself must not
# require PowerPoint. Requires a locally installed Microsoft PowerPoint.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'fixtures\wheel-transparent-table.pptx'

$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
$pres = $ppt.Presentations.Add()
try {
    $pres.PageSetup.SlideSize = 15 # ppSlideSizeOnScreen16x9
    $slide = $pres.Slides.Add(1, 12) # ppLayoutBlank

    $title = $slide.Shapes.AddTextbox(1, 40, 20, 880, 40)
    $title.TextFrame.TextRange.Text = 'Wheel over a table - synthetic acceptance deck'
    $title.TextFrame.TextRange.Font.Size = 22
    $title.TextFrame.TextRange.Font.Bold = -1

    $table = $slide.Shapes.AddTable(5, 4, 60, 95, 840, 390)
    for ($r = 1; $r -le 5; $r++) {
        for ($c = 1; $c -le 4; $c++) {
            $cell = $table.Table.Cell($r, $c)
            $cell.Shape.TextFrame.TextRange.Text = "R$r C$c"
            $cell.Shape.TextFrame.TextRange.Font.Size = 16
            $cell.Shape.Fill.ForeColor.RGB = 0xF2F2F2
        }
    }

    # Three semi-transparent overlays appear one by one with Wheel (effect 21).
    $colors = @(0x66CC33, 0x33CCE6, 0x66CC33)
    $positions = @(
        @(110, 150, 300, 130),
        @(420, 220, 330, 120),
        @(180, 350, 370, 110)
    )
    $shapes = @()
    for ($i = 0; $i -lt 3; $i++) {
        $p = $positions[$i]
        $shape = $slide.Shapes.AddShape(9, $p[0], $p[1], $p[2], $p[3]) # msoShapeOval
        $shape.Name = "WheelOverlay$($i + 1)"
        $shape.Fill.ForeColor.RGB = $colors[$i]
        $shape.Fill.Transparency = 0.55
        $shape.Line.Visible = 0
        $shapes += $shape
    }

    $seq = $slide.TimeLine.MainSequence
    foreach ($shape in $shapes) {
        # msoAnimEffectWheel = 21; msoAnimTriggerOnPageClick = 1.
        $null = $seq.AddEffect($shape, 21, 0, 1)
    }

    $notes = $slide.NotesPage.Shapes.Item(2)
    $notes.TextFrame.TextRange.Text = 'Expected: each click reveals one Wheel overlay in order; Previous reverses the step; the deck must not close at the last step.'

    $pres.SaveAs($out, 24) # ppSaveAsOpenXMLPresentation
    Write-Host "Created $out"
} finally {
    $pres.Close()
    $ppt.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
}
