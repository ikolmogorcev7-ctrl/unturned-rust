# CHARACTER_DRAW_V1 — reusable native indexed position draw

GPU014/V1 is accepted through INT013. Its legacy entrypoints and MaterialScene
rejections remain unchanged. The separate additive material profile is specified
by [CHARACTER_MATERIAL_DRAW_V1](CHARACTER_MATERIAL_DRAW_V1.md), with new explicit
entrypoints; it does not reinterpret this contract or frozen GPU014 evidence.

Root contract published after accepted INT012 (CONTENT012/PR24 and GPU013/PR25).
Record the exact published assignment/policy foundation base before implementation. This describes APIs to IMPLEMENT in GPU014; no ready root Rust API
is assumed. Source/native geometry admission and original frame/pose remain root
work. This is a useful normal-compiled renderer path, exercised behind explicit
opt-in/test entrypoints, without changing the published Desktop launch.

## Decision and current implementation facts

Use the existing engine PreparedSkin -> SkinOutput::positions() CPU result as the
first consumer. Existing production DeviceContext requests Vulkan1.0 and chooses
GRAPHICS+present, without requiring COMPUTE. Existing scene rendering is a retained
non-indexed Vertex buffer; the material path already demonstrates indexed buffers
and a separate pipeline on the SAME Renderer/device/render-pass infrastructure.
Consequently this slice adds an indexed position draw to that Renderer. It does
not promote the GPU012/13 test-only compute host into production or broaden device
selection/features. GPU012/13 shaders/SPIR-V/ABI/oracles/criteria stay unchanged.

CPU-deformed positions uploaded to a VBO are deliberate here. Do not call that
the GPU013 same-compute-buffer path or claim GPU skinning. The result enables the
root to draw its admitted original geometry later, while using synthetic geometry
to implement/test this renderer independently of the unfinished source bridge.

## Input boundary and APIs to implement

Agent3 implements the concrete private/crate-visible renderer types, validators,
resource owners and methods below. Names can be adjusted by root before contract
publication, but no additional source/cache/native DTO prerequisite is implied.

- CharacterPlan: immutable owned layout for1..2 meshes. Each ordered mesh records
  vertex_count, owned ordered u32 triangle indices and EXPLICIT diagnostic linear
  RGBA tint. Root also supplies an opaque32-byte content_generation evidence key.
  The plan has private fields, shared getters, no Deserialize/interior mutability,
  and no per-frame mutable indices/counts/tint. No deep automatic Clone is needed;
  use Arc for immutable sharing. Native positions are supplied by each frame.
  Provide a checked fallible CharacterPlan constructor; invalid input never mints a plan.
- Renderer::install_character(Arc<CharacterPlan>) -> Result<CharacterHandle>: prevalidate
  the whole bounded plan, create candidate device resources using the EXISTING
  context, wait prior completion before replacement, then install. A failed CPU
  validation or candidate allocation keeps the previous resource set. A fresh
  opaque Arc resource identity is minted for EVERY successful install, including
  reinstalling the same plan. A handle owns no Vulkan handles/device references.
- CharacterHandle::frame(instance_revision, position_slices, renderer_worlds)
  -> Result<CharacterFrame<'_>> creates a readonly BORROWED CharacterFrame after
  full CPU validation. It borrows
  the handle, exactly one mesh-local native position slice per ordered mesh and
  an equally sized Affine model-frame slice. Borrow slices rather than allocate
  per-frame result collections. The handle/resource marker is checked again by
  Renderer before upload. Existing SkinOutput::positions() supplies these slices;
  root can populate them using the existing PreparedSkin deformation API.
- Renderer::draw_with_character(optional_legacy_geometry, eye, target, capture,
  &CharacterFrame) -> existing DrawOutcome uses the current acquisition/command/
  render-pass/submit/present/capture machinery. None geometry explicitly means
  character-only diagnostic view; Some means existing legacy scene then character
  draws within the SAME render pass. Reject MaterialScene+character mixing in this
  first profile. Existing draw/draw_material calls pass no character and preserve
  current behavior. No second window loop/device/swapchain renderer is introduced.
- Explicit removal/finish and bounded stats/test accessors support teardown and
  verification. Stats distinguish uploads, submissions and completed work; a
  successful queue submission is not silently described as GPU completion.

The optional branch must be usable by the root consumer after acceptance, not only
compiled inside cfg(test). Existing narrowly annotated unused opt-in material
entrypoints are a precedent: any temporary dead_code annotations must be precise,
documented opt-in entrypoints, never crate/module-wide warning suppression.

