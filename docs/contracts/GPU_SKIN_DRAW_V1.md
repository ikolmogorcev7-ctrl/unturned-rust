# GPU_SKIN_DRAW_V1 — compute positions consumed by indexed graphics

Root contract published after accepted INT011: GPU012/PR22 and CONTENT011/PR23.
Accepted source e0c2abee98505e1f427b8709c64fa1e9066b9a4fb73dba89b21a74c98fe8434e;
GPU012 worker head ef17334992b7d667209ea0112bc750cccec8bf568e52de4296939124d2a66d80.
GPU-013 is assigned by TASKS/assignments/policy. Record the exact published
foundation SHA containing these documents before implementation. This contract
specifies new work; it does not claim an implemented shared Rust draw API.

## Purpose and owners

Prove one bounded native test path: accepted GPU012 compute writes positions;
real Vulkan indexed graphics fetches those SAME buffer bytes as vertex input.
Private synthetic poses, explicit renderer frame/camera, UV and linear color
make geometry, interpolation, indexing and state changes independently testable.
This adds no production scene/cache/character pipeline, asset decoder, original
pose/animation adapter, texture/BRDF/lighting, normal/tangent policy or performance
claim. CONTENT011 acceptance is a sequencing dependency, not permission to load
original assets into this test or to infer an original animation frame.

Root owns this contract, fixed gates and acceptance. Agent3 implements the new
private `skin_draw_gpu.rs` / `skin_draw_gpu/` test harness, graphics wrapper
`skin_draw.wgsl`, private scene codec, independent raster oracle, fixtures and
receipts. Existing `engine::rig` APIs are already sufficient for synthetic poses.
No unimplemented root skin/draw codec is a prerequisite. If a necessary shared
contract/API change is discovered, propose it and stop only dependent work until
root resolves it; do not manufacture a hidden dependency or expand scope.

Reuse accepted GPU012 `skin_probe.wgsl` / compiled compute entrypoint, byte ABI,
private codec validation, scalar f64 skin oracle and `T=2e-6+gamma64*S` gates.
Do not duplicate skin arithmetic, refit its criterion, or edit the old codec,
oracle, fixtures, reference snapshots or WGSL. A thin test-only wrapper in the
old parent may expose existing operations without changing their calculations.
Optional ownership/recording helper extraction is allowed only in the old parent,
its `skin_probe_gpu/vulkan.rs` and a test-only `probe_support(.rs|/)` module.
The accepted standalone GPU012 behavior and limits remain independently tested.

## Execution and actual graphics consumption

One logical device and one queue family must support BOTH GRAPHICS and COMPUTE.
Use the accepted compute SPIR-V, exact four-storage binding ABI and workgroup64.
Compute header remains a separate readonly16B storage buffer; it is not push
constants. The dynamic output is capacity1024 * stride16, with
`STORAGE_BUFFER | VERTEX_BUFFER` usage on a single VkBuffer/allocation.

The compute output descriptor and graphics vertex binding0 refer to the SAME
VkBuffer and payload byte offset. Assert this in the recording path and record
the relation in metadata. Graphics consumes position xyz as
R32G32B32_SFLOAT, attribute offset0, binding stride16. GPU012's fourth word is
canonical +0 padding; graphics constructs geometric vec4(xyz,1), never treats
that padding as homogeneous W. No host-evaluated/CPU-readback positions may be
uploaded, copied into a replacement VBO, or substituted for the computed bytes.

The new graphics pipeline makes an actual `cmd_draw_indexed` call: triangle list,
u32 indices, indexCount=3*triangle_count, firstIndex=0, vertexOffset=0,
instanceCount=1. There is no primitive restart. A separate immutable static
attribute VBO and immutable index buffer use the same vertex indices as the
dynamic position binding. Record buffer roles, strides, offsets and draw counts.

