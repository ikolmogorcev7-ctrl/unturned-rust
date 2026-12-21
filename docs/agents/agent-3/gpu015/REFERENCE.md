# GPU015 small material / character integration reference

Assigned base:
`cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
Authority: [CHARACTER_MATERIAL_DRAW_V1](../../../contracts/CHARACTER_MATERIAL_DRAW_V1.md).
The new test uses existing normal Renderer, MaterialScene and CharacterPlan/Frame
APIs. G014 tests/backend/ABI/shaders and their captured semantics remain unchanged.
This is authored native diagnostic data, not original appearance, source admission,
normal/tangent deformation, GPU skinning, speed or FPS evidence.

## Authored data and independent calculation

Camera is native eye=(0,0,6), target=(0,0,0), upY, existing65deg RH projection,
near.05/far300. The independent f64 reference uses W=6-world.z and F=1/tan(65deg/2):

```text
x_pixel = width/2  + F*height/2 * world.x/W
y_pixel = height/2 - F*height/2 * world.y/W
depth   = 300/299.95 - (300*.05/299.95)/W
```

No production camera helper, shader, screenshot or GPU position supplies expected
values. Four source quad corners are(-1.6,-1.4,0), (1.6,-1.4,0), (1.6,1.4,0),
(-1.6,1.4,0), authored as f32. Mesh0 has4 vertices and indices[2,0,1,2,3,0].
Mesh1 has5 vertices, corner0 at slot4, other corners at1/2/3, unreferenced
vertex0=(0,0,0), and indices[4,1,2,4,2,3].

Existing native Skeleton/Pose/SkinBinding/SkinPalette/PreparedSkin produce two
SkinOutputs per mesh. Influence0 has weight1 and slot0; ignored slots65535 have
weights+0/-0/+0. Bone X translation A/B is[-.25,.625] for mesh0 and[.125,.625]
for mesh1. The expected calculation independently uses source+declared translation
in f64; all CPU actual positions are separately checked before Renderer use.
Draws borrow SkinOutput::positions() directly. Both poses deliberately reuse the
same instance_revision7, proving that it does not suppress valid position uploads.

Explicit model rows are:

```text
mesh0 [1,.125,0,-.75]   mesh1 [.875,0,0,1]
      [0,1,0,0]              [.125,.875,0,.125]
      [0,0,1,.5]             [0,0,1,-.5]
      [0,0,0,1]              [0,0,0,1]