## Meaning of identities, spaces and camera

Position arrays are already NativeMeshLocal, including the root's one required
basis conversion. Indices/winding have likewise already been converted by root.
This module does not reflect Z, flip UV, recompute binds, normalize weights, read
source data or infer a renderer frame from rootBone/Transform/default pose.
Each explicit renderer_world is an existing validated native Affine. Root owns
the association with its RigFrame renderer slot and original Mesh/renderer IDs.

Both world and character use the SAME view-projection computed by existing Renderer
from caller-supplied native eye/target and current extent: current65deg RH projection,
near0.05/far300 and fixed native upY. Preserve that existing camera policy rather
than introduce a second hidden character camera. Validate eye/target and the final
view-projection/MVP for the new path BEFORE acquiring an image/uploading. Reject
invalid/degenerate camera input; do not substitute a fallback. The root knows this
diagnostic camera policy; this is not original FOV/camera initialization evidence.

Shader computes clip = MVP*vec4(mesh_local_position,1), where host MVP is
view_projection*renderer_world ONCE. Naga default clip-Y flip and positive viewport
occur once as in the current renderer. No wirepad is treated as W. Graphics clips
ordinary geometry normally; visibility is not an admission criterion.

Handle exact Arc identity rejects an old installation, another Renderer's resource
handle or a mismatched ordered layout even when counts/content bytes coincide.
instance_revision is diagnostic instance-local caller metadata, not a global ID,
source/reload token or reason to skip uploads. Sharing a source/native plan between
instances is valid; root provides each instance's positions and model frames.
Resource identity/count validation does NOT authenticate source content_generation
or SkinOutput Binding Arc. Root's source/instance bridge must establish those joins
before forming renderer inputs. No hash/name/count-based source proof is invented.

## Explicit diagnostic appearance

Only position input is consumed: R32G32B32_SFLOAT, stride12, attribute offset0;
UINT32 triangle-list indices, no primitive restart, vertexOffset0, one instance.
No normal, tangent, UV, texture, original vertex-color or material semantics are
required. Caller explicitly selects opaque unlit diagnostic tint for every mesh;
it is never an implicit white/texture/material fallback or original appearance.

Use a new character.wgsl and separate compatible pipeline with an80-byte push block:
MVP64bytes followed by explicit linear RGBA16bytes. Check maxPushConstantsSize>=80.
Tint RGB finite[0,1], alpha exactly1; reject unsupported alpha instead of rewriting.
The new path requires an RGBA8/BGRA8 SRGB target as the existing material template
does; unsupported new-path target fails explicitly while legacy format policy stays
unchanged. No manual tone mapping/gamma/transfer conversion or HDR claim here.

Blend OFF, depth test/write ON with existing LEQUAL convention, sample1, explicitly
diagnostic double-sided raster (CullNone). This avoids guessing original culling
and makes negative model determinant safe for this diagnostic. It does not prove
normal/tangent deformation or original raster/material parity. For overlay mode,
preserve all existing scene primitive order and append the two character draws.

## Bounds, allocation and upload

Initial profile:1..2 meshes, each3..50000 positions and3..150000 u32 indices,
indices a multiple of3 and each < vertex_count. Aggregates <=100000 vertices and
<=300000 indices. Counts/products/offsets and full index validation occur before
corresponding retained copies or Vulkan allocation. Keep raw source arrays out of
Git/receipts. Source strings, names and unbounded extra channels do not enter this
renderer API.

Position components and model components must be finite and abs<=1e6. Final native
view-projection components must be finite and abs<=1e6; checked CPU MVP must remain
finite. These are explicit bounded native diagnostic inputs, not inferred original
units. Combined multiply magnitudes remain well below f32 overflow under this
profile. Reject unsupported inputs; no normalization/clamp/repair. Root can propose
a later expanded domain before changing this contract.

Prefer one persistent position buffer and one immutable index buffer per mesh,
at most four explicit allocations in the steady installed set. Positions payload<=1200000B aggregate, indices
<=1200000B aggregate; total<=2400000B. With64-byte prefix/suffix guards per buffer,
total logical<=2400512B. Each queried memory requirement must fit<=8MiB AND the
device's supported allocation limit; track actual allocations and simultaneous
totals separately (steady set up to32MiB explicit memory allocations).
Transactional replacement retains old+candidate until success: peak at most eight
new-path buffers/allocations, logical4801024B and explicit allocations64MiB.
Check actual requirements and remaining device allocation-count allowance before
EACH allocation, counting every simultaneously live old/candidate resource.
Failure on the last candidate allocation drops only the candidate and preserves
old handles/bytes/success counters; test and report this bounded replacement peak.
Guards/alignment, retained CPU indices/temporary packing and any staging copies
must be charged explicitly. These limits are not a driver allocator/RSS bound.