Per scene allocate dynamic/static resources once. Execute frame sequence
A -> B -> A_repeat -> B_repeat on those same resources, without device/pipeline/
buffer replacement between frames. A and B have different synthetic palettes
from existing native pose/binding APIs. Renderer/camera/static attributes and
index order are fixed within that scene. Compare A to A_repeat and B to B_repeat.
Wait for the preceding frame fence before host updates/reinitialization; this
slice has one frame in flight and does not claim asynchronous overlap.

Before each dispatch, initialize active output to GPU012's quiet-NaN canary,
inactive capacity to its exact tail sentinel and guards to their declared bytes.
Only canary initialization, not computed positions, may come from the host.
After dispatch and until all three draws finish, permit no host write, upload,
buffer replacement or intervening position-producing dispatch to that VBO.
Read positions on the host only after the final draw/copy and completion fence.
GPU012's independent compute oracle/gates check every active position as a
secondary diagnostic; readback never supplies the expected raster geometry.

## Private draw data, coordinates and graphics passes

Retain GPU012 source header/palette/vertex ABI unchanged. New draw scene fields
are explicitly encoded little-endian private test data, not a runtime cache:

| Data | Exact layout / limit |
| --- | --- |
| GPU position VBO | GPU012 xyz,+0, stride16; capacity1024 |
| Static attribute VBO | stride32: f32 u,v,+0,+0 at0; f32 r,g,b,+0 at16 |
| Index buffer | 3*triangle_count u32LE, each < vertex_count |
| Graphics uniform |128B: renderer_world mat4 at0, view_projection mat4 at64 |
| Graphics diagnostic mode |16B push constants: mode0/1/2, then three zero u32 |

Graphics mode push constants do not replace or alter the compute storage header.
Palette/source-position/weight validation and domain remain GPU012 policy.
All new padding/reserved words are canonical +0/zero. Static UV is finite [0,1];
linear RGB is finite [0,2], with an HDR color control >1. Neither is clamped.
The graphics shader binds uv as R32G32_SFLOAT at0 and rgb as
R32G32B32_SFLOAT at16 of binding1/stride32. No texture, transfer function or
color/material default is inferred. Vertex/source/static counts match exactly.

Matrices are column-major, column-vector NativeWorld. Compute output is renderer
mesh-local; graphics applies explicit renderer_world ONCE, then
clip = view_projection * vec4(world_position,1). Renderer_world must satisfy
existing native Affine validation. It is not inferred from rootBone or silently
replaced by identity. No additional Z reflection is applied. Freeze the final
quantized f32 matrices actually uploaded and declared camera construction.
Use the established RH projection/view, depth0..1. Naga Options::default applies
one clip-Y flip; viewport height is positive. Host mapping applies that same one
flip before the Vulkan viewport transform, with no second shader/matrix flip.

Use one R32G32B32A32_SFLOAT attachment, sampleCount1, three diagnostic passes per
frame, clearing before EACH pass. No blend, depth/stencil test/write, culling,
fog, lighting, sRGB, clamp or tone mapping. Reuse the image and staging resource:

| Mode | Covered output | Numerical gate |
| --- | --- | --- |
| 0 worldP | world_position.xyz,1 | worldP gate |
| 1 UV+depth | interpolated u,v, fragment builtin position.z,1 | UV/color gate |
| 2 color | interpolated linear r,g,b,1 | UV/color gate |

The UV pass uses its spare Z channel to verify depth0..1 even with depth testing
disabled; no fourth pass or depth attachment is needed. The oracle depth is
sum(screen_lambda_i * clipZ_i/clipW_i), NOT perspective interpolation of NDC z.
Alpha=1 and distinctive clear [-17,-19,-23,-29] are exact f32-bit checks.

## Bounds and complete readback budget

At most4 scenes, fixed64x64 extent, 3..1024 vertices and1..2048 triangles per
scene, palette1..256, four influence lanes. The triangle ceiling is a wire/resource
limit, not a request to pack2048 large nonoverlapping triangles into64x64.
Positive scenes satisfy the geometric conditioning below and will use fewer.
Validate products, indexCount, exact byte lengths, vertex/index/static-channel
counts and the full planned execution before creating the Vulkan instance.

