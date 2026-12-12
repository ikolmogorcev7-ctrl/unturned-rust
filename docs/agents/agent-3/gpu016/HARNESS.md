# GPU-016 Strategy B: successful material allocation bytes

Assignment base: `f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
This note describes the bounded harness and its checks before the first GPU run.
Actual hardware/software commands, test head, device/driver, receipt hashes and
outcomes belong in the parent agent's STATUS/receipt; this note is not a GPU pass
claim.

The new ignored test is
`renderer::material_memory_gpu_tests::material_allocation_bytes_match_live_requirements`.
It uses an isolated child process and the existing Renderer, device selection,
swapchain, material draw path and character API. The usual imported GPU test
entrypoint can select it. Builds and graphics runs remain parent-owned through
`tools/dev.ps1 -Agent 3`, with `-Gpu` for graphics. The child requests Khronos
validation and synchronization validation and checks both error and warning
counters through Renderer destruction. Missing required validation is not a pass.

## Independent successful-allocation check

Every lifecycle checkpoint obtains the typed saved
`Renderer::material_allocation_summary()` and the test-only
`material_allocation_requirements_for_test()`. The latter performs fresh Vulkan
buffer/image memory-requirement queries for the same live owned handles; its
reference sums do not read saved requested-size fields. The harness compares all
six `AllocationUsage { allocations, bytes }` fields exactly, then independently
forms checked scalar sums for resident allocations and bytes. It also compares
the material count to the existing owner count getter.

The expected category counts are authored from these tiny fixtures: geometry 1,
texture images 2, light uniform 0 for unlit and 1 for Lambert, and retained staging
0 after successful construction. Resident totals are therefore 3 and 4; tracked
equals resident. Byte values have no hard-coded cross-driver expectation: they
are the successful requested `VkMemoryRequirements.size` values, including the
implementation's requirements. The harness never treats logical payload length,
mapped range, image texel count, heap size, physical residency or VRAM as those
values. Renderer/depth/readback/legacy texture and character allocations are
excluded from the material summary.

Both profiles reuse the accepted authored `material_fixtures::input()` factory
without changing it. It has two 4-vertex/6-index primitives and two 2x2 RGBA8
textures. Equal dimensions/payloads still identify separate resources because
their explicit sRGB/linear encodings differ. One profile explicitly selects
unlit version 2; the other selects Lambert version 1 with authored unit +Z
normals and linear ambient RGB `[0.25, 0.25, 0.25]`, no directionals. No original
payload, guessed texture meaning or new material/shader behavior is involved.

## Lifecycle and isolation

The same 96x72 window is used sequentially for legacy None, unlit-v2 and Lambert
Renderer instances. Legacy returns `None` from both summary APIs. Each material
profile records these seven checkpoints:

1. `constructed`;
2. `character-installed`;
3. `character-drawn`;
4. `character-before-allocation-refused`;
5. `character-retry`;
6. `resized` at 128x96 after swapchain recreation and a successful draw;
7. `removed-material-only` after explicit finish/remove and a material-only draw.

The character is two 3-vertex/3-index meshes. Positions come from the existing
`engine::rig::PreparedSkin`/`SkinPalette`/`SkinOutput` path with two authored bone
translations. The harness does not implement skinning arithmetic. Installation,
successful drawing, resize and removal must leave every material allocation
category, texture/light residency handle, and geometry/texture/light upload
counter equal to the constructed baseline. Owner counts and character stats are
recorded separately so character allocations cannot silently enter the material
summary.

The one fault is the accepted character `BeforeAllocation(4)` hook during
replacement. It must report four attempts, three successful candidate
allocations, no successful installation, the previous installation count/stats
unchanged, and material saved/query values unchanged. Retrying must install a
fresh handle and draw successfully. This is a bounded host refusal check, not
driver OOM, bind/map failure, or a new material-constructor failure proof.

There are four noncapture successful-present phases per template, each bounded
to four draw attempts. The original APIs and shader paths perform all draws.
Capture is disabled at Renderer creation and every draw passes `None` for its
capture request. The test creates no screenshots, PNGs, raw buffer snapshots,
pixel oracle, new GPU shader or performance comparison.

## Receipt and stated limits

The child emits `GPU016_MATERIAL_MEMORY_JSON=` and optionally writes the same
JSON to the own-runtime `GPU016_RECEIPT_PATH`. Serialization is checked against
64 KiB before either emission; captures and PNG bytes are both exactly zero.
Each profile contains `template`, existing `device` metadata, immutable `world`
stats/residency, `baseline`, `stages`, the bounded
`character_host_refusal`, and four `draw_attempts` counts. Each stage contains
`phase`, `saved`, `direct_requirements`, `query_matches`,
`owner_count_breakdown` and `character_stats`. Top-level metadata includes
assignment `base`, runner-supplied `head`, LF-normalized hashes of unchanged
material/Lambert/character WGSL, legacy None evidence, post-drop validation
counters and explicit not-run items.

No assertion establishes device-loss/unknown-idle handling, a material driver
OOM/bind/map failure, a physical noncoherent branch, physical residency or total
device memory. The old material Drop idle-error policy remains outside this
task. Strategy A ownership/budget changes and failed material constructor
accounting are not claimed. No original Standard/lighting parity, frame-rate or
memory optimization claim follows from a successful observability test.

At source handoff the child had run no Cargo/GPU command and made no Git
mutation. The root agent owns all actual verification and the new draft PR.
