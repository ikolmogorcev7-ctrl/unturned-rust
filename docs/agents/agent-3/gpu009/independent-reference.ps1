[CmdletBinding()]
param(
    [switch]$Generate,
    [switch]$SkipSourceHashes,
    [string]$SourceRoot = 'D:\UnturnedRust\agents\agent-3\cache\gpu008\sources-2022.3.62f3',
    [string]$FixturePath = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# Authored independent calculator; no Rust/WGSL is loaded or invoked.
# Formulas are adapted from the MIT Unity built-in sources pinned by GPU008.
# Copyright (c) 2016 Unity Technologies; full notice: ../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt.
# Decimal arithmetic and a decimal Newton square root deliberately differ from
# the Rust f64 implementation used as the future Vulkan comparison oracle.
$inv = [Globalization.CultureInfo]::InvariantCulture
function D($v) {
    if ($v -is [decimal]) { return $v }
    $number = [double]$v
    if ([double]::IsNaN($number) -or [double]::IsInfinity($number)) { throw 'Nonfinite input' }
    return [decimal]::Parse($number.ToString('R', $inv), [Globalization.NumberStyles]::Float, $inv)
}
function MaxD([decimal]$a, [decimal]$b) { if ($a -gt $b) { return $a }; return $b }
function AbsD([decimal]$a) { if ($a -lt 0) { return -$a }; return $a }
function SatD([decimal]$a) { if ($a -lt 0) { return [decimal]0 }; if ($a -gt 1) { return [decimal]1 }; return $a }
function Pow5D([decimal]$a) { return $a * $a * $a * $a * $a }
function DotD($a, $b) { return (D $a[0])*(D $b[0]) + (D $a[1])*(D $b[1]) + (D $a[2])*(D $b[2]) }
function SqrtD([decimal]$a) {
    if ($a -lt 0) { throw 'Negative square root' }
    if ($a -eq 0) { return [decimal]0 }
    [decimal]$x = MaxD $a 1
    for ($i = 0; $i -lt 100; $i++) {
        [decimal]$next = ($x + $a/$x)/2
        if ((AbsD ($next-$x)) -le [decimal]'0.000000000000000000000000001') { return $next }
        $x = $next
    }
    throw 'Decimal square root did not converge'
}
function ToVector($a) { return @([double]$a[0], [double]$a[1], [double]$a[2]) }
function NewInput($normal, $light, $view, $albedo, $specular, $smoothness, $lightRgb, $indirect) {
    return [ordered]@{
        normal=$normal; light_direction=$light; view_direction=$view;
        albedo=$albedo; specular=$specular; smoothness=$smoothness;
        light_rgb=$lightRgb; indirect_diffuse=$indirect
    }
}
function AssertInput($s) {
    foreach ($field in @('normal','light_direction','view_direction')) {
        if ($s[$field].Count -ne 3 -or (AbsD ((DotD $s[$field] $s[$field])-1)) -gt [decimal]'0.000000000001') { throw "Not a unit vector: $field" }
    }
    foreach ($field in @('albedo','specular','light_rgb','indirect_diffuse')) {
        if ($s[$field].Count -ne 3) { throw "Not RGB: $field" }
        $limit = if ($field -in @('albedo','specular')) { 1 } else { 16 }
        foreach ($value in $s[$field]) { $v=D $value; if ($v -lt 0 -or $v -gt $limit) { throw "Out of range: $field" } }
    }
    $smooth = D $s.smoothness
    if ($smooth -lt 0 -or $smooth -gt 1) { throw 'Smoothness outside [0,1]' }
}
function Calculate($s) {
    AssertInput $s
    $n = @($s.normal | ForEach-Object { D $_ })
    $l = @($s.light_direction | ForEach-Object { D $_ })
    $v = @($s.view_direction | ForEach-Object { D $_ })
    $sum = @(($l[0]+$v[0]), ($l[1]+$v[1]), ($l[2]+$v[2]))
    $halfDenominator = SqrtD (MaxD ([decimal]'0.001') (DotD $sum $sum))
    $h = @(($sum[0]/$halfDenominator), ($sum[1]/$halfDenominator), ($sum[2]/$halfDenominator))
    $nv = AbsD (DotD $n $v)
    $nl = SatD (DotD $n $l)
    $nh = SatD (DotD $n $h)
    $lh = SatD (DotD $l $h)
    $smooth = D $s.smoothness
    $perceptual = 1-$smooth
    $rough = MaxD ([decimal]'0.002') ($perceptual*$perceptual)
    $oneMinus = 1-(MaxD (D $s.specular[0]) (MaxD (D $s.specular[1]) (D $s.specular[2])))
    $diff = @($s.albedo | ForEach-Object { (D $_)*$oneMinus })

    # Algebraic factorization of the selected Disney/Smith/GGX/Schlick formulas.
    $fd90 = [decimal]'0.5' + 2*$lh*$lh*$perceptual
    $disney = (1+($fd90-1)*(Pow5D (1-$nl)))*(1+($fd90-1)*(Pow5D (1-$nv)))
    $diffuseTerm = $disney*$nl
    $lambdaSum = $nl*($nv*(1-$rough)+$rough) + $nv*($nl*(1-$rough)+$rough)
    $visibility = [decimal]'0.5'/($lambdaSum+[decimal]'0.00001')
    $a2 = $rough*$rough
    $denominator = ($nh*$a2-$nh)*$nh+1
    $distribution = [decimal]'0.31830988618'*$a2/($denominator*$denominator+[decimal]'0.0000001')
    $specTerm = MaxD 0 ($visibility*$distribution*[decimal]'3.14159265359'*$nl)
    if (@($s.specular | Where-Object { $_ -gt 0 }).Count -eq 0) { $specTerm = [decimal]0 }
    $fifth = Pow5D (1-$lh)
    $fresnel = @($s.specular | ForEach-Object { $f=D $_; $f+(1-$f)*$fifth })
    $directDiffuse = @(); $directSpecular = @(); $indirect = @(); $rgb = @()
    for ($k = 0; $k -lt 3; $k++) {
        $directDiffuse += $diff[$k]*(D $s.light_rgb[$k])*$diffuseTerm
        $directSpecular += $specTerm*(D $s.light_rgb[$k])*$fresnel[$k]
        $indirect += $diff[$k]*(D $s.indirect_diffuse[$k])
        $rgb += $directDiffuse[$k]+$directSpecular[$k]+$indirect[$k]
    }
    return [ordered]@{
        half_direction=(ToVector $h); one_minus_reflectivity=[double]$oneMinus;
        diffuse_color=(ToVector $diff); perceptual_roughness=[double]$perceptual;
        roughness=[double]$rough; nv=[double]$nv; nl=[double]$nl; nh=[double]$nh; lh=[double]$lh;
        disney_diffuse=[double]$disney; diffuse_term=[double]$diffuseTerm;
        visibility=[double]$visibility; distribution=[double]$distribution;
        fresnel=(ToVector $fresnel); specular_term=[double]$specTerm;
        direct_diffuse=(ToVector $directDiffuse); direct_specular=(ToVector $directSpecular);
        indirect=(ToVector $indirect); rgb=(ToVector $rgb); alpha=1
    }
}

# Unit inputs were authored analytically. Decimal constants describe the supplied
# f64 values; no oracle implementation is consulted to choose them.
$z = @(0,0,1); $x = @(1,0,0)
$oblique = @(0.8660254037844386,0,0.5)
$slant = @(0.5,0,0.8660254037844386)
$grazing = @(0.999999499999875,0,0.001)
$albedo = @(0.8,0.4,0.2); $dielectric = @(0.04,0.04,0.04)
$colored = @(0.1,0.2,0.3); $black = @(0,0,0); $white = @(1,1,1)
$ambient = @(0.1,0.1,0.1)
$catalog = @(
    @{id='front-dielectric'; input=(NewInput $z $z $z $albedo $dielectric 0.5 $white $ambient)},
    @{id='front-smoothness0'; input=(NewInput $z $z $z $albedo $colored 0 $white $ambient)},
    @{id='front-smoothness1-ggx-floor'; input=(NewInput $z $z $z $albedo $colored 1 $white $ambient)},
    @{id='front-specular0-gpu008'; input=(NewInput $z $z $z $albedo $black 0 $white $black)},
    @{id='oblique-specular0-gpu008'; input=(NewInput $z $oblique $oblique $albedo $black 0 $white $black)},
    @{id='oblique-specular0-smoothness1'; input=(NewInput $z $oblique $oblique $albedo $black 1 $white $ambient)},
    @{id='oblique-colored-specular'; input=(NewInput $z $slant $oblique $albedo $colored 0.5 @(1,0.5,0.25) @(0.02,0.03,0.04))},
    @{id='grazing-both'; input=(NewInput $z $grazing $grazing $albedo @(0.3,0.1,0.05) 0.7 @(1,0.5,0.25) @(0.02,0.03,0.04))},
    @{id='grazing-view-exact'; input=(NewInput $z $z $x $albedo $colored 1 $white $ambient)},
    @{id='grazing-light-exact'; input=(NewInput $z $x $z $albedo $colored 0.5 $white $ambient)},
    @{id='backlight'; input=(NewInput $z @(0,0,-1) $z $albedo $colored 0.5 $white $ambient)},
    @{id='negative-ndotv-abs'; input=(NewInput $z $z @(0.8660254037844386,0,-0.5) $albedo $colored 0.5 $white $ambient)},
    @{id='opposite-light-view-abs-nv'; input=(NewInput $z $z @(0,0,-1) $albedo $dielectric 0.5 $white $ambient)},
    @{id='opposite-tangent-light-view'; input=(NewInput $z $x @(-1,0,0) $albedo $colored 1 $white $ambient)},
    @{id='near-opposite-safe-half-clamp'; input=(NewInput $z $z @(0.01,0,-0.9999499987499375) $albedo $colored 0.3 $white $ambient)},
    @{id='no-direct-light'; input=(NewInput $z $slant $oblique $albedo $colored 0.7 $black $ambient)},
    @{id='no-indirect'; input=(NewInput $z $slant $oblique $albedo $colored 0.7 $white $black)},
    @{id='black-albedo-colored-specular'; input=(NewInput $z $slant $oblique $black $colored 0.7 $white $ambient)},
    @{id='specular-max-one-energy-zero'; input=(NewInput $z $slant $oblique $albedo @(1,0.2,0) 0.5 $white $ambient)},
    @{id='all-zero-terms'; input=(NewInput $z $z $z $black $black 0 $black $black)},
    @{id='bright-light-no-output-clamp'; input=(NewInput $z $z $z $white $dielectric 0.5 @(16,8,4) @(16,8,4))},
    @{id='indirect-only-no-output-clamp'; input=(NewInput $z $z $z $albedo $black 0 $black @(16,16,16))},
    @{id='rotated-basis-oblique'; input=(NewInput @(0,1,0) @(0,0.5,0.8660254037844386) @(0,0.5,0.8660254037844386) $albedo $black 0 $white $black)},
    @{id='normal-flipped-backlight'; input=(NewInput @(0,0,-1) $z $z $albedo $colored 0 $white $ambient)},
    @{id='roughness-near-floor-above'; input=(NewInput $z $z $z $albedo $colored 0.95 $white $ambient)},
    @{id='roughness-near-floor-below'; input=(NewInput $z $z $z $albedo $colored 0.96 $white $ambient)},
    @{id='small-negative-ndotl-clamp'; input=(NewInput $z @(1,0,-0.0000000000002) $z $albedo $colored 0.5 $white $ambient)},
    @{id='unit-roundoff-positive-dot-clamp'; input=(NewInput @(0,0,1.0000000000002) $z $z $albedo $colored 0.5 $white $ambient)}
)

$hashChecks = 0
if (!$SkipSourceHashes) {
    $receipt = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../gpu008/source-receipt.json') -Raw | ConvertFrom-Json
    foreach ($relative in @('CGIncludes/UnityStandardBRDF.cginc','CGIncludes/UnityStandardUtils.cginc','CGIncludes/UnityCG.cginc','CGIncludes/UnityStandardCore.cginc','CGIncludes/UnityStandardConfig.cginc')) {
        $expectedFile = @($receipt.files | Where-Object { $_.path -eq $relative })
        if ($expectedFile.Count -ne 1) { throw 'Missing source receipt file' }
        $file = Join-Path $SourceRoot $relative
        if ((Get-Item -LiteralPath $file).Length -ne $expectedFile[0].bytes -or (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $expectedFile[0].sha256) { throw "Source bytes/hash mismatch: $relative" }
        $hashChecks++
    }
}
$cases = @(foreach ($case in $catalog) { [ordered]@{id=$case.id; input=$case.input; expected=(Calculate $case.input)} })
$document = [ordered]@{
    schema='gpu009-brdf1-independent-v1'; task='GPU-009';
    method='Authored decimal28 PowerShell calculation; decimal Newton sqrt; no Rust code read or run';
    unity_version='2022.3.62f3'; source_receipt='../gpu008/source-receipt.json';
    source_branch='BRDF1, linear, SpecularSetup, target>=30, GGX1, approximate SmithJoint, non-Switch epsilon, default monochrome energy conservation, highlights on, abs NdotV, indirect specular0, opaque alpha1';
    absolute_tolerance=2e-10; relative_tolerance=2e-10; cases=$cases
}
if (!$FixturePath) { $FixturePath = Join-Path $PSScriptRoot 'fixtures.json' }
if ($Generate) {
    $json = $document | ConvertTo-Json -Depth 10
    # Compact only numeric arrays; JSON numbers and structure are unchanged.
    $json = [regex]::Replace($json, '\[\s*-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?(?:\s*,\s*-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?)*\s*\]', {
        param($match)
        return [regex]::Replace($match.Value, '\s+', '')
    })
    [IO.File]::WriteAllText($FixturePath, $json+"`n", [Text.UTF8Encoding]::new($false))
    [ordered]@{task='GPU-009'; generated_cases=$cases.Count; source_hash_checks=$hashChecks} | ConvertTo-Json
    exit 0
}

if ((Get-Item -LiteralPath $FixturePath).Length -gt 262144) { throw 'Fixture budget exceeded' }
$saved = Get-Content -LiteralPath $FixturePath -Raw | ConvertFrom-Json
if ($saved.schema -ne $document.schema -or $saved.cases.Count -ne $cases.Count) { throw 'Wrong fixture schema/count' }
if ($saved.absolute_tolerance -ne $document.absolute_tolerance -or $saved.relative_tolerance -ne $document.relative_tolerance) { throw 'Tolerance differs from reference contract' }
$maximumAbsoluteError=0.0; $maximumScaledError=0.0; $components=0
for ($caseIndex = 0; $caseIndex -lt $cases.Count; $caseIndex++) {
    $calculated = $cases[$caseIndex]; $recorded = $saved.cases[$caseIndex]
    if ($calculated.id -ne $recorded.id) { throw 'Fixture order/id mismatch' }
    $savedKeys = @($recorded.expected.PSObject.Properties | ForEach-Object { $_.Name } | Sort-Object)
    $calculatedKeys = @($calculated.expected.Keys | Sort-Object)
    if (($savedKeys -join ',') -cne ($calculatedKeys -join ',')) { throw 'Expected field keys mismatch' }
    $savedInputKeys = @($recorded.input.PSObject.Properties | ForEach-Object { $_.Name } | Sort-Object)
    $catalogInputKeys = @($calculated.input.Keys | Sort-Object)
    if (($savedInputKeys -join ',') -cne ($catalogInputKeys -join ',')) { throw 'Input field keys mismatch' }
    foreach ($inputKey in $calculated.input.Keys) {
        $catalogInputs = @($calculated.input[$inputKey]); $savedInputs = @($recorded.input.$inputKey)
        if ($catalogInputs.Count -ne $savedInputs.Count) { throw 'Input shape mismatch' }
        for ($component=0; $component -lt $catalogInputs.Count; $component++) {
            if ([double]$catalogInputs[$component] -ne [double]$savedInputs[$component]) { throw "Input catalog mismatch $($calculated.id)/$inputKey/$component" }
        }
    }
    foreach ($key in $calculated.expected.Keys) {
        $actualValues = @($calculated.expected[$key]); $expectedValues = @($recorded.expected.$key)
        if ($actualValues.Count -ne $expectedValues.Count) { throw "Shape mismatch $($calculated.id)/$key" }
        for ($component=0; $component -lt $actualValues.Count; $component++) {
            $a=[double]$actualValues[$component]; $b=[double]$expectedValues[$component]
            $errorValue=[Math]::Abs($a-$b)
            $scaled=$errorValue/([double]$saved.absolute_tolerance+[double]$saved.relative_tolerance*[Math]::Abs($b))
            if ([double]::IsNaN($scaled) -or [double]::IsInfinity($scaled) -or $scaled -gt 1) { throw "Fixture mismatch $($calculated.id)/$key/$component" }
            $maximumAbsoluteError=[Math]::Max($maximumAbsoluteError,$errorValue)
            $maximumScaledError=[Math]::Max($maximumScaledError,$scaled)
            $components++
        }
    }
}
[ordered]@{task='GPU-009'; verified_cases=$cases.Count; checked_trace_components=$components; maximum_absolute_error=$maximumAbsoluteError; maximum_scaled_error=$maximumScaledError; source_hash_checks=$hashChecks; gpu_executed=$false} | ConvertTo-Json