Each scene executes four frames (two poses and the repeated A->B sequence).
Per-device execution worst-case RAW OUTPUT readback is:

| Raw payload | Computation | Maximum bytes |
| --- | --- | ---: |
| Three RGBA32F images for all scene/frames |4*4*3*64*64*16 |3,145,728 |
| Full GPU012 output capacity after each frame |4*4*1024*16 |262,144 |
| Total raw acceptance output | |3,407,872 |

This is below4MiB=4,194,304, leaving786,432B. Any extra dispatch/frame/pass/output
readback is charged before execution; do not silently add runs to this plan.
Software and hardware are separate complete executions, each with its own limit.
Input re-read/guard/alignment bytes and actual allocation charges are reported
separately, as in GPU012; neither the raw limit nor logical buffers bound driver
memory/RSS. If a root implementation chooses to include all host-inspected bytes
in one stricter budget, precompute that total and reduce scenes before the freeze.

Maximum new payloads: static32768B, index24576B, graphics uniform128B, one
attachment65536B, three-pass staging196608B before guards. Keep every explicit
logical buffer including guards/alignment <=256KiB and each actual memory
allocation <=16MiB, checking Vulkan memory requirements before allocation.
Storage/uniform descriptor offsets must satisfy queried alignment, capped at64KiB;
vertex/index/copy offsets satisfy their own format/transfer alignment. Count all
simultaneously live allocations and descriptor resources for the actual plan.

## Independent raster oracle and frozen geometric domain

First call the accepted GPU012 independent scalar f64 evaluator on the final
quantized palette/source-position/index/weight words. This expected skin position
is independent of engine deformation and actual GPU output. Then the new scalar
f64 draw oracle independently evaluates renderer_world, VP, viewport, triangle
indexing, pixel-center barycentrics and perspective interpolation. Do not copy
graphics/shader output into expected or build a second skin formula. Engine CPU
deformation remains an additional crosscheck through existing GPU012 gates.

For indexed triangle vertices i and pixel center(x+.5,y+.5), compute screen
barycentrics lambda_i and perspective weights
q_i=(lambda_i/clipW_i)/sum_j(lambda_j/clipW_j). Expected worldP, UV and RGB are
sum_i(q_i*attribute_i). Expected depth uses affine screen lambdas as stated above.
Use f64 throughout this independent expected calculation; do not round ideal skin
positions to GPU actual f32 or quantize intermediate expected geometry to hide
compute error. Its propagated uncertainty is included in the pre-GPU analysis.

The final f32 input/pose/matrix inventory is frozen. Renderer3x3 magnitudes <=4,
translation magnitudes <=8, VP component magnitudes <=8. New nonzero renderer/VP
components are normal f32 and at least2^-16 in magnitude. Referenced ideal world
coordinates have abs<=16; relevant transforms/interpolation must remain finite
normal f32 or exact zero under the declared schedules. No clipping, singular
projection, subnormal/FTZ dependence or floating-point overflow is in scope.

For BOTH poses, including the conservative model uncertainty:

- Every REFERENCED vertex has clipW in[1,8], NDC z in[0.05,0.95], and screen xy
  inside[4,60]x[4,60]. Unreferenced computed vertices still obey GPU012 policy.
- Every submitted triangle is nondegenerate: geometric screen area
  abs(cross(b-a,c-a))/2 >=100px^2 and minimum altitude >=12px. Triangle interiors
  do not overlap; shared vertices/edges are allowed. There is no occlusion oracle.
- Perspective denominators remain bounded away from zero (positive and >=1/16
  in the conservative model). Require subPixelPrecisionBits>=8 before GPU work.
