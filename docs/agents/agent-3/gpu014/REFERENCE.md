# GPU-014 authored Renderer integration reference

Assigned base:
`b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df`.
Authority: [CHARACTER_DRAW_V1](../../../contracts/CHARACTER_DRAW_V1.md).
The test uses the existing normal Renderer, its device/swapchain/render pass and
the existing native PreparedSkin -> SkinOutput CPU API. No original mesh, pose,
appearance, source loader, cache format, normal/tangent or GPU skinning is claimed.

## Small authored fixture

| Ordered mesh | Vertices | Triangle indices | Explicit linear tint | Expected sRGB RGBA |
| --- | ---: | --- | --- | --- |
| Near, submitted first |3 |[2,0,1] |[.25,.0625,.125,1] |[137,71,99,255] |
| Far, submitted second |65 |[64,3,1] |[.0625,.5,.125,1] |[71,188,99,255] |

The three referenced source corners, in index-list order, are
(-1.4,-1.1,0), (1.4,-1.1,0), (0,1.3,0), quantized as authored f32. Unreferenced
vertices are(.0625,-.0625,0), so assuming sequential indices changes the picture.
Each mesh has its own native skeleton/binding, an identity renderer/bind and one
translated bone. Influence0 has weight1; ignored indices65535 have +0/-0 weights.
The positions borrowed by CharacterFrame come directly from SkinOutput::positions().

Pose A bone translations are(-.25,0,0) and(.125,0,0); chosen pose B translations
are(.625,0,0) and(-.625,0,0). The B translations were selected by CPU projection
before any GPU run to keep a well-separated overlap control in both poses.

Explicit renderer model rows are:

```text
near: [-.75, .125, 0, -.25]   far: [1, -.125, 0, .75]
      [   0, .875, 0, .125]        [0,  .875, 0,-.125]
      [   0,    0, 1,   .5]        [0,     0, 1,  -.5]
      [   0,    0, 0,    1]        [0,     0, 0,    1]
```

The near model has a negative determinant, intentionally exercising diagnostic
CullNone. Both models are asymmetric and nonidentity. Their projection overlaps;
the near triangle is submitted first and must remain visible over the later far
triangle because depth testing/writing is active. The opaque generation key is
32 bytes0x14, test evidence only, not source authentication.

## Independent expected pixels, fixed before GPU

Eye=(0,0,6), target=(0,0,0), native upY. Existing Renderer camera policy is65deg
vertical RH perspective, near.05/far300 and current aspect. The reference does
not call glam, the production camera helper or the shader to obtain expected
pixels. It evaluates source+declared bone translation and explicit model rows
in scalar f64, then uses the axis camera's simple formula. For W=6-world.z and
F=1/tan(65deg/2):

```text
pixelX = width/2  + F*height/2 * world.x/W
pixelY = height/2 - F*height/2 * world.y/W
depth  = 300/(300-.05) - (300*.05/(300-.05))/W
```

The one backend clip-Y adjustment and positive viewport are reflected in pixelY.
The f64 reference uses the declared65deg; its safe pixel controls are far from
edges, so it does not depend on fitting a production f32 camera matrix. Every
CPU SkinOutput vertex is also checked against its independently authored
source-plus-translation with a small2e-7 absolute CPU diagnostic allowance.

Five controls per pose/extent are selected entirely from the projected authored
triangles before Vulkan creation: clear, near-only, far-only/index64, depth
overlap and a point whose classification differs between A and B. Barycentric
coverage and nearest NDC depth are evaluated independently. Every selected
pixel center is at least4px from both triangles' edge segments. Its3x3 checked
neighborhood stays away from the top-left/boundary convention. Extents are
160x120 and224x144. A separate author Node calculation verified safe overlap
counts27/25 and67/61 for A/B respectively, plus82/276 pose-change candidates.
These are CPU-only conditioning checks, not measured GPU results.

Linear tint channels are encoded independently using the standard transfer:
12.92*x for x<=.0031308, otherwise1.055*x^(1/2.4)-.055, rounded to8 bits.
**Fixed covered RGB tolerance is2 levels per channel; alpha must equal255.**
Existing Renderer clear [.36,.60,.79,1] has declared exact expected RGBA
**[162,203,230,255]**. Clear controls and all ordinary-no-character controls are
exact. The thresholds are not derived from screenshots and will not be relaxed
after a GPU run. A/B/A/B full captured-image hashes and guarded position bytes
must repeat exactly for the same pose.

## Transaction, residency and lifecycle evidence

The single ignored test uses the established Winit isolated-child pattern and
normal Renderer API. Khronos validation is requested and the child sets the same
synchronization-validation environment variables used by existing CI. A short
sequential MaterialScene Renderer first proves character installation is rejected
before candidate work; the main character phases reuse one ordinary Renderer.

The main phases are ordinary offscreen-floor clear before installation; A/B/A/B;
invalid last mesh position, invalid last model and degenerate camera retention;
valid A recovery; failure on candidate allocation4 while the previous set remains
live; valid B with that retained handle; successful same-plan reinstall with old
handle rejection; new A; resize and new B; legacy+character overlay; ordinary offscreen-floor clear while the
character is installed; explicit removal, stale draw rejection, finish and drop.

