# GPU-015 CPU admission and allocation checks

Assigned base: `cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
Contract: `CHARACTER_MATERIAL_DRAW_V1`; accepted GPU014 API/backend/evidence remain
unchanged. This task adds explicit material composition rather than changing V1.

## Agreed private production helpers

Root owns these small pure functions in renderer.rs:

- `CharacterProfile::{Legacy,Material}` is a private Copy discriminator.
- `validate_character_profile(profile,has_material,has_legacy_geometry)` checks the
  same typed profile admission used by the shared install/draw paths.
- `checked_live_allocation_count(parts:&[u32])->Result<u32>` checked-sums actual
  owner counts supplied by narrow readonly getters.
- `check_allocation_allowance(live,additional,maximum)->Result<u32>` checks the
  prospective total and rejects overflow or totals above the physical limit.
  Exact capacity is legal; a subsequent allocation is not.

The new CPU tests are confined to `character_material_tests.rs`. No Vulkan
objects/Renderer are fabricated and no old character type, profile field,
shader, fixture or test is added/modified. Plan/Handle/borrowed Frame are reused.

## Explicit profile matrix

| Renderer | Requested character profile | Optional legacy geometry | CPU admission |
| --- | --- | --- | --- |
| Legacy | Legacy | absent/present | accept |
| Material | Legacy | absent/present | reject: preserved V1 |
| Legacy | Material | absent/present | reject: reverse profile |
| Material | Material | absent | accept: new API |
| Material | Material | present | reject: unsupported triple combination |

Install passes no legacy geometry. New material draw structurally accepts none.
The install guard must execute before counters/fence/fault consumption/candidate
work. The draw guard must execute before full frame/camera checks/acquire/write.
Pure helper tests prove their admission matrix, not the call order by themselves;
the actual wrapper ordering and pending-fault preservation require the root
integration review/GPU test. No-character draw carries None and remains unchanged.

## Actual allocation categories and arithmetic

The generic sum counts actual VkDeviceMemory allocations, not materials, views,
samplers, descriptors, command objects or WSI-owned swapchain images. The readonly
owners must report Renderer main/depth/readback/legacy texture, shared material
geometry, EACH resident material image and optional light UBO. Texture staging
must have completed and been freed before the public install boundary.

CPU cases include legacy3/4 allocations without/with capture; unlit with two
resources5; Lambert with three resources7; and64material images +geometry +light
=66material allocations, or68with depth/readback. Adding4old +4candidate character
allocations gives76prospective live allocations. These are explicit synthetic
owner counts for arithmetic tests, not measurements of a created device.

The tests cover all-zero/empty sums, multiple resources, no-character recreate
allowance, old/candidate overlap, exact capacity, one beyond capacity, and u32
overflow in both sums and prospective additions. `live==max` plus one requested
allocation fails. `u32::MAX-1 +1` is representable; `u32::MAX +1` fails before a
caller may allocate. No real OOM/device-limit failure is injected by these tests.

Character V1 memory/geometry limits remain unchanged: up to4resident buffers,
2400512logical bytes/32MiB explicit allocations, old+candidate8buffers/
4801024logical bytes/64MiB, each requirement<=8MiB. Those existing backend checks
are not reimplemented here. Material logical payloads and physical queried
allocation sizes remain distinct; neither is driver RSS.

## Existing identity guard

New tests call the existing internal CPU marker constructor to demonstrate that
a shallow-cloned handle shares one installation, while reinstalling the same
Plan Arc, another renderer marker or equal plan contents produces fresh identities.
The same borrowed Frame validates only against its exact installed marker.
Equal32-byte generation/counts/revision are not source authentication. No Vulkan
device references are held by these handles; real foreign/removed/stale/profile
calls and resource retention are checked separately by the new GPU integration.

## Execution and next checks

The delegated CPU author supplied five tests and did not run Cargo/GPU/Git or
modify production renderer helpers. Root records actual coordinated commands,
tested heads and PASS/NOT RUN in its STATUS/receipts. Before first GPU, the GPU
test author and independent review must agree tiny f64 projection/coverage/sRGB
controls, RGB<=2, alpha255/clear exact, <=8capture requests/backend and <=4MiB
raw+snapshot+encoded evidence across both unlit and Lambert runs. No new massive
conditioning project or original material/frame/pose/parity claim follows.

## Independent tiny pre-GPU calculation

An independent Node6 scalar f64 calculation, using only the GPU test author's
declared source corners/translations/model rows, confirmed the proposed96x72
composition before any GPU015 readback. Source literal coordinates were first
quantized to f32; expected world/projection/color calculations used f64. Camera
eye(0,0,6), RH65deg, near0.05/far300 and positive viewport with one clip-Y flip.
Only each quad's outer edges define its coverage band; the two triangles within
each quad share the same positions and constant color.

Independently checked safe candidate centers (the producer freezes its actual
selection before execution):

| Control | PoseA pixel | PoseB pixel |
| --- | --- | --- |
| Clear | (2,2) | (2,2) |
| Side material | (10,33) | (10,33) |
| Front material over body | (27,26) | (34,26) |
| Body0 in front of far world | (48,28) | (45,25) |
| Body1 visible | (62,26) | (67,26) |
| Visible pose change | (58,27) | (58,27) |

All six categories exist in both poses. All nine pixels of each3x3 neighborhood
keep the same independent nearest-surface classification. Candidate center
outer-edge distances are at least3.012235522382234px for covered controls. The
pose-change center has margin3.247642533706204px in BOTH poses: body1 inA changes
to the nearer body0 inB. This makes stale pose reuse visibly distinguishable.

Standard linear-to-sRGB with final nearest-u8 rounding gives these independently
confirmed opaque colors. Normalized linear texture bytes are used; no sRGB
texture decode or shader output supplies expected values.

| Explicit source | Unlit-v2 RGB | Lambert ambient0.5 RGB |
| --- | --- | --- |
| Far world texture(32,64,192) | (99,137,225) | (71,99,165) |
| Front world texture(192,64,32) | (225,137,99) | (165,99,71) |
| Side world texture(64,192,32) | (137,225,99) | (99,165,71) |
| Body0 linear tint(.0625,.125,.5) | (71,99,188) | (71,99,188) |
| Body1 linear tint(.5,.0625,.125) | (188,71,99) | (188,71,99) |

The body remains its existing unlit diagnostic pipeline in both profiles. The
material-only capture instead uses only world quads for nearest-surface selection;
the next combined capture must restore body visibility and bind both states.
Alpha remains255; the predefined clear color is exact; RGB allowance remains2.
Lambert's existing `v2 = lambert || version==TEMPLATE_VERSION_V2` intentionally
admits the2x1/1x2/3x1 textures. Distinct dimensions retain three actual resources;
constant-color mip payloads total40bytes. No old material backend change is needed.

These are pre-GPU calculation results, not a graphics execution claim. A scripted
full-image/3x3 actual audit is separate and will use only GPU015-owned notes/helpers.
