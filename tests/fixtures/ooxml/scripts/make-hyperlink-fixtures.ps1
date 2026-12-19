$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$fixtures = Join-Path $root 'fixtures'
$assets = Resolve-Path (Join-Path $root '..\..\..\assets')

function New-Deck {
    param([string]$Path, [scriptblock]$Build)
    $ppt = New-Object -ComObject PowerPoint.Application
    $ppt.Visible = -1
    $pres = $ppt.Presentations.Add()
    try {
        $pres.PageSetup.SlideSize = 15
        & $Build $pres
        $pres.SaveAs($Path, 24)
        Write-Output "Created $Path"
    } finally {
        $pres.Close()
        $ppt.Quit()
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($pres) | Out-Null
        [System.Runtime.InteropServices.Marshal]::ReleaseComObject($ppt) | Out-Null
        [GC]::Collect()
        [GC]::WaitForPendingFinalizers()
    }
}

function Add-Label {
    param($Slide, [string]$Text)
    $box = $Slide.Shapes.AddTextbox(1, 35, 25, 890, 45)
    $box.TextFrame.TextRange.Text = $Text
    $box.TextFrame.TextRange.Font.Size = 24
    return $box
}

function Set-Link {
    param($Shape, [int]$Target)
    $Shape.ActionSettings(1).Action = 7
    $Shape.ActionSettings(1).Hyperlink.SubAddress = [string]$Target
}

function Add-LinkShape {
    param(
        $Slide,
        [string]$Text,
        [int]$Target,
        [double]$Left,
        [double]$Top,
        [double]$Width = 260,
        [double]$Height = 70,
        [int]$Color = 0x66CC33,
        [double]$Transparency = 0
    )
    $shape = $Slide.Shapes.AddShape(1, $Left, $Top, $Width, $Height)
    $shape.Fill.ForeColor.RGB = $Color
    $shape.Fill.Transparency = $Transparency
    $shape.TextFrame.TextRange.Text = $Text
    $shape.TextFrame.TextRange.Font.Size = 20
    Set-Link $shape $Target
    return $shape
}

function Add-BackLink {
    param($Slide, [int]$Target = 1)
    return Add-LinkShape $Slide 'BACK TO SLIDE 1' $Target 350 400 300 75
}

New-Deck (Join-Path $fixtures 'hyperlinks-regions.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    Add-Label $slide 'Hyperlink regions corpus' | Out-Null
    Add-LinkShape $slide 'GO TO SLIDE 3' 3 350 160 260 75 | Out-Null
    $lastViewed = $slide.Shapes.AddShape(134, 350, 250, 180, 65)
    $lastViewed.Fill.ForeColor.RGB = 0x666666
    $lastViewed.TextFrame.TextRange.Text = 'LAST VIEWED'
    $lastViewed.ActionSettings(1).Action = 5
    $nextAction = $slide.Shapes.AddShape(132, 560, 250, 180, 65)
    $nextAction.Fill.ForeColor.RGB = 0xCC6633
    $nextAction.TextFrame.TextRange.Text = 'NEXT ACTION'
    $nextAction.ActionSettings(1).Action = 1

    $text = $slide.Shapes.AddTextbox(1, 40, 105, 870, 48)
    $range = $text.TextFrame.TextRange
    $range.Text = 'TEXT TO 2          TEXT TO 4'
    $range.Characters(1, 9).ActionSettings(1).Action = 7
    $range.Characters(1, 9).ActionSettings(1).Hyperlink.SubAddress = '2'
    $range.Characters(20, 9).ActionSettings(1).Action = 7
    $range.Characters(20, 9).ActionSettings(1).Hyperlink.SubAddress = '4'

    $picture = $slide.Shapes.AddPicture((Join-Path $assets 'background.png'), 0, -1, 35, 280, 150, 90)
    Set-Link $picture 5
    $transparent = Add-LinkShape $slide 'TRANSPARENT TO 2' 2 210 290 220 70 0x3366CC 1
    $transparent.Line.Visible = 0

    $groupA = $slide.Shapes.AddShape(1, 470, 300, 100, 60)
    $groupA.Fill.ForeColor.RGB = 0x999999
    $groupB = $slide.Shapes.AddShape(9, 575, 300, 80, 60)
    $groupB.Fill.ForeColor.RGB = 0x3366CC
    $group = $slide.Shapes.Range(@($groupA.Name, $groupB.Name)).Group()
    Set-Link $group.GroupItems.Item(2) 4

    $rotated = Add-LinkShape $slide 'ROTATED TO 5' 5 480 285 210 65 0x9933CC
    $rotated.Rotation = 23
    Add-LinkShape $slide 'BELOW OVERLAP' 4 480 385 190 60 0x666666 | Out-Null
    Add-LinkShape $slide 'TOP OVERLAP TO 3' 3 525 405 190 60 0xCC6633 | Out-Null

    $second = $pres.Slides.Add(2, 12)
    $second.SlideShowTransition.Hidden = $true
    Add-Label $second 'Hidden direct target' | Out-Null
    Add-BackLink $second | Out-Null

    $third = $pres.Slides.Add(3, 12)
    Add-Label $third 'Action buttons and current-slide link' | Out-Null
    Add-BackLink $third | Out-Null
    $actions = @(
        @{ Name = 'FIRST'; Action = 3; Color = 0x6633CC },
        @{ Name = 'PREVIOUS'; Action = 2; Color = 0x3366CC },
        @{ Name = 'NEXT ACTION'; Action = 1; Color = 0xCC6633 },
        @{ Name = 'LAST'; Action = 4; Color = 0x9933CC },
        @{ Name = 'LAST VIEWED'; Action = 5; Color = 0x666666 }
    )
    for ($index = 0; $index -lt $actions.Count; $index += 1) {
        $action = $actions[$index]
        $button = $third.Shapes.AddShape(130 + $index, 35 + $index * 180, 110, 155, 75)
        $button.Fill.ForeColor.RGB = $action.Color
        $button.TextFrame.TextRange.Text = $action.Name
        $button.ActionSettings(1).Action = $action.Action
    }
    Add-LinkShape $third 'CURRENT SLIDE' 3 360 250 240 70 0x009999 | Out-Null

    $fourth = $pres.Slides.Add(4, 12)
    Add-Label $fourth 'Text and group target' | Out-Null
    Add-BackLink $fourth | Out-Null
    $fifth = $pres.Slides.Add(5, 12)
    Add-Label $fifth 'Image and rotation target' | Out-Null
    Add-BackLink $fifth | Out-Null
}