Upload indices ONCE per successful resource installation. Every valid draw updates
the complete ordered position payloads on the existing preceding-frame fence path;
no per-frame buffer recreation, index reupload, palette/attribute object graph,
global/per-character pool, I/O or result-vector allocation. CPU validation of ALL
meshes/model/camera/handle/counts precedes the FIRST map/write/acquire. Therefore a
CPU-input rejection leaves all prior uploaded bytes, handles and success counters
unchanged, including when the invalid mesh is last. A valid retry is supported.

Use explicit HOST_WRITE -> VERTEX_INPUT/VERTEX_ATTRIBUTE_READ and INDEX_READ
dependencies where required. Maps have RAII unmap; coherent memory may be preferred,
but compatible noncoherent fallback flushes/invalidates whole allocations with
offset0/WHOLE_SIZE as in accepted probes. Do not add a per-frame device_wait_idle.
GPU/map/submit/device-loss errors are explicit failures; no full GPU atomicity or
rollback of a partial failed GPU upload is claimed. Pending resources cannot free
or be reused without completion evidence. Guarded buffers can be read in cfg(test)
ONLY after completion to verify static/index integrity and uploaded positions.

## Context, swapchain and shutdown ownership

Character geometry buffers live with the existing Renderer context. Its pipeline/
layout depends on the active render_pass/target format and must be destroyed BEFORE
that render_pass during swapchain recreation. Recreate only that pipeline; geometry
and immutable index residency survive resize. Failed recreation marks the optional
path unavailable and returns failure; never record a stale pipeline/render-pass.

Renderer::Drop must explicitly take/drop the new child owner before DeviceContext
is destroyed. Partial construction records handles immediately and RAII releases
successful partial allocations. Adding a child field without explicit teardown is
unsafe because parent field destruction would otherwise reach ctx first.

Narrowly authorize an idle-result guard in Renderer cleanup: successful completion
permits frees; DEVICE_LOST permits Vulkan cleanup but remains a failed operation;
any other unknown-completion idle error aborts before freeing pending resources,
matching accepted GPU013 policy. Current Renderer::Drop ignores the idle result;
do not copy that behavior for the new resources. Return GPU errors from explicit
draw/remove/finish paths and test cleanup classification on CPU. Do not refactor
unrelated existing owners or build a parallel production Vulkan framework.

## Acceptance and limits of evidence

CPU tests cover bad counts/indices/products/limits/tints/spaces/domain/camera/MVP,
foreign/reinstalled handles, immutable indices/layout and full-before-write
validation (invalid last mesh), unchanged prior bytes/stats, then recovery.

One bounded display Vulkan child test uses the EXISTING Renderer on software Vulkan
and hardware separately, through -Gpu. Synthetic PreparedSkin + SkinOutput produce
two ordered native position streams; use asymmetric nonidentity model transforms,
distinct tints, nonsequential indices including a high vertex, actual depth overlap
and A->B->A->B poses. Verify pictures with simple independent hand/f64 projection
coverage away from edges and independent linear-to-SRGB color expectation. Fix
criteria before GPU (e.g. RGB <=2 levels/channel, covered alpha255, declared clear
pixels exact); do not fit thresholds to output. This is an integration smoke proof,
not a repeated large skin/raster numerical-conditioning project.

Verify static upload counts/handles unchanged across updates, invalid-last-input
retention, valid retry, resize/recreate with geometry residency, old-handle rejection
after reinstall, explicit remove/finish and validation through teardown. Bound new
capture/raw payloads to<=4MiB per device run and record allocation/upload/draw counts.
Khronos and sync validation are mandatory for these test runs; existing CI enables
VK_LAYER_VALIDATE_SYNC. Record requested/actual settings and zero error/warning
results honestly. Physical noncoherent execution may remain explicitly NOT RUN.

Run all affected existing production Renderer regressions: preserved legacy captured
frame, culling/texture and material/unlit/Lambert/recreation scenarios as applicable.
Accepted GPU012/13 independent math/shader/harness fingerprints must stay unchanged;
their software CI suite remains in place. No source decode, original pose/frame,
shader/lighting/normal parity, GPU skinning, speedup/FPS or Desktop promotion follows
from this slice. Root later connects original data and camera/pose under its own
source/native contract and publishes only after separate review.