- Freeze CPU-defined interior samples and clear masks separately for each pose.
  Exclude a two-pixel boundary band on BOTH sides of every triangle edge; classify
  clear pixels against the union of triangles. Their classification must survive
  the model uncertainty, not just ideal coordinates. Check every declared sample
  and every declared clear pixel for all passes. At most256 interior samples per
  scene/frame, with >=32 total and at least one well-separated control per drawn
  triangle. Exact top-left/edge raster equivalence is outside this slice.

Proposed inventory: four scenes with vertex counts3/65/513/1024, palettes1/17/256
across the scenes. Partial-workgroup scenes must actually index vertex64/512;
the max-count scene must index vertex1023. Extra vertices may be unreferenced but
are still checked by GPU012 position readback. Accepted standalone GPU012 batches
1/17 and their fixtures remain unchanged regressions, not degenerate draw cases.

## Fixed gates, pre-GPU justification and distinguishing controls

Freeze these root gates before inspecting any GPU013 readback:

`worldP: abs(actual-expected) <= 1e-3 + 1e-4*abs(expected)`.

`UV/depth/color: abs(actual-expected) <= 5e-4 + 2e-3*abs(expected)`.

Alpha/clear are exact bits, not numerical comparisons. Keep GPU012 compute T and
CPU/direct2T checks unchanged. Old raster gates are prior calibration context;
they do NOT alone justify the new compute-plus-transform-plus-raster path.

BEFORE the first GPU013 execution, commit the private draw codec/oracle, final
uploaded words for A/B, expected skin/world/clip values, per-pixel expected,
masks, fixed gates, numerical domain, compiler/options and conditioning analysis.
All recomputation/upload/inventory checks run before instance/allocation. Upload
words, constants and masks are exact. A separate tiny CPU-f64 snapshot check
<=1e-12+2e-12*abs(frozen) may cover platform/parser rounding; actual comparisons
use frozen expected and frozen gates. It cannot change GPU acceptance criteria.

The analysis must explicitly propagate the ACCEPTED GPU012 per-coordinate T
uncertainty through renderer_world and VP, account for f32 matrix operations/
varying interpolation and minimum8-bit subpixel position precision. Screen
perturbations include at least +/-1/256px per vertex component. A documented
interval/sensitivity bound with remainder checks, or justified deterministic
perturbation model plus conservative bounds, must cover all declared samples
and mask classifications in both poses. Record assumptions, schedules, maxima,
worst case/pixel/channel and fraction of the allowed gate. Do not claim a formal
universal Vulkan interpolation theorem from a sampled model.

Target conservative predicted error <=0.5 of the fixed gate for every sample,
leaving reserve for the controlled f32/raster path. If fixtures cannot meet it,
refine their scale/projection/conditioning BEFORE freeze/review; do not relax the
gates after GPU output. If even a revised bounded fixture set cannot meet the
fixed criteria, send the evidence to root before implementing a broader contract.

CPU-defined negative models must distinguish: stale poseA used for poseB, no
skinning/bind positions, wrong index selection/static-attribute indexing,
transpose, missing/doubled renderer transform, affine instead of perspective
interpolation, wrong/doubled Y flip, incorrect depth mapping, clamped HDR color,
and geometry using wire padding as W. Require a documented designated numeric
error >=10 gates, or an exact covered-vs-clear/alpha failure. A simple change of
triangle winding alone is not a discriminating index control with culling off.
Keep zero-weight65535 cases in all lanes and a palette slot255 graphics control.

## Dependencies, completion and resource ownership

Record compute and all three indexed draws in the same frame command stream.
For the SAME dynamic VBO, before its first draw issue an explicit buffer barrier:

`srcStage=COMPUTE_SHADER, srcAccess=SHADER_WRITE`
`dstStage=VERTEX_INPUT, dstAccess=VERTEX_ATTRIBUTE_READ`.

A fence, HOST barrier, shader-storage read dependency or color-attachment barrier
does not replace this compute-to-vertex dependency. Use same queue/family and
no ownership transfer in this slice. Host uploads have dependencies to compute
reads/writes and static vertex/index/uniform consumers. Include completed prior
vertex reads before host reinitialization of the next frame, with fence wait and
the appropriate HOST->device dependencies. Protect command-pool/descriptor updates.

