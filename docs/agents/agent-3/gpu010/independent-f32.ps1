[CmdletBinding()]
param(
    [string]$OutputPath = '',
    [string]$SourceRoot = 'D:\UnturnedRust\agents\agent-3\cache\gpu008\sources-2022.3.62f3'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# Authored CPU-only preflight, not GPU expected readback and not shader execution.
# Formulas follow pinned Unity 2022.3.62f3, Copyright (c) 2016 Unity Technologies.
# Full MIT notice: ../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt.
# Original GPU009 expected remains the mathematical comparison target.
$inv = [Globalization.CultureInfo]::InvariantCulture
function F($x) { return [single]$x }
function A($a,$b) { return [single]([double]$a+[double]$b) }
function S($a,$b) { return [single]([double]$a-[double]$b) }
function M($a,$b) { return [single]([double]$a*[double]$b) }
function Q($a,$b) { return [single]([double]$a/[double]$b) }
function MA($a,$b,$c) {
    if ($script:contract) { return [MathF]::FusedMultiplyAdd([single]$a,[single]$b,[single]$c) }
    return A (M $a $b) $c
}
function SatF($x) { return [single][Math]::Clamp([double]$x,0.0,1.0) }
function P5F($x) { return M (M (M (M $x $x) $x) $x) $x }
function DotF($a,$b) {
    if ($script:contract) { return MA $a[2] $b[2] (MA $a[1] $b[1] (M $a[0] $b[0])) }
    return A (A (M $a[0] $b[0]) (M $a[1] $b[1])) (M $a[2] $b[2])
}
function CalcF($s) {
    $n=$s.normal; $l=$s.light_direction; $v=$s.view_direction
    $sum=@((A $l[0] $v[0]),(A $l[1] $v[1]),(A $l[2] $v[2]))
    $dp=[single][Math]::Max([double](F .001),[double](DotF $sum $sum))
    [single]$reciprocal=1.0/[Math]::Sqrt([double]$dp)
    # +/-2 representable steps are sensitivity samples, NOT a normative Vulkan bound.
    $bits=[BitConverter]::SingleToInt32Bits($reciprocal)+$script:rsqrtShift
    $reciprocal=[BitConverter]::Int32BitsToSingle($bits)
    $h=@((M $sum[0] $reciprocal),(M $sum[1] $reciprocal),(M $sum[2] $reciprocal))
    $nv=[single][Math]::Abs([double](DotF $n $v))
    $nl=SatF (DotF $n $l); $nh=SatF (DotF $n $h); $lh=SatF (DotF $l $h)
    $p=S 1 $s.smoothness
    $rough=[single][Math]::Max([double](F .002),[double](M $p $p))
    $strength=[Math]::Max([double]$s.specular[0],[Math]::Max([double]$s.specular[1],[double]$s.specular[2]))
    $oneMinus=S 1 $strength
    $diff=@($s.albedo | ForEach-Object { M $_ $oneMinus })
    $fd90=MA (M (M 2 $lh) $lh) $p .5
    $disney=M (MA (S $fd90 1) (P5F (S 1 $nl)) 1) (MA (S $fd90 1) (P5F (S 1 $nv)) 1)
    $diffTerm=M $disney $nl
    $lambdaV=M $nl (MA $nv (S 1 $rough) $rough)
    $lambdaL=M $nv (MA $nl (S 1 $rough) $rough)
    $visibility=Q .5 (A (A $lambdaV $lambdaL) (F .00001))
    $a2=M $rough $rough
    $d=MA (MA $nh $a2 (-$nh)) $nh 1
    $distribution=Q (M (F .31830988618) $a2) (MA $d $d (F .0000001))
    $specTerm=[single][Math]::Max(0.0,[double](M (M (M $visibility $distribution) (F 3.14159265359)) $nl))
    if (@($s.specular | Where-Object { $_ -ne 0 }).Count -eq 0) { $specTerm=[single]0 }
    $fifth=P5F (S 1 $lh)
    $fresnel=@($s.specular | ForEach-Object { MA (S 1 $_) $fifth $_ })
    $dd=@();$ds=@();$indirect=@();$rgb=@()
    for($i=0;$i -lt 3;$i++) {
        $dd+=M (M $diff[$i] $s.light_rgb[$i]) $diffTerm
        $ds+=M (M $specTerm $s.light_rgb[$i]) $fresnel[$i]
        $indirect+=M $diff[$i] $s.indirect_diffuse[$i]
        $rgb+=MA $diff[$i] (MA $s.light_rgb[$i] $diffTerm $s.indirect_diffuse[$i]) $ds[$i]
    }
    return @($h[0],$h[1],$h[2],$oneMinus,$diff[0],$diff[1],$diff[2],$p,$rough,$nv,$nl,$nh,$lh,$disney,$diffTerm,$visibility,$distribution,$fresnel[0],$fresnel[1],$fresnel[2],$specTerm,$dd[0],$dd[1],$dd[2],$ds[0],$ds[1],$ds[2],$indirect[0],$indirect[1],$indirect[2],$rgb[0],$rgb[1],$rgb[2],1)
}
function D($x) {
    if($x -is [decimal]){return $x}
    return [decimal]::Parse(([double]$x).ToString('R',$inv),[Globalization.NumberStyles]::Float,$inv)
}
function AbsD([decimal]$x) { if($x -lt 0){return -$x};return $x }
function DotD($a,$b) { return (D $a[0])*(D $b[0])+(D $a[1])*(D $b[1])+(D $a[2])*(D $b[2]) }
function MaxD([decimal]$a,[decimal]$b) { if($a -gt $b){return $a};return $b }
function SatD([decimal]$x) { if($x -lt 0){return [decimal]0};if($x -gt 1){return [decimal]1};return $x }
function P5D([decimal]$x) { return $x*$x*$x*$x*$x }
function SqrtD([decimal]$x) {
    if($x -eq 0){return [decimal]0}
    [decimal]$r=MaxD $x 1
    for($i=0;$i -lt 100;$i++) {
        [decimal]$next=($r+$x/$r)/2
        if((AbsD ($next-$r)) -le [decimal]'0.000000000000000000000000001'){return $next}
        $r=$next
    }
    throw 'Decimal sqrt convergence failure'
}
function CalcD($s) {
    # Deliberately no renormalization/unit validator after root ABI quantization.
    $n=$s.normal;$l=$s.light_direction;$v=$s.view_direction
    $sum=@(((D $l[0])+(D $v[0])),((D $l[1])+(D $v[1])),((D $l[2])+(D $v[2])))
    $den=SqrtD (MaxD ([decimal]'.001') (DotD $sum $sum))
    $h=@(($sum[0]/$den),($sum[1]/$den),($sum[2]/$den))
    $nv=AbsD (DotD $n $v);$nl=SatD (DotD $n $l);$nh=SatD (DotD $n $h);$lh=SatD (DotD $l $h)
    $p=1-(D $s.smoothness);$rough=MaxD ([decimal]'.002') ($p*$p)
    $q=1-(MaxD (D $s.specular[0]) (MaxD (D $s.specular[1]) (D $s.specular[2])))
    $diff=@($s.albedo | ForEach-Object {(D $_)*$q})
    $edge=[decimal]'.5'+2*$lh*$lh*$p
    $disney=(1+($edge-1)*(P5D (1-$nl)))*(1+($edge-1)*(P5D (1-$nv)))
    $dt=$disney*$nl
    $vis=[decimal]'.5'/($nl*($nv*(1-$rough)+$rough)+$nv*($nl*(1-$rough)+$rough)+[decimal]'.00001')
    $a2=$rough*$rough;$d=($nh*$a2-$nh)*$nh+1
    $dist=[decimal]'.31830988618'*$a2/($d*$d+[decimal]'.0000001')
    $st=MaxD 0 ($vis*$dist*[decimal]'3.14159265359'*$nl)
    if(@($s.specular | Where-Object {$_ -ne 0}).Count -eq 0){$st=[decimal]0}
    $fifth=P5D (1-$lh)
    $fres=@($s.specular | ForEach-Object {$c=D $_;$c+(1-$c)*$fifth})
    $dd=@();$ds=@();$indirect=@();$rgb=@()
    for($i=0;$i -lt 3;$i++) {
        $dd+=$diff[$i]*(D $s.light_rgb[$i])*$dt
        $ds+=$st*(D $s.light_rgb[$i])*$fres[$i]
        $indirect+=$diff[$i]*(D $s.indirect_diffuse[$i])
        $rgb+=$dd[$i]+$ds[$i]+$indirect[$i]
    }
    return @($h[0],$h[1],$h[2],$q,$diff[0],$diff[1],$diff[2],$p,$rough,$nv,$nl,$nh,$lh,$disney,$dt,$vis,$dist,$fres[0],$fres[1],$fres[2],$st,$dd[0],$dd[1],$dd[2],$ds[0],$ds[1],$ds[2],$indirect[0],$indirect[1],$indirect[2],$rgb[0],$rgb[1],$rgb[2],1)
}
$names=@('half_direction.x','half_direction.y','half_direction.z','one_minus_reflectivity','diffuse_color.x','diffuse_color.y','diffuse_color.z','perceptual_roughness','roughness','nv','nl','nh','lh','disney_diffuse','diffuse_term','visibility','distribution','fresnel.x','fresnel.y','fresnel.z','specular_term','direct_diffuse.x','direct_diffuse.y','direct_diffuse.z','direct_specular.x','direct_specular.y','direct_specular.z','indirect.x','indirect.y','indirect.z','rgb.x','rgb.y','rgb.z','alpha')
$fields=@('half_direction','one_minus_reflectivity','diffuse_color','perceptual_roughness','roughness','nv','nl','nh','lh','disney_diffuse','diffuse_term','visibility','distribution','fresnel','specular_term','direct_diffuse','direct_specular','indirect','rgb','alpha')
$inputs=@('normal','light_direction','view_direction','albedo','specular','light_rgb','indirect_diffuse')
$fixturePath=Join-Path $PSScriptRoot '../gpu009/fixtures.json'
if((Get-Item -LiteralPath $fixturePath).Length -gt 262144){throw 'Fixture byte budget exceeded'}
$canonicalFixture=([IO.File]::ReadAllText($fixturePath)).Replace("`r`n","`n")
$fixtureSha=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($canonicalFixture))).ToLowerInvariant()
if($fixtureSha -ne 'b07a0babf2c81b6eae43a9f974da7aa454f270e76a6fb4c86cdaf042a801cb87'){throw 'Wrong pinned independent fixture hash'}
$pack=Get-Content -LiteralPath $fixturePath -Raw | ConvertFrom-Json
if($pack.schema -ne 'gpu009-brdf1-independent-v1' -or $pack.cases.Count -ne 28){throw 'Wrong fixed fixture inventory'}
$receipt=Get-Content -LiteralPath (Join-Path $PSScriptRoot '../gpu008/source-receipt.json') -Raw | ConvertFrom-Json
$sourceHashes=@()
foreach($relative in @('CGIncludes/UnityStandardBRDF.cginc','CGIncludes/UnityStandardUtils.cginc','CGIncludes/UnityCG.cginc','CGIncludes/UnityStandardCore.cginc','CGIncludes/UnityStandardConfig.cginc')) {
    $r=@($receipt.files | Where-Object {$_.path -eq $relative})[0]
    $file=Join-Path $SourceRoot $relative
    if((Get-Item -LiteralPath $file).Length -ne $r.bytes -or (Get-FileHash -LiteralPath $file).Hash -ne $r.sha256){throw "Source mismatch $relative"}
    $sourceHashes+=@{path=$relative;sha256=$r.sha256}
}
$absolute=2e-5;$relativeTolerance=3e-4
$maxQuant=0.0;$maxArithmetic=0.0;$maxCombined=0.0;$maxFraction=0.0;$maxSpan=0.0
$maxOriginalDecimal=0.0
$maxFmaSpan=0.0;$fmaWorst='';$maxDnhBound=0.0;$maxDdBound=0.0
$quantWorst='';$arithmeticWorst='';$combinedWorst='';$fractionWorst='';$spanWorst=''
$cases=@()
foreach($case in $pack.cases) {
    $s=[ordered]@{}
    foreach($field in $inputs){$s[$field]=@($case.input.$field | ForEach-Object {[single]$_})}
    $s.smoothness=[single]$case.input.smoothness
    $wire=@()
    foreach($field in $inputs) {
        $wire+=@($s[$field] | ForEach-Object { '0x{0:x8}' -f [BitConverter]::SingleToInt32Bits($_) })
        $wire+=if($field -eq 'specular'){'0x{0:x8}' -f [BitConverter]::SingleToInt32Bits($s.smoothness)}else{'0x00000000'}
    }
    $expected=@(foreach($field in $fields){@($case.expected.$field) | ForEach-Object {[double]$_}})
    $original=@{}
    foreach($field in $inputs){$original[$field]=$case.input.$field};$original.smoothness=$case.input.smoothness
    $originalDecimal=@(CalcD $original | ForEach-Object {[double]$_})
    for($i=0;$i -lt 34;$i++){
        $e=[Math]::Abs($originalDecimal[$i]-$expected[$i])
        if($e -gt 2e-10+2e-10*[Math]::Abs($expected[$i])){throw "Original independent Decimal mismatch $($case.id)/$($names[$i])"}
        $maxOriginalDecimal=[Math]::Max($maxOriginalDecimal,$e)
    }
    $qd=@(CalcD $s | ForEach-Object {[double]$_})
    if($qd.Count -ne 34 -or $expected.Count -ne 34 -or $wire.Count -ne 28){throw 'Preflight shape mismatch'}
    $models=@()
    foreach($fused in @($false,$true)) {
        foreach($shift in @(-2,0,2)) {
            $script:contract=$fused;$script:rsqrtShift=$shift
            $values=@(CalcF $s | ForEach-Object {[double]$_})
            $models+=@{name="fma=$fused/rsqrtUlpShift=$shift";values=$values}
        }
    }
    $min=@();$max=@()
    for($i=0;$i -lt 34;$i++) {
        $loc="$($case.id)/$($names[$i])"
        $qe=[Math]::Abs($qd[$i]-$expected[$i])
        if($qe -gt $maxQuant){$maxQuant=$qe;$quantWorst=$loc}
        $lo=[double]::PositiveInfinity;$hi=[double]::NegativeInfinity
        foreach($model in $models) {
            $a=$model.values[$i]
            if(![double]::IsFinite($a)){throw "Nonfinite CPU model $loc"}
            $ae=[Math]::Abs($a-$qd[$i]);$ce=[Math]::Abs($a-$expected[$i])
            $fraction=$ce/($absolute+$relativeTolerance*[Math]::Abs($expected[$i]))
            if($ae -gt $maxArithmetic){$maxArithmetic=$ae;$arithmeticWorst="$loc/$($model.name)"}
            if($ce -gt $maxCombined){$maxCombined=$ce;$combinedWorst="$loc/$($model.name)"}
            if($fraction -gt $maxFraction){$maxFraction=$fraction;$fractionWorst="$loc/$($model.name)"}
            $lo=[Math]::Min($lo,$a);$hi=[Math]::Max($hi,$a)
        }
        $span=$hi-$lo
        if($span -gt $maxSpan){$maxSpan=$span;$spanWorst=$loc}
        $min+=$lo;$max+=$hi
    }
    $nominal=@($models | Where-Object {$_.name -eq 'fma=False/rsqrtUlpShift=0'})[0].values
    $fusedZero=@($models | Where-Object {$_.name -eq 'fma=True/rsqrtUlpShift=0'})[0].values
    for($i=0;$i -lt 34;$i++){
        $e=[Math]::Abs($nominal[$i]-$fusedZero[$i])
        if($e -gt $maxFmaSpan){$maxFmaSpan=$e;$fmaWorst="$($case.id)/$($names[$i])"}
    }
    # First-order conditioning diagnostics for fixed cases, not a formal interval proof.
    $u=[Math]::Pow(2.0,-24);$nh=$qd[11];$a2=$qd[8]*$qd[8];$den=($nh*$a2-$nh)*$nh+1
    $fromNh=[Math]::Abs(4*$nh*($a2-1)*$den/($den*$den+1e-7))*8*$u
    $fromD=[Math]::Abs(2*$den/($den*$den+1e-7))*4*$u
    $maxDnhBound=[Math]::Max($maxDnhBound,$fromNh);$maxDdBound=[Math]::Max($maxDdBound,$fromD)
    $cases+=@{id=$case.id;quantized_input_bits=$wire;independent_quantized_f64=$qd;nominal_f32=$nominal;fma_f32=$fusedZero;model_min=$min;model_max=$max}
}
$result=[ordered]@{
    schema='gpu010-independent-f32-preflight-v1';task='GPU-010';date='2026-12-11';
    source_version='2022.3.62f3';source_hashes=$sourceHashes;
    source_fixture_sha256_utf8_lf=$fixtureSha;
    method='Authored CPU Decimal28 + explicit single rounding + MathF FMA; no Rust/WGSL/GPU loaded or executed';
    assumptions='Six sensitivity models: separate/FMA-contract operations crossed with rsqrt rounded result shifts -2/0/+2 ULP. Samples are not a formal bound on all Vulkan implementations.';
    criterion=@{absolute=$absolute;relative=$relativeTolerance;formula='abs(actual-independent_f64)<=absolute+relative*abs(independent_f64)';scope='Fixed28cases/34activefields; structural finite/padding/guard checks remain separate exact criteria'};
    case_count=28;active_component_count=952;model_count=6;
    errors=@{original_decimal_vs_fixture_max_absolute=$maxOriginalDecimal;input_quantization_max_absolute=$maxQuant;input_quantization_worst=$quantWorst;f32_arithmetic_max_absolute=$maxArithmetic;f32_arithmetic_worst=$arithmeticWorst;combined_max_absolute=$maxCombined;combined_worst=$combinedWorst;combined_max_criterion_fraction=$maxFraction;criterion_fraction_worst=$fractionWorst;model_span_max_absolute=$maxSpan;model_span_worst=$spanWorst;fma_only_span_max_absolute=$maxFmaSpan;fma_only_span_worst=$fmaWorst};
    conditioning=@{unit_roundoff=$u;assumed_absolute_nh_error_ulps_at_one=8;assumed_absolute_d_arithmetic_error_ulps_at_one=4;max_first_order_relative_D_from_nh=$maxDnhBound;max_first_order_relative_D_from_d_arithmetic=$maxDdBound;warning='Fixed-catalog first-order sensitivity estimates, not universal hardware error guarantees'};
    names=$names;cases=$cases;gpu_executed=$false
}
if($OutputPath) {
    $json=$result | ConvertTo-Json -Depth 10
    $json=[regex]::Replace($json,'\[\s*-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?(?:\s*,\s*-?\d+(?:\.\d+)?(?:[Ee][+-]?\d+)?)*\s*\]',{param($m)[regex]::Replace($m.Value,'\s+','')})
    [IO.File]::WriteAllText($OutputPath,$json+"`n",[Text.UTF8Encoding]::new($false))
}
$result.errors | ConvertTo-Json