New-Deck (Join-Path $fixtures 'hyperlinks-animation.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    Add-Label $slide 'Hyperlink during animation' | Out-Null
    $animated = $slide.Shapes.AddShape(9, 80, 180, 240, 180)
    $animated.Fill.ForeColor.RGB = 0x3366CC
    $effect = $slide.TimeLine.MainSequence.AddEffect($animated, 10, 0, 1)
    $effect.Timing.Duration = 4
    Add-LinkShape $slide 'LINK DURING ANIMATION' 2 500 250 330 90 | Out-Null
    $second = $pres.Slides.Add(2, 12)
    Add-Label $second 'Animation hyperlink target' | Out-Null
    Add-BackLink $second | Out-Null
}

New-Deck (Join-Path $fixtures 'hyperlinks-external.pptx') {
    param($pres)
    $slide = $pres.Slides.Add(1, 12)
    Add-Label $slide 'External hyperlink security corpus' | Out-Null
    $web = Add-LinkShape $slide 'HTTPS EXAMPLE' 1 70 170 250 75
    $web.ActionSettings(1).Hyperlink.Address = 'https://example.com/presentator-hyperlink-fixture'
    $web.ActionSettings(1).Hyperlink.SubAddress = ''
    $file = Add-LinkShape $slide 'LOCAL FILE' 1 350 170 220 75 0x3366CC
    $file.ActionSettings(1).Hyperlink.Address = 'C:\presentator-do-not-open.txt'
    $file.ActionSettings(1).Hyperlink.SubAddress = ''
    $network = Add-LinkShape $slide 'NETWORK PATH' 1 600 170 250 75 0x9933CC
    $network.ActionSettings(1).Hyperlink.Address = '\\server\share\presentator-do-not-open.txt'
    $network.ActionSettings(1).Hyperlink.SubAddress = ''
    $script = Add-LinkShape $slide 'UNSUPPORTED URI' 1 350 290 280 75 0x666666
    $script.ActionSettings(1).Hyperlink.Address = 'javascript:alert(1)'
    $script.ActionSettings(1).Hyperlink.SubAddress = ''
    $second = $pres.Slides.Add(2, 12)
    Add-Label $second 'External links never change slides or broadcast' | Out-Null
}

$external = Join-Path $fixtures 'hyperlinks-external.pptx'
$invalid = Join-Path $fixtures 'hyperlinks-invalid-relationship.pptx'
Copy-Item -LiteralPath $external -Destination $invalid -Force
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::Open($invalid, [System.IO.Compression.ZipArchiveMode]::Update)
try {
    $entry = $archive.GetEntry('ppt/slides/slide1.xml')
    $reader = [System.IO.StreamReader]::new($entry.Open())
    $xml = $reader.ReadToEnd()
    $reader.Dispose()
    $xml = [regex]::Replace($xml, 'r:id="[^"]+"', 'r:id="rIdMissingHyperlink"', 1)
    $writer = [System.IO.StreamWriter]::new($entry.Open())
    $writer.Write($xml)
    $writer.Dispose()
} finally {
    $archive.Dispose()
}

Get-ChildItem -LiteralPath $fixtures -Filter 'hyperlinks-*.pptx' | ForEach-Object {
    [pscustomobject]@{
        Name = $_.Name
        Bytes = $_.Length
        Sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    }
} | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $fixtures 'hyperlinks-manifest.json') -Encoding UTF8
