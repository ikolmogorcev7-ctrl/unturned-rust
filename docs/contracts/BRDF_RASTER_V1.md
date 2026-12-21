# BRDF_RASTER_V1 — controlled raster calibration

Root-owned test contract for GPU011 after accepted GPU010 compute calibration.
It does not add a MaterialScene workflow, serialized camera, or game pipeline.
It tests interpolation and fragment evaluation beyond the compute trace.

## Scope and owners

Use the accepted GPU009 source manifest and independent f64 oracle, with the
same BRDF1/specular/linear/high/GGX/approxSmith/nonSwitch/highlights-on slice.
Indirect specular is zero; output alpha is one. No textures, normal mapping,
shadows, probes, fog, blend/depth effects, tone mapping or implicit defaults.
Inputs are explicit linear albedo/specular/smoothness/direct and indirect
diffuse, normalized directional light, camera eye, world positions/normals.
Do not silently enable Lambert when specular is zero: source Disney diffuse
still depends on view and roughness.

Root owns this contract and the oracle. Agent3 owns the test-only raster
harness and WGSL wrappers. Reuse the BRDF arithmetic kernel with compute;
if extracting common WGSL, retain compute as a regression control. No second
runtime scene DTO: private, bounded synthetic test fixtures are not a cache.

## Coordinates and interpolation

All fixture positions/normals/eye/light use NativeWorld once, not Unity axes.
Matrices are column-major; clip = projection * view * world. Use the existing
glam Mat4::perspective_rh * Mat4::look_at_rh convention, depth0..1, with explicit
fixture fov/aspect/near/far/eye/target. Naga's current default SPIR-V options flip
clip Y once; viewport height is positive, as in Renderer::draw. Host coverage
applies that one Y flip before Vulkan viewport mapping. No extra shader/matrix
Y or native Z reflection. Pin compiler/options and verify the convention with
an asymmetric fixture; report the quantized matrix actually uploaded.

Select unclipped, nondegenerate triangles entirely inside the view volume,
positive clipW and well-separated interior sample points. Interpolate world
position and authored vertex normal perspective-correctly:

`a = sum(lambda_i * a_i / clipW_i) / sum(lambda_i / clipW_i)`.

lambda are screen-space barycentric coordinates at pixel centers (x+.5,y+.5).
Then normalize interpolated N and V=(eye-interpolated_world_position) in the
fragment stage; L is the explicit normalized directional light. No vertex-stage
normalization after interpolation substitute and no affine interpolation when
clipW differs. Host f64 pixel oracle independently computes transforms,
barycentrics, perspective interpolation and the accepted BRDF reference input.
Avoid singular normals/view/half-vector and near-zero interpolation denominators
in positive fixtures. Invalid fixture math fails before Vulkan allocation.

## Output, limits and numerical criterion

Offscreen RGBA32_SFLOAT color attachment, sampleCount1, no blending, no sRGB
transfer/clamp/tone-map. Raw linear RGB may exceed one; alpha is exactly one.
Reuse one attachment over four diagnostic passes: final RGB, interpolated worldP,
fragment unitN, fragment unitV. This separates interpolation/space failures from
BRDF math without MRT/fragment atomics. Alpha is one for each covered fragment.
Use finite distinctive clear values and coverage masks. Require attachment,
transfer/readback format and graphics-queue capabilities explicitly; unavailable
capability or validation is failure/explicit unsupported, never a passing skip.

At most16 fixtures,256x256 pixels,256vertices/256triangles per fixture,
256 sampled interior pixels per fixture and4MiB aggregate raw readback. Validate
dimensions/index/count products and finite fixture inputs before GPU work.
The4MiB aggregate readback limit includes all diagnostic passes. Charge actual
vertex/index/attachment/staging bytes separately in the receipt;
logical limits do not claim a bound on driver allocation/RSS.

Freeze fixtures, quantized inputs, CPU expected and justified f32/raster error
criterion BEFORE the first GPU readback, in a distinct commit. GPU010 compute
tolerance alone is not a raster error analysis. Criterion cannot be loosened
after inspecting actual values; report max absolute/relative error, case/pixel/
channel and fraction of the allowed error. Expected must not come from WGSL
or compute output. Preserve unclamped HDR values and source corner behavior.

## Required positive and negative checks

- Constant material/vertex normal, front-facing at a declared interior control
  pixel against independent fixtures; V is still derived per fragment from eye-P.
- Oblique camera/light and differing clipW: perspective-correct world position,
  interpolated nonconstant normals and view-dependent highlights.
- Explicit specular0 with differing view/roughness; changing eye changes the
  expected result. One emissive-free/HDR direct-light case detects color clamp.
- Freeze CPU-defined interior and clear masks before GPU. Both exclude a
  declared two-pixel boundary safety band; do not derive masks from output.
  Check all declared samples and clear pixels. Exact top-left/subpixel edge
  raster equivalence is outside this slice unless independently specified.
- Adversarial CPU fixtures (NaN/Inf, index/count overflow, degenerate/out-of-view
  geometry, zero normal/view, excessive budgets) fail before dispatch.
- A finite wrong RGB is a numerical failure; malformed readback/stride/NaN is
  a transport failure. Keep the distinction and explicit fault injection.
- Repeat identical rendering/readback; verify buffers/guards, command completion
  before host access and validation/synchronization through teardown.

Run the raster ignored test through existing imported_gpu entrypoint, software
Vulkan CI and real GPU separately, with the common GPU lock. Preserve legacy
unlit/Lambert/texture regressions and accepted compute results. Record raw
float bits, fixture/source/compiled SPV hashes and not-run paths on D; commit
only synthetic numeric fixtures and compact receipts, no original raw assets.

This establishes a controlled raster path only. Installed shader variant,
authored-null effective defaults, per-use sampler/color transfer, original
lighting/golden and production Standard integration remain separate GPU005
prerequisites. No FPS or original visual parity claim follows from calibration.
