# Package printable ASCII plus the letters used by this local item catalogue.
# Source stays in the SDK. No font files are needed from Steam at runtime.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Sdk,[Parameter(Mandatory)][string]$Destination,[string]$Catalog)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$ui = Join-Path $Sdk 'Assets/Resources/UI/Glazier_uGUI'
$source = [IO.File]::ReadAllText((Join-Path $ui 'LiberationSans.asset'))
$face = [IO.File]::ReadAllText((Join-Path $ui 'Font_Default.mat'))
$shadow = [IO.File]::ReadAllText((Join-Path $ui 'Font_Shadow.mat'))
function Read-FontNumber([string]$text,[string]$field) {
    $match = [regex]::Match($text,"(?m)^ +(?:- )?$([regex]::Escape($field)): ([-.0-9]+)\s*$")
    if (!$match.Success) { throw "Missing font field $field" }
    [double]::Parse($match.Groups[1].Value,[Globalization.CultureInfo]::InvariantCulture)
}
$width = [int](Read-FontNumber $source m_AtlasWidth)
$height = [int](Read-FontNumber $source m_AtlasHeight)
$gradient = Read-FontNumber $face _GradientScale
$padding = 10
if ($width -ne 2048 -or $height -ne 2048 -or (Read-FontNumber $source m_TextureFormat) -ne 1 -or
    $gradient -ne (Read-FontNumber $source m_AtlasPadding) + 1 -or $gradient -le $padding) { throw 'Unsupported SDF atlas' }
$hex = [regex]::Match($source,'_typelessdata: ([a-fA-F0-9]+)').Groups[1].Value
if ($hex.Length -ne $width*$height*2) { throw 'Truncated SDF atlas' }
$bytes = [Convert]::FromHexString($hex)
$definitions = @{}
foreach ($part in [regex]::Matches($source,'(?m)^  - m_Index: (\d+)\r?\n((?:    .*\r?\n)+)')) {
    $definitions.Add($part.Groups[1].Value,$part.Groups[2].Value)
}
$requested = [Collections.Generic.HashSet[int]]::new()
foreach ($code in 32..126) { [void]$requested.Add($code) }
if ($Catalog) {
    $items = (Get-Content -LiteralPath $Catalog -Raw -Encoding utf8 | ConvertFrom-Json).catalog
    foreach ($entry in $items) {
        foreach ($letter in $entry.name.ToCharArray()) {
            if (!$requested.Contains([int]$letter) -and ![char]::IsLetterOrDigit($letter)) {
                throw "Unsupported item glyph $([int]$letter)"
            }
            [void]$requested.Add([int]$letter)
        }
    }
}
if ($requested.Count -gt 256) { throw 'Too many glyphs in local catalogue' }
$letters = foreach ($pair in [regex]::Matches($source,'m_Unicode: (\d+)\s+m_GlyphIndex: (\d+)')) {
    $cp = [int]$pair.Groups[1].Value
    if (!$requested.Remove($cp)) { continue }
    $def = $definitions[$pair.Groups[2].Value]
    $rect = ($def -split 'm_GlyphRect:')[1]
    [pscustomobject]@{
        code=$cp; advance=(Read-FontNumber $def m_HorizontalAdvance)
        bearing=@((Read-FontNumber $def m_HorizontalBearingX),(Read-FontNumber $def m_HorizontalBearingY))
        x=[int](Read-FontNumber $rect m_X); y=[int](Read-FontNumber $rect m_Y)
        w=[int](Read-FontNumber $rect m_Width); h=[int](Read-FontNumber $rect m_Height)
    }
}
if ($requested.Count -ne 0) { throw 'Missing required glyphs in source atlas' }
$side = 512
$packed = [byte[]]::new($side*$side*2)
$x = 0
$y = 0
$row = 0
$glyphs = foreach ($g in ($letters | Sort-Object -Property @{Expression='h';Descending=$true},code)) {
    $tile = @(0,0,0,0)
    if ($g.code -ne 32) {
        $sx = $g.x-$padding
        $sy = $g.y-$padding
        $w = $g.w+2*$padding
        $h = $g.h+2*$padding
        if ($x+$w -gt $side) { $x=0; $y+=$row; $row=0 }
        if ($sx -lt 0 -or $sy -lt 0 -or $sx+$w -gt $width -or $sy+$h -gt $height -or
            $w -gt $side -or $y+$h -gt 2*$side) { throw 'Font tile out of bounds' }
        for ($i=0; $i -lt $h; ++$i) {
            [Array]::Copy($bytes,($sy+$h-1-$i)*$width+$sx,$packed,($y+$i)*$side+$x,$w)
        }
        $tile = @($x,$y,$w,$h)
        $x += $w
        $row = [Math]::Max($row,$h)
    }
    [ordered]@{code=$g.code;advance=$g.advance;bearing=$g.bearing;region=$tile}
}
$map = Join-Path $Destination 'glyphs.r8'
$meta = Join-Path $Destination 'glyphs.json'
if ((Test-Path -LiteralPath $map) -or (Test-Path -LiteralPath $meta)) { throw 'Font output must be new' }
[IO.File]::WriteAllBytes($map,$packed)
$profile = [ordered]@{
    schema=1
    sha256=(Get-FileHash -LiteralPath $map).Hash.ToLowerInvariant()
    point_size=(Read-FontNumber $source m_PointSize)
    ascent=(Read-FontNumber $source m_AscentLine)
    descent=(Read-FontNumber $source m_DescentLine)
    spacing=(Read-FontNumber $source normalSpacingOffset)
    padding=$padding
    gradient=$gradient
    shadow_offset=-(Read-FontNumber $shadow _UnderlayOffsetY)
    shadow_dilate=(Read-FontNumber $shadow _UnderlayDilate)
    shadow_ratio=(Read-FontNumber $shadow _ScaleRatioC)
    glyphs=$glyphs
}
[IO.File]::WriteAllText($meta,(ConvertTo-Json -InputObject $profile -Depth 6 -Compress),[Text.UTF8Encoding]::new($false))
(Get-FileHash -LiteralPath $meta).Hash.ToLowerInvariant()
