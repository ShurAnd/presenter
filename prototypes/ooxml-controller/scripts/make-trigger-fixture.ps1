# Creates the synthetic interactive-trigger deck used by the prototype.
# PowerPoint authors a normal click effect; this script moves it into the OOXML
# interactive sequence PowerPoint uses for "triggered by clicking a shape".
# PowerPoint is only the authoring/validation tool; the prototype has no COM
# dependency.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'fixtures\trigger-click.pptx'
$base = Join-Path $env:TEMP ('trigger-base-' + [guid]::NewGuid().ToString('N') + '.pptx')
$work = Join-Path $env:TEMP ('trigger-work-' + [guid]::NewGuid().ToString('N'))

$ppt = New-Object -ComObject PowerPoint.Application
$ppt.Visible = -1
try {
    $pres = $ppt.Presentations.Add()
    $pres.PageSetup.SlideSize = 15 # 16:9
    $slide = $pres.Slides.Add(1, 12)

    $title = $slide.Shapes.AddTextbox(1, 40, 25, 880, 45)
    $title.TextFrame.TextRange.Text = 'Interactive trigger - synthetic deck'
    $title.TextFrame.TextRange.Font.Size = 24
    $title.TextFrame.TextRange.Font.Bold = -1

    $button = $slide.Shapes.AddShape(1, 120, 300, 300, 120) # msoShapeRectangle
    $button.Name = 'TriggerButton'
    $button.Fill.ForeColor.RGB = 0x33CCE6
    $button.TextFrame.TextRange.Text = 'CLICK ME'
    $button.TextFrame.TextRange.Font.Size = 28
    $button.TextFrame.TextRange.Font.Bold = -1

    $target = $slide.Shapes.AddShape(9, 560, 210, 320, 300) # msoShapeOval
    $target.Name = 'TriggerTarget'
    $target.Fill.ForeColor.RGB = 0x66CC33
    $target.Fill.Transparency = 0.35
    $target.Line.Visible = 0

    # msoAnimEffectFade = 10, trigger 1 = msoAnimTriggerOnPageClick.
    $null = $slide.TimeLine.MainSequence.AddEffect($target, 10, 0, 1)

    # A main sequence is kept non-empty with an off-slide dummy; PowerPoint
    # rejects an empty main sequence in some versions. Clicking the canvas
    # advances only this invisible effect.
    $dummy = $slide.Shapes.AddShape(1, 2000, 1500, 10, 10)
    $dummy.Name = 'MainSequenceDummy'
    $dummy.Fill.Visible = 0
    $dummy.Line.Visible = 0
    $null = $slide.TimeLine.MainSequence.AddEffect($dummy, 1, 0, 1)

    $notes = $slide.NotesPage.Shapes.Item(2)
    $notes.TextFrame.TextRange.Text = 'Expected: the oval is hidden; clicking CLICK ME reveals it with Fade; clicking the canvas must not reveal it; the deck must not close on that step.'

    $pres.SaveAs($base, 24)
    $pres.Close()
} finally {
    $ppt.Quit()
}

[System.IO.Compression.ZipFile]::ExtractToDirectory($base, $work)
$slidePath = Join-Path $work 'ppt\slides\slide1.xml'

$doc = New-Object System.Xml.XmlDocument
$doc.PreserveWhitespace = $true
$doc.Load($slidePath)
$ns = New-Object System.Xml.XmlNamespaceManager($doc.NameTable)
$ns.AddNamespace('p', 'http://schemas.openxmlformats.org/presentationml/2006/main')
$ns.AddNamespace('a', 'http://schemas.openxmlformats.org/drawingml/2006/main')

function Get-ShapeId([string]$name) {
    $shape = $doc.SelectSingleNode("//p:sp[p:nvSpPr/p:cNvPr[@name='$name']]", $ns)
    if (-not $shape) { throw "shape '$name' not found" }
    return $shape.SelectSingleNode('p:nvSpPr/p:cNvPr', $ns).GetAttribute('id')
}

$targetId = Get-ShapeId 'TriggerTarget'
$buttonId = Get-ShapeId 'TriggerButton'

