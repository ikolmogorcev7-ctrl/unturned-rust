# GPU-011: independent raster oracle and pre-GPU criterion

This criterion belongs to the six author-created fixtures in `fixtures.json`.
It is a controlled raster calibration, not a bound for arbitrary materials,
drivers, screen sizes, shader variants or original Unity runtime output.

The immutable GPU009 oracle and its matching Unity2022.3.62f3 source manifest
remain the BRDF authority. The new host implementation independently computes
clip transforms, screen-space coverage, perspective interpolation and fragment
normal/view normalization. It does not read WGSL, SPIR-V, compute output or
GPU readback to generate expected values.

## Numerical gates, fixed before the first GPU readback

For every selected interior pixel and RGB component:

```text
abs(actualRGB - expectedRGB) <= 5e-4 + 2e-3 * abs(expectedRGB)
```

For each component of the three diagnostic passes (world position, unit normal,
unit view):

```text
abs(actual - expected) <= 1e-3 + 1e-4 * abs(expected)
```

Covered alpha must be exactly f32 one. Every declared clear pixel must equal
the distinctive `[-17,-19,-23,-29]` clear value bit for bit in every pass.
Readback length/stride, finiteness, guards and readonly uploads are structural
checks and receive no numerical tolerance. A finite wrong RGB is a numerical
failure; malformed transport remains a different error class.

## Why compute tolerance is insufficient

Compute calibration had explicit N/L/V and no projection/interpolation. Raster
first rounds a camera matrix to uploaded f32, computes clip coordinates, projects
them, interpolates authored world P/N with reciprocal W, and normalizes N/V in
the fragment stage. Position and direction uncertainty can affect a highlight
even when the BRDF operation sequence is unchanged.

The calibration therefore explicitly requires and records
`subPixelPrecisionBits >= 8` before GPU allocation. The independent preflight
uses 84 perturbation models for every selected pixel:

- 12 independent endpoint coordinate moves by +/-1/256 pixel;
- all 64 corners of simultaneous +/-1/256 moves of the six projected vertex
  coordinates;
- all eight combinations of relative clip-W changes +/-8*2^-24.

These are sensitivity experiments, not exhaustive hardware error bounds.
They deliberately include a full1/256-pixel endpoint shift rather than rely
on a particular vendor's nearest-rounding rule. The two-pixel boundary band
addresses coverage ambiguity separately; it is not used as an interpolation
error estimate. All masks and samples come from host geometry before GPU work.

During CPU-only design, a preliminary diagnostic absolute gate2e-4 failed:
the simultaneous screen-corner model21 at `specular0-oblique-rough`, pixel
`[17,20]`, worldP.y had absolute error`0.00039354194642277074` and fraction
`1.9399156707363956`. No GPU was run. The diagnostic absolute gate was then
set to1e-3 (over2.5times this modeled absolute error), retaining relative1e-4.
RGB gates were unchanged. The final per-pass model maxima and worst sample
are preserved in the frozen CPU snapshot. Later GPU results must not enlarge
these gates.

Final CPU preflight:6fixtures,923interior samples and8764clear pixels;
930384component comparisons across the84models. Maximum fraction is
`0.41122164221505547`, `specular0-oblique-rough`, pixel`[16,25]`, worldP.y,
screen-corner21, absolute error`0.0004328518457916708`. Per-pass results:

| Pass | Maximum absolute modeled error | Maximum fraction of fixed gate |
| --- | ---: | ---: |
| RGB |0.001037775745352576|0.3571416308623872|
| World P |0.0004362675682176853|0.41122164221505547|
| Unit N |0.00016300829263948824|0.1576916201946569|
| Unit V |0.00010533616501878784|0.10305711901032726|

Maximum absolute and maximum fraction need not identify the same sample.

## f32 reserve and selected source conditioning

For these fixtures, active nonzero-specular BRDF cases use smoothness0.6,
so GGX roughness is0.16 and a²≈0.0256. Specular0 twins also exercise smoothness
0 and0.75, but the source `any(specular)` guard makes their specular term zero;
Disney diffuse is still evaluated. We do not extrapolate this conditioning
analysis to the source roughness floor or arbitrary grazing cases.

