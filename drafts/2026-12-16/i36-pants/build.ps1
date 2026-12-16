# Rebuild the alternate cloth material in this directory only. Requires PowerShell 7.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$player = 'D:\UnturnedRust\releases\gestures-4f511354\player'
$out = $PSScriptRoot
function Get-Digest([byte[]]$bytes) {
    return [Convert]::ToHexString([System.Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
}
function Read-UInt32([byte[]]$data, [int]$index) {
    return [BitConverter]::ToUInt32($data, $index)
}
function New-Output([string]$name, [byte[]]$bytes) {
    $stream = [IO.File]::Open((Join-Path $out $name), 'CreateNew', 'Write', 'None')
    try { $stream.Write($bytes, 0, $bytes.Length) } finally { $stream.Dispose() }
}
$surface = [IO.File]::ReadAllBytes("$player\colour.rgba")
$descriptor = [IO.File]::ReadAllText("$player\preview.json")
$inputKeys = $descriptor | ConvertFrom-Json
$oldSurface = Get-Digest $surface
if (-not [BitConverter]::IsLittleEndian -or $oldSurface -ne 'd0d5584e6224ff183ccfdc4eba50ed63d898401ea7a00f2c5e8daf005527f717' -or
    $oldSurface -ne $inputKeys.colour_sha256 -or $surface.Length -ne 131236 -or
    [Text.Encoding]::ASCII.GetString($surface, 0, 8) -ne 'SURFRG01' -or (Read-UInt32 $surface 72) -ne 2) { throw 'Unexpected source surface' }
$uv = [IO.File]::ReadAllBytes("$player\mesh.uv")
$pos = [IO.File]::ReadAllBytes("$player\positions.bin")
if ((Get-Digest $uv) -ne [Convert]::ToHexString($surface[40..71]) -or [Convert]::ToHexString($surface[8..39]) -ne $inputKeys.generation -or
    (Get-Digest $pos) -ne '47cc9e9706b24d287c67e8200ead7772c19869022c486589b66fde3d632a68c2') {throw 'Wrong source geometry or UV'}
# The offsets are limited to the exact two files pinned above. No general-purpose mesh decoder.
$coverage = @()
foreach ($mesh in 0,1) {
    $u0 = @(52,3772)[$mesh]
    $p0 = @(7562,27718)[$mesh]
    $t0 = @(20571,36007)[$mesh]
    $count = @(464,188)[$mesh]
    $triangles = @(488,122)[$mesh]
    $tiles = [int[]]::new($count)
    for ($vertex = 0; $vertex -lt $count; $vertex++) {
        $x = 128 * [BitConverter]::ToSingle($uv, $u0 + 8*$vertex)
        $y = 128 * [BitConverter]::ToSingle($uv, $u0 + 8*$vertex + 4)
        $py = [BitConverter]::ToSingle($pos, $p0 + 12*$vertex + 4)
        $pz = [BitConverter]::ToSingle($pos, $p0 + 12*$vertex + 8)
        $tiles[$vertex] = -1
        if ($y -ge 32 -and $y -lt 64) {
            $tiles[$vertex] = [Math]::Floor($x/16)
            if ($tiles[$vertex] -in 2,3 -and [Math]::Abs($pz + 0.178915) -gt 0.00001) { throw 'Back face' }
            if ($py -lt 0 -or $py -gt 0.752) { throw 'Not leg' }
        } elseif ($x -ge 32 -and $x -lt 48 -and $y -ge 96) {
            $tiles[$vertex] = 8
            if ([Math]::Abs($py - 0.002637) -gt 0.00001) { throw 'Not sole' }
        }
    }
    $bins = [int[]]::new(10)
    for ($triangle=0; $triangle -lt $triangles; $triangle++) {
        $start = $t0 + 12*$triangle
        $ids = 0,4,8 | ForEach-Object { $tiles[(Read-UInt32 $pos ($start+$_))] }
        if ($ids[0] -ne $ids[1] -or $ids[0] -ne $ids[2]) { throw 'Spanning UV island' }
        $bins[$ids[0]+1]++
    }
    if ($bins[0] -ne @(344,86)[$mesh] -or ($bins[1..9] | Where-Object {$_ -ne @(16,4)[$mesh]})) { throw 'Triangle counts' }
    $coverage += [ordered]@{mesh=$mesh; unchanged_triangles=$bins[0]; leg_side_triangles=$bins[1..8]; sole_triangles=$bins[9]}
}
$before = [byte[]]$surface[120..65655]
$rgba = $before.Clone()
$oldRaw = Get-Digest $before
$dimensions = [byte[]]$surface[80..87]
$oldImage = Get-Digest ($dimensions + $before)
foreach ($mesh in 0,1) {
    $base = 76+65580*$mesh
    if ((Read-UInt32 $surface $base) -ne $mesh -or (Read-UInt32 $surface ($base+4)) -ne 128 -or (Read-UInt32 $surface ($base+8)) -ne 128 -or
        [Convert]::ToHexString($surface[($base+12)..($base+43)]) -ne $oldImage -or $inputKeys.image_sha256 -ne $oldImage -or
        (Get-Digest $surface[($base+44)..($base+65579)]) -ne $oldRaw) { throw 'Mismatched surface records' }
}
# Original warm charcoal palette. Each 16-pixel strip is a side of one leg.
# Uniform outermost columns avoid artificial dark lines at UV boundaries.
$cloth = [byte[]](43,37,33,255)
$waist = [byte[]](37,32,28,255)
$pocketOpening = [byte[]](31,27,24,255)
$pocketEdge = [byte[]](35,30,27,255)
$pocketFill = [byte[]](45,39,35,255)
$shoe = [byte[]](32,29,26,255)
$sole = [byte[]](40,36,32,255)
foreach ($y in 32..63) {
    foreach ($x in 0..127) {
        $pixel = $cloth
        if ($y -eq 32) { $pixel = $waist }
        elseif ($y -eq 63) { $pixel = $sole }
        elseif ($y -ge 60) { $pixel = $shoe }
        elseif ($x -ge 32 -and $x -lt 64 -and $y -ge 35 -and $y -le 41) {
            # Back pockets, 10 x 7 at full resolution, lower corners cut by one pixel.
            $u = $x % 16
            if ($u -ge 3 -and $u -le 12) {
                if ($y -eq 35) { $pixel = $pocketOpening }
                elseif ($y -eq 41) {
                    if ($u -ge 4 -and $u -le 11) { $pixel = $pocketEdge }
                } elseif ($u -in 3,12 -or ($y -eq 40 -and $u -in 4,11)) { $pixel = $pocketEdge }
                else { $pixel = $pocketFill }
            }
        }
        $pixel.CopyTo($rgba, 4*(128*$y+$x))
    }
}
foreach ($y in 96..127) {
    foreach ($x in 32..47) { $sole.CopyTo($rgba, 4*(128*$y+$x)) }
}
$changed = 0
foreach ($y in 0..127) {
    foreach ($x in 0..127) {
        $at = 4*(128*$y+$x)
        if ($rgba[$at+3] -ne $before[$at+3]) { throw 'Alpha changed' }
        $allowed = ($y -ge 32 -and $y -lt 64) -or ($x -ge 32 -and $x -lt 48 -and $y -ge 96)
        if ((Read-UInt32 $rgba $at) -ne (Read-UInt32 $before $at)) {
            if (!$allowed) { throw 'Outside clothing regions' }
            $changed++
        }
        if ($y -ge 32 -and $y -lt 64 -and ($x%16) -in 0,15 -and
            (Read-UInt32 $rgba $at) -ne (Read-UInt32 $rgba (4*128*$y))) { throw 'Vertical border mismatch' }
    }
}
if ($changed -ne 4608) { throw 'Unexpected pixel count' }
$image = Get-Digest ($dimensions + $rgba)
foreach ($base in 76,65656) {
    [Convert]::FromHexString($image).CopyTo($surface,$base+12)
    $rgba.CopyTo($surface,$base+44)
}
$key = Get-Digest $surface
$preview = $descriptor.Replace($oldImage,$image).Replace($oldSurface,$key)
if ($preview.Replace($image,$oldImage).Replace($key,$oldSurface) -cne $descriptor) { throw 'Preview' }
$previewBytes = [Text.Encoding]::UTF8.GetBytes($preview)
$summary = [ordered]@{
    source_colour=$oldSurface; source_image=$oldImage
    colour_sha256=$key; image_sha256=$image; atlas_sha256=(Get-Digest $rgba); preview_sha256=(Get-Digest $previewBytes)
    changed_pixels_per_image=$changed; unchanged_pixels_per_image=(16384-$changed)
    alpha_unchanged=$true; identical_vertical_boundaries=$true; geometry=$coverage
}
New-Output 'atlas.raw' $rgba
New-Output 'colour.rgba' $surface
New-Output 'preview.json' $previewBytes
New-Output 'checks.json' ([Text.Encoding]::UTF8.GetBytes(($summary | ConvertTo-Json -Depth 6)))
$summary | ConvertTo-Json -Depth 6