```

Character tints are[.0625,.125,.5,1] and[.5,.0625,.125,1], independently encoded
to[71,99,188,255] and[188,71,99,255]. The opaque32-byte generation is all0x15,
evidence only; the same Arc<Plan> is reused across contexts/installations to make
foreign/stale identity checks discriminate actual resource markers.

Three authored MaterialScene quads are drawn first in this order:

| Primitive | X bounds | Y bounds | Z | Constant RGBA8 linear-data texel | Dimensions |
| --- | --- | --- | ---: | --- | --- |
| Far world |[-3.25,3.25] |[-2,2] |-1.5 |[32,64,192,255] |2x1 |
| Front world |[-2,-.5] |[-1,1] |1.5 |[192,64,32,255] |1x2 |
| Side resource |[-4.4,-3.1] |[-.65,.65] |0 |[64,192,32,255] |3x1 |

All texture pixels repeat the declared texel; tint is explicit[1,1,1,1], UV=.5,
nearest min/mag with no mip sampling, clamp edges, anisotropy1 and bias0. Each
resource's complete existing mip chain is still uploaded. Dimensions force three
distinct resources and40 total logical mip bytes. Every state is explicitly
authored opaque/depth-LEQUAL/depth-write/back-cull, matching the existing template.

One sequential Renderer uses unlit-v2. Another uses Lambert version1, ambient
[.5,.5,.5], no directionals and explicit unit+Z normals. Existing Lambert policy
inherits rectangular/v2 sampling (`lambert || version==2`); its shader/math is not
changed. This creates one real LightGpu allocation and halves material RGB while
character diagnostic tint remains unlit. Expected sRGB colors are:

| Surface | Unlit-v2 | Lambert |
| --- | --- | --- |
| Far world |[99,137,225,255] |[71,99,165,255] |
| Front world |[225,137,99,255] |[165,99,71,255] |
| Side |[137,225,99,255] |[99,165,71,255] |

Encoding is12.92*x at x<=.0031308, otherwise1.055*x^(1/2.4)-.055, rounded to8 bits.
**Fixed covered RGB tolerance is2 levels/channel; alpha is exactly255.** Clear is
exactly[162,203,230,255] from existing linear clear[.36,.60,.79,1].

## Fixed small pixel set before first GPU

All captured images are96x72. The following pixel centers were independently
checked by the separate numeric agent's author Node calculation before GPU:

| Control | Pose A | Pose B |
| --- | --- | --- |
| Clear |[2,2] |[2,2] |
| Side material |[10,33] |[10,33] |
| Material front over body |[27,26] |[34,26] |
| Body0 in front of far material |[48,28] |[45,25] |
| Body1 |[62,26] |[67,26] |
| Visible pose change |[58,27] |[58,27] |

The local f64 reference verifies convex-quad coverage, nearest depth and at least
3px distance from every authored outer edge. It checks all3x3 neighbors with the
fixed colors. The separate calculation confirmed all neighbors retain visibility;
minimum center margins are approximately3.012..3.622px, with much larger clear
margin. The pose-change point changes visible body1 -> body0, not merely a hidden
coverage bit. Material-only expectations omit both character polygons but use
the same pixel set, detecting accidental implicit body rendering.

The ordinary new CPU test validates the complete new DTO inputs, fixed color
goldens and every declared control before Vulkan. This intentionally stays a tiny
integration smoke calculation, not another conditioning/frozen-megabyte project.

## Lifecycle and exact capture plan

One ignored isolated Winit child exercises the existing Renderer APIs. A short
legacy Renderer first rejects the new material methods, still draws through V1,
then returns a metadata-only handle after remove/drop for a foreign-handle check.
Both material templates then run sequentially on the same window, each with:

1. Combined A capture at96x72.
2. Combined B capture at96x72.
3. Material-only B-view capture at96x72 with character still installed.
4. Combined A-repeat capture at96x72 after a bounded noncapture128x96 resize/draw
   and restore96x72. Full RGBA and encoded PNG hashes must equal initial A.

There are **exactly8 capture requests across both templates**. Noncapture settle
attempts are bounded to4; capture has no spare retry slot. A failed capture
presentation is an explicit test failure. PNGs are kept locally and embedded as
bounded PNG hex in the D receipt from the start, enabling independent CI audit.

Between captures, the test separately checks last-position Frame constructor
rejection and Renderer camera/profile/foreign rejection with complete snapshot
retention. A pending last-allocation fault survives rejected V1 install; the next
correct material install sees allocation4 failure, retains the old owner, and a
valid retry mints a fresh marker. Old/reinstalled/removed handles reject. Snapshot
guards/position/index payloads and successful counters stay unchanged on CPU
rejection. Shader/driver failure is not claimed to have GPU-wide rollback.

Material geometry/textures/light stats and resource generations remain unchanged
through interleaving, replacement and both resize operations. Character geometry/
index identities remain resident through resize. Read-only actual allocation
breakdowns verify material4 (shared geometry+3 images) or5 (plus LightGpu), not a
single boolean material count; selected Renderer and character allocations are
added separately. Fault prospective device count includes all old/candidate and
material owners. Texture staging is absent at the installation boundary. Removal
then leaves material-only noncapture draw functional. Validation/error/warning/
cleanup-device-loss checks extend through all context drops.

## Evidence bounds and status

Character payload is9*12 position bytes +12*4 index bytes; four buffers'64-byte
prefix/suffix guards give **668B per full snapshot**. At most40 snapshots are
charged before reading. Eight captures reserve up to128x96x4 each; each encoded
PNG is capped at4096 before allocation/read/hex conversion. The conservative
combined bound is:

```text
8*128*96*4 +40*668 +8*4096 =452704B <4MiB
```

Actual raw capture+snapshot bytes, encoded bytes, capture requests and snapshot
count are reported separately. Driver memory/RSS and CPU receipt metadata are
not mislabeled as this readback budget. Source WGSL hashes normalize LF; all six
existing character/material/Lambert compiled-stage hashes are recorded unchanged.

At source handoff the separate author Node color/coverage check ran. This worker
has run no Cargo/GPU/Git commands; actual CPU/hardware/software results belong to
the root command receipts. Fixed inputs, masks and criteria will not be fitted
to GPU readback. Original frame/pose/effectiveHumanClothes, normal/tangent,
animation, publication and GPU005 remain separate root work.