$main = $doc.SelectSingleNode("//p:cTn[@nodeType='mainSeq']", $ns)
if (-not $main) { throw 'main sequence not found' }
$mainChildren = $main.SelectSingleNode('p:childTnLst', $ns)

$group = $null
$effectPar = $null
foreach ($par in $mainChildren.SelectNodes('p:par', $ns)) {
    $targetRef = $par.SelectSingleNode(".//p:spTgt[@spid='$targetId']", $ns)
    $effect = $par.SelectSingleNode(".//p:cTn[@nodeType='clickEffect']", $ns)
    if ($targetRef -and $effect) {
        $group = $par
        $effectPar = $par.SelectSingleNode(".//p:par[p:cTn[@nodeType='clickEffect']]", $ns)
        break
    }
}
if (-not $group -or -not $effectPar) { throw 'click effect for the target shape not found' }

$maxId = 0
foreach ($cTn in $doc.SelectNodes('//p:cTn', $ns)) {
    $value = 0
    if ([int]::TryParse($cTn.GetAttribute('id'), [ref]$value)) {
        if ($value -gt $maxId) { $maxId = $value }
    }
}

[void]$mainChildren.RemoveChild($group)

$seqId = $maxId + 1
$group1 = $maxId + 2
$group2 = $maxId + 3
$effectXml = $effectPar.OuterXml

$seqXml = '<p:seq concurrent="1" nextAc="seek" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">' +
    '<p:cTn id="' + $seqId + '" restart="whenNotActive" fill="hold" evtFilter="cancelBubble" nodeType="interactiveSeq">' +
    '<p:stCondLst><p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="' + $buttonId + '"/></p:tgtEl></p:cond></p:stCondLst>' +
    '<p:endSync evt="end" delay="0"><p:rtn val="all"/></p:endSync>' +
    '<p:childTnLst><p:par><p:cTn id="' + $group1 + '" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>' +
    '<p:par><p:cTn id="' + $group2 + '" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>' +
    $effectXml +
    '</p:childTnLst></p:cTn></p:par>' +
    '</p:childTnLst></p:cTn></p:par></p:childTnLst>' +
    '</p:cTn>' +
    '<p:nextCondLst><p:cond evt="onClick" delay="0"><p:tgtEl><p:spTgt spid="' + $buttonId + '"/></p:tgtEl></p:cond></p:nextCondLst>' +
    '</p:seq>'

$tmRoot = $doc.SelectSingleNode("//p:cTn[@nodeType='tmRoot']", $ns)
$rootChildren = $tmRoot.SelectSingleNode('p:childTnLst', $ns)
$fragment = $doc.CreateDocumentFragment()
$fragment.InnerXml = $seqXml
[void]$rootChildren.AppendChild($fragment)

$doc.Save($slidePath)

if (Test-Path $out) { Remove-Item $out -Force }
$zip = [System.IO.Compression.ZipFile]::Open($out, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    $files = Get-ChildItem $work -Recurse -File | Sort-Object @{ Expression = { if ($_.Name -eq '[Content_Types].xml') { 0 } elseif ($_.Name -eq '_rels') { 1 } else { 2 } } }, FullName
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($work.Length + 1).Replace('\', '/')
        $entry = $zip.CreateEntry($relative, [System.IO.Compression.CompressionLevel]::Optimal)
        $stream = $entry.Open()
        try {
            $bytes = [System.IO.File]::ReadAllBytes($file.FullName)
            $stream.Write($bytes, 0, $bytes.Length)
        } finally {
            $stream.Dispose()
        }
    }
} finally {
    $zip.Dispose()
}

# Validate that PowerPoint accepts the authored package and sees the trigger.
$ppt2 = New-Object -ComObject PowerPoint.Application
$ppt2.Visible = -1
try {
    $check = $ppt2.Presentations.Open($out, $false, $false, $false)
    $interactive = $check.Slides.Item(1).TimeLine.InteractiveSequences.Count
    $mainCount = $check.Slides.Item(1).TimeLine.MainSequence.Count
    Write-Host "Created $out"
    Write-Host "PowerPoint validation: interactive_sequences=$interactive main_sequence=$mainCount"
    $check.Close()
} finally {
    $ppt2.Quit()
}

Remove-Item $work -Recurse -Force
Remove-Item $base -Force