Image transitions cover first UNDEFINED->COLOR_ATTACHMENT, each render->TRANSFER
copy and transfer->next render across passes AND frames. Explicit copy->HOST and
compute-write->HOST availability plus fence completion precede readback. Read and
compare immutable source/static/index/uniform bytes and guards against the
expected frame data; palette changes are checked against that frame's frozen
upload. Noncoherent memory uses aligned whole-allocation flush/invalidate.

Each buffer/staging pass has >=64-byte prefix/suffix guards outside payloads;
GPU012 active canary/tail policy is retained for dynamic positions. Decode only
active positions and exact RGBA32F image spans. Check finite values, padding,
all guards/tails, and full output/mask inventories. Repeat A/B outputs must be
bit-identical per pose for full position capacity and full images (including
pixels outside numerical masks); check inputs/guards on every frame too.
Lifecycle guards must prevent host access/free while queue work can be pending,
including partial init, submit errors, timeouts and teardown. Device loss is a
sticky failed calibration, never PASS. Unknown idle errors must not permit frees
without evidence of completion. Check validation through device/instance teardown.

Require Vulkan1.1+, combined graphics+compute queue, required storage/uniform/
vertex/index/push/dispatch/varying limits, host-visible compatible memory, RGBA32F
COLOR_ATTACHMENT|TRANSFER_SRC format/image capability and vertex-format support.
No optional f16/f64, atomics or special arithmetic mode. Khronos validation AND
synchronization validation are mandatory for software Vulkan and real hardware
separately. Missing capability/layer is failure/explicit unsupported, never a
passing skip. Record unexecuted noncoherent hardware paths as NOT RUN.

## Faults, receipts and acceptance

Preallocation negatives include malformed GPU012 wire, counts/products/lengths,
index>=vertex_count or >2048 triangles, bad static/uniform/padding, NaN/Inf,
unsupported dimensions/plan/readback budget, clipping/degenerate/overlapping or
ill-conditioned geometry, unstable masks and out-of-domain math. New private
codec/oracle failures occur without creating Vulkan resources.

Inject faults into recorded HOST bytes: finite wrong position/UV/color/depth,
truncated/trailing/stride/nonfinite/padding output, changed alpha/clear and
prefix/suffix/tail/input corruption. Prove the respective transport, numerical,
coverage or guard checker rejects them. Do not deliberately omit required GPU
barriers, issue invalid draws or access invalid palette memory as a negative test.

Store CPU expected separately from GPU actual. On D retain full raw f32 position/
image words, upload words/hashes, per-sample errors, guard/input/repeat evidence
and source/compiled SPIR-V hashes for BOTH compute and graphics stages. Compact
committed receipts identify assigned base/final head/pre-GPU freeze, exact buffer
consumption relation, scenes/poses/masks, shader/compiler/options, device/driver/
queue/capabilities/validation through teardown, bytes/allocations/dispatch/draw
counts, worst sample/channel/abs/relative/fraction and NOT RUN. Preserve real
workflow head/run/job metadata when CI does not set a runtime head variable.
Exact repeated payloads may be retained once per unique scene/pose with every
run's hash and complete bitwise-comparison inventory; still charge ALL repeated
readbacks to the execution budget. Bounded LE binary payloads plus a manifest
are valid raw-bit evidence and avoid duplicating large arrays in JSON.

Run the new ignored test through existing imported_gpu entrypoint and common GPU
lock, software Vulkan CI and real hardware separately. Preserve GPU012 compute
regressions. Any shared ownership extraction also requires affected BRDF compute/
raster and legacy GPU regressions, unchanged shader/input/fixture/math fingerprints
and deterministic numeric traces where applicable. Normal fmt/Clippy/workspace/
release/ownership checks remain required. No test-only success establishes original
character animation/rendering, normal/tangent correctness, speedup or FPS.