In the active GGX cases, the first-order sensitivity of distribution D to nh
is `4*abs(nh*(a²-1)/d)`, with `d=(nh*a²-nh)*nh+1`. For nh∈[0,1] and a=0.16,
its upper estimate is about152.25. A direction/dot perturbation2e-6 would thus
contribute about3.05e-4 relative distribution error before other terms. This
first-order estimate is not an interval proof. It motivates retaining reserve
in the independent RGB relative gate2e-3; the absolute gate covers small RGB.

Eight unit-roundoff units in W model normal f32 multiply/add accumulation.
Projected endpoint uncertainty1/256 pixel is also substantially larger than
the screen displacement of a few f32 ulps for these small48x40 fixtures.
Normalization/rsqrt and FMA contraction can still change low bits. No actual
driver FMA schedule or normative rsqrt guarantee is inferred from this model.
The diagnostic gate leaves over5e-4 absolute reserve beyond the observed
CPU endpoint-sensitivity error. Both physical GPU and software Vulkan must
independently satisfy the fixed final gate.

## Coordinates, quantization and independence

All inputs are NativeWorld exactly once. Uploaded matrices are column-major;
clip = projection * view * world. The declared camera follows existing
`glam::Mat4::perspective_rh * Mat4::look_at_rh` (RH, depth0..1). The host also
derives the view/projection independently with scalar f64 cross/dot/tan
operations and requires agreement within2e-6 with the uploaded matrix.

Screen Y includes exactly one default Naga SPIR-V clip-Y adjustment before
positive-height viewport mapping. Pixel centers are `(x+.5,y+.5)`. Barycentric
weights come from independent f64 screen geometry; the interpolation formula
is `sum(lambda_i * attribute_i / W_i) / sum(lambda_i / W_i)`. Interpolated
authored N and eye-P are normalized afterwards, never in the vertex stage.

The frozen snapshot records all uploaded uniform/vertex words, indices,
camera parameters, every interior expected value and all declared clear pixels.
Matrices/light vectors are pinned to these f32 inputs before the freeze commit;
the independent f64 camera derivation is a convention cross-check, not an
alternative upload. World position, N/V and BRDF expected remain CPU-only.

An expanded normalized f32 L generally fails GPU009's strict1e-12 f64 unit-input
policy. Only the CPU oracle renormalizes that recorded f32 L in f64; the GPU
receives the original f32 vector. Snapshot metadata records its squared length
and the exact f64 oracle L. The resulting quantization difference is charged
to the f32 reserve, not hidden by changing shader arithmetic or oracle policy.

## Independent controls and preallocation failures

The oblique asymmetric fixture has differing clip-W and nonconstant nonunit
authored vertex normals. CPU mutation controls require affine interpolation,
premature vertex-normal normalization, and wrong clip-Y convention each to
exceed the selected diagnostic gate by more than10times.
Final CPU maxima are respectively about57.75,54.57 and1418.7times the gate.

The three specular0 fixtures share geometry, material, authored normals and
the explicit oblique light. Camera eye and then smoothness change. At the same
world point CPU controls require the Lambert substitution to exceed the RGB
gate by10times, eye dependence by2times and roughness dependence by10times.
Actual CPU witnesses are respectively18.2787,8.22494 and22.7421times the gate.
The emissive-free direct HDR fixture has sampled RGB>1 and receives no clamp,
gamma conversion or tone mapping.

CPU adversarial controls reject nonfinite geometry/camera/material/matrix,
invalid dimensions/counts/indices, checked-product overflow, degenerate or
out-of-view geometry, zero/opposed normals or zero view/light, invalid material
ranges, too many fixtures and aggregate four-pass readback overflow before
Vulkan resources are created. Limits are16fixtures,256x256,256vertices and
triangles,256selected interior pixels per fixture and4MiB aggregate raw
four-pass readback. The six48x40 fixtures charge737280raw bytes. CPU logical
budgets report vertex/index/attachment/staging separately; driver allocation
requirements and guard/alignment overhead must be reported separately by host.

License/provenance: see `../gpu009/SOURCE_MANIFEST.md` and the preserved
`../gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt`. No original raw assets are present.
