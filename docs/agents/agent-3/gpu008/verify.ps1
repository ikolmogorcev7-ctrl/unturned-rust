[CmdletBinding()]
param(
    [string]$CacheRoot = 'D:\UnturnedRust\agents\agent-3\cache\gpu008',
    [switch]$ReferencesOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# Independent scalar calculations. No Unity source execution, renderer call,
# source download, texture payload, or original-game pixel oracle.
function Evaluate-Reference($c) {
    switch ($c.op) {
        'specular' {
            $rgb = if ($c.map) { $c.tex } else { $c.spec }
            $s = if ($c.albedoA) { $c.mainAlpha * $c.scale } elseif ($c.map) { $c.tex[3] * $c.scale } else { $c.gloss }
            return @($rgb[0], $rgb[1], $rgb[2], $s)
        }
        'metallic' {
            $m = if ($c.map) { $c.tex[0] } else { $c.metal }
            $s = if ($c.albedoA) { $c.mainAlpha * $c.scale } elseif ($c.map) { $c.tex[3] * $c.scale } else { $c.gloss }
            return @($m, $s)
        }
        'roughness' {
            $p = 1 - $c.smooth
            $r = $p * $p
            return @($p, $r, [Math]::Max(0.002, $r))
        }
        'normal' {
            $p = $c.packed
            $scale = if ($c.target -ge 30) { $c.scale } else { 1 }
            switch ($c.mode) {
                'rgb-no-dxt5nm' { return @((($p[0] * 2 - 1) * $scale), (($p[1] * 2 - 1) * $scale), ($p[2] * 2 - 1)) }
                'astc' {
                    $x = $p[3] * 2 - 1
                    $y = $p[1] * 2 - 1
                    $z = [Math]::Sqrt(1.0 - [Math]::Min(1.0, $x*$x + $y*$y))
                    return @(($x * $c.scale), ($y * $c.scale), $z)
                }
                'rg-or-ag' {
                    $x = ($p[0] * $p[3] * 2 - 1) * $scale
                    $y = ($p[1] * 2 - 1) * $scale
                    return @($x, $y, [Math]::Sqrt(1.0 - [Math]::Min(1.0, $x*$x + $y*$y)))
                }
                default { throw "Unknown normal branch: $($c.mode)" }
            }
        }
        'alpha' {
            $a = if ($c.albedoA) { $c.tintAlpha } else { $c.mainAlpha * $c.tintAlpha }
            return @($a, 1)
        }
        'occlusion' {
            if ($c.target -lt 30) { return @($c.green) }
            return @((1 - $c.strength) + $c.green * $c.strength)
        }
        'spec-energy' {
            $q = 1 - [Math]::Max($c.spec[0], [Math]::Max($c.spec[1], $c.spec[2]))
            return @($q, ($c.albedo[0] * $q), ($c.albedo[1] * $q), ($c.albedo[2] * $q))
        }
        'metal-energy' {
            $q = 0.96 * (1 - $c.metal)
            $s = @($c.albedo | ForEach-Object { 0.04 * (1 - $c.metal) + $_ * $c.metal })
            return @($q, $s[0], $s[1], $s[2], ($c.albedo[0]*$q), ($c.albedo[1]*$q), ($c.albedo[2]*$q))
        }
        'disney' {
            $edge = 0.5 + 2 * $c.lh * $c.lh * $c.perceptual
            $scatter = (1 + ($edge - 1) * [Math]::Pow(1 - $c.nl, 5)) * (1 + ($edge - 1) * [Math]::Pow(1 - $c.nv, 5))
            return @($scatter, ($scatter * $c.nl))
        }
        default { throw "Unknown reference operation: $($c.op)" }
    }
}

$fixturePath = Join-Path $PSScriptRoot 'references.json'
if ((Get-Item -LiteralPath $fixturePath).Length -gt 65536) { throw 'Reference byte budget exceeded' }
$fixtures = Get-Content -LiteralPath $fixturePath -Raw | ConvertFrom-Json
if ($fixtures.schema -ne 'gpu008-independent-numeric-references-v1' -or $fixtures.cases.Count -gt 64) { throw 'Invalid reference schema/budget' }
$maxError = 0.0
$ids = @{}
foreach ($case in $fixtures.cases) {
    if ($ids.ContainsKey($case.id)) { throw "Duplicate case $($case.id)" }
    $ids[$case.id] = $true
    $actual = @(Evaluate-Reference $case)
    if ($actual.Count -ne $case.expected.Count) { throw "Dimension mismatch: $($case.id)" }
    for ($i = 0; $i -lt $actual.Count; $i++) {
        $errorValue = [Math]::Abs([double]$actual[$i] - [double]$case.expected[$i])
        if ([double]::IsNaN($errorValue) -or [double]::IsInfinity($errorValue) -or $errorValue -gt $fixtures.tolerance) { throw "Numeric mismatch: $($case.id) component $i" }
        $maxError = [Math]::Max($maxError, $errorValue)
    }
}

$hashChecks = 0
if (!$ReferencesOnly) {
    $receipt = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'source-receipt.json') -Raw | ConvertFrom-Json
    $checks = @(
        @{path=(Join-Path $CacheRoot 'builtin_shaders-2022.3.62f3.zip'); bytes=$receipt.outer.bytes; sha256=$receipt.outer.sha256},
        @{path=(Join-Path $CacheRoot 'builtin_shaders-inner.zip'); bytes=$receipt.inner.bytes; sha256=$receipt.inner.sha256}
    )
    $sourceRoot = Join-Path $CacheRoot 'sources-2022.3.62f3'
    $prefix = [IO.Path]::GetFullPath($sourceRoot) + [IO.Path]::DirectorySeparatorChar
    foreach ($file in $receipt.files) {
        $path = [IO.Path]::GetFullPath((Join-Path $sourceRoot $file.path))
        if (!$path.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { throw 'Source path outside audit root' }
        $checks += @{path=$path; bytes=$file.bytes; sha256=$file.sha256}
    }
    foreach ($check in $checks) {
        if ((Get-Item -LiteralPath $check.path).Length -ne $check.bytes -or (Get-FileHash -LiteralPath $check.path -Algorithm SHA256).Hash -ne $check.sha256) { throw "Source bytes/hash mismatch: $($check.path)" }
        $hashChecks++
    }
}
[ordered]@{
    task='GPU-008'; numeric_cases=$ids.Count; max_absolute_error=$maxError;
    source_hash_checks=$hashChecks; references_only=[bool]$ReferencesOnly;
    gpu_executed=$false; original_golden_executed=$false
} | ConvertTo-Json