Snapshots are taken only after the existing frame fence completes. They check
all four buffer handles/memory handles, exact index bytes, complete native CPU
position bytes, prefix/suffix guards, logical/actual allocation charges and
per-install index/upload/submit/completion counters. Invalid CPU inputs leave the
entire previous snapshot and successful installation counter unchanged. A failed
last candidate allocation leaves old resources intact: four candidate VkBuffer
objects have been created, but only three candidate memory allocations succeeded.
The corresponding old+candidate peaks are8 buffer objects /7 memory allocations;
the prospective memory count is8. Successful replacement reaches8 for both.
The overlay supplies Some(existing SceneGeometry) using the existing SceneCache
constructor, a canonical offscreen y=-100 terrain grid and a blue untextured
legacy triangle at(-4.5,-1.5,-1), (1.5,-1.5,-1), (-1.5,1.5,-1). No shared DTO or
scene implementation is changed. The linear blue [.125,.25,.75,1] independently
encodes to[99,137,225,255]. Scalar three-triangle controls cover clear, legacy-only,
character in front of earlier/farther legacy, and the two-character overlap;
all keep the same4px edge exclusion and fixed color/alpha criteria. Overlay
controls are evaluated by the ordinary CPU test before any GPU execution.
Ordinary clear uses only the validated offscreen grid, because a default
SceneGeometry carries the historical floor-count policy and is not an empty
admitted cache. Geometry/index handles survive resize while the compatible pipeline generation
changes. No complete GPU-write rollback, driver/RSS bound or asynchronous overlap
is claimed.

## Bounded evidence and current status

Eleven capture phases, at most three attempts each, charge the full raw RGBA payload
before requesting a capture. Eight are160x120 and three224x144: worst capture charge
3,004,416B. Each full position/index snapshot is1,352B; at most24 snapshots add
32,448B. **The complete predeclared per-device bound is3,036,864B <4MiB.** Actual
capture attempts, snapshot count and charged bytes are recorded, separately from
PNG compression, CPU metadata and driver allocation charges. Captures/temporary
files use the Agent3 D runtime; the capture TempDir is explicitly kept so receipt
PNG paths remain valid after child exit. Compact receipts retain hashes/paths,
not original payloads. Snapshot metadata retains payload offsets, memory types,
heap index/size, alignment and allocation requirements; raw guarded bytes are
replaced with their hashes. Counter checks distinguish uploads, submissions and
completed work, and the final post-drop device-loss counter must remain zero.

At this source handoff the independent author-Node geometry check ran. Rust CPU,
hardware Vulkan and software Vulkan checks are **NOT RUN by this sub-agent**;
the parent performs builds/tests through tools/dev.ps1 -Agent3 and -Gpu and records
the actual commands/results. Existing legacy/material/unlit/Lambert regressions
remain required. Accepted GPU012/GPU013 probes, formulas, fixtures and SPIR-V are
unchanged. This stage does not close GPU005 or original runtime/appearance work.

## Compiled interface witness before GPU

A read-only author Node parser inspected both actual compiled character stages
in all four existing Agent3 debug build configurations; each stage's bytes were
identical across configurations. Both are SPIR-V1.0, Shader capability only,
f32 only. Push member offsets are0 and64; the matrix is ColMajor/stride16, so
the declared MVP64 + tint16 interface is80B. The vertex module has exactly one
MatrixTimesVector and one backend Y-negation. The fragment module has no extended
math or discard instruction, consistent with the explicit tint-only profile.

| Stage | Bytes | SHA-256 |
| --- | ---: | --- |
| character_vs_main.spv |896 |`7ec723228300997fc19ed3b8fe85fb53c5d4033531a7fb7adf4609fb31019874` |
| character_fs_main.spv |684 |`1f2f9ebd71588d1a772ce757c130e2080f85d8fd25df5f77bb2e7d8d6b9e91ed` |

This verifies compiled arithmetic/interface structure, not Vulkan execution,
device validation, performance or original appearance.

## Evidence-only PNG transport follow-up

The first successful software CI receipt retained hashes and job-local PNG paths.
Those paths are unavailable to an independent cross-backend auditor after the
remote job ends. An evidence-only follow-up therefore embeds the already captured
actual encoded PNG bytes as `png_hex` in each image receipt, with `png_bytes` and
the unchanged PNG/RGBA hashes. This does not change sources, projection, control
selection, expected pixels, shader/data input, renderer behavior or criteria.

Each encoded PNG must be <=4096 bytes **before hex conversion**. All11 retained
phase images together must be <=45,056 encoded bytes. The original raw capture/
snapshot charge and3,036,864-byte bound remain unchanged. The receipt separately
reports actual `png_transport_bytes`, `total_evidence_bytes` (original charge plus
encoded PNG payloads), and `planned_evidence_bound`=3,081,920 bytes, still below
4MiB. Hex/JSON representation and metadata are not additional GPU readbacks.

The original pre-GPU manifest remains immutable. Root records a separate
evidence-only manifest/commit for this transport change. Actual rerun results are
reported by root; this source note does not claim that they have run.
