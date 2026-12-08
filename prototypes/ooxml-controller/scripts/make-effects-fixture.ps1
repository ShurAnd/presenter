# Creates a compact corpus with one animation family per slide.
# PowerPoint is only the authoring tool; the prototype itself does not use COM.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'fixtures\effects-corpus.pptx'

$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
$pres = $ppt.Presentations.Add()
try {
    $pres.PageSetup.SlideSize = 15 # 16:9
    $specs = @(
        @{ title = 'Appear'; effect = 1; trigger = 1 },
        @{ title = 'Disappear (Exit)'; effect = 1; trigger = 1; exit = $true },
        @{ title = 'Fade'; effect = 10; trigger = 1 },
        @{ title = 'Fly In'; effect = 2; trigger = 1 },
        @{ title = 'Wipe'; effect = 22; trigger = 1 },
        @{ title = 'Zoom'; effect = 23; trigger = 1 },
        @{ title = 'Spin'; effect = 61; trigger = 1 },
        @{ title = 'Wheel'; effect = 21; trigger = 1 },
        @{ title = 'Motion Path (Curved Square)'; effect = 105; trigger = 1 },
        @{ title = 'Sequential / With Previous / After Previous'; effects = @(1, 10, 23) },
        @{ title = 'Text animation'; effect = 10; trigger = 1; text = $true }
    )
    for ($i = 0; $i -lt $specs.Count; $i++) {
        $spec = $specs[$i]
        $slide = $pres.Slides.Add($i + 1, 12)
        $title = $slide.Shapes.AddTextbox(1, 50, 35, 860, 70)
        $title.TextFrame.TextRange.Text = $spec.title
        $title.TextFrame.TextRange.Font.Size = 28
        $title.TextFrame.TextRange.Font.Bold = -1

        if ($spec.text) {
            $box = $slide.Shapes.AddTextbox(1, 120, 160, 760, 300)
            $box.TextFrame.TextRange.Text = "Первый абзац`rВторой абзац`rТретий абзац"
            $box.TextFrame.TextRange.Font.Size = 28
            $eff = $slide.TimeLine.MainSequence.AddEffect($box, $spec.effect, 2, $spec.trigger)
            $null = $eff
        } elseif ($spec.effects) {
            $colors = @(0x66CC33, 0x33CCE6, 0xE6CC33)
            for ($j = 0; $j -lt 3; $j++) {
                $shape = $slide.Shapes.AddShape(9, 120 + ($j * 230), 190, 190, 190)
                $shape.Fill.ForeColor.RGB = $colors[$j]
                $shape.Fill.Transparency = 0.25
                $shape.Line.Visible = 0
                $eff = $slide.TimeLine.MainSequence.AddEffect($shape, $spec.effects[$j], 0, $spec.trigger + $j)
                $null = $eff
            }
        } else {
            $shape = $slide.Shapes.AddShape(9, 330, 190, 300, 220)
            $shape.Fill.ForeColor.RGB = 0x66CC33
            $shape.Fill.Transparency = 0.25
            $shape.Line.Visible = 0
            $eff = $slide.TimeLine.MainSequence.AddEffect($shape, $spec.effect, 0, $spec.trigger)
            if ($spec.exit) { $eff.Exit = -1 }
        }

        $notes = $slide.NotesPage.Shapes.Item(2)
        $notes.TextFrame.TextRange.Text = "Expected: $($spec.title); one click per listed step; Previous reverses the last step. The deck must not close until the end-of-show screen."
    }

    $pres.SaveAs($out, 24)
    Write-Host "Created $out"
} finally {
    $pres.Close()
    $ppt.Quit()
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null
    [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
}
