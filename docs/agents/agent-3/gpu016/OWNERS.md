# GPU-016 — successful material allocation bookkeeping

Assigned clean foundation base supplied by the coordinator:
`f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
Read GPU-016, MATERIAL_ALLOCATION_BYTES_V1 and current AGENTS instructions.
This checkpoint describes implementation/source review; the coordinator owns
Renderer integration and actual build/CPU/GPU execution results.

## Typed observations

`AllocationUsage { allocations: u32, bytes: u64 }` is a Copy value.
`from_live_parts(is_live, bytes)` accepts only null/zero or live/positive bytes;
null/nonzero and live/zero return `AccountingInvariant`. Aggregate `checked_add`
rejects inconsistent empty/nonempty pairs and checks count and byte sums,
returning `AllocationCountOverflow` or `AllocationBytesOverflow`. No wrapping,
saturation, hidden zeroing or fake device is involved.

`MaterialAllocationSummary::from_categories` receives geometry, texture images,
light uniform and retained staging. Resident material is the checked sum of the
first three; tracked material adds staging once. Renderer main/depth/readback,
legacy textures and character resources do not enter either total. The values
and normal owner getters contain no Vec, String, JSON or Vulkan handles. Serialize
derives are test-only; the production observation API is typed values.

`MaterialGpu::allocation_summary` reads the saved handle/byte pairs, iterates every
owned texture independently and includes optional light once. Leaf methods are
`Textures::allocation_usage` returning `TextureAllocationUsage { image,
retained_staging }` and `LightGpu::allocation_usage` returning one AllocationUsage.
Normal getters make no Vulkan call, allocation, wait, lock, mutation or upload.
The existing G015 live-allocation count getters are unchanged; successful checked
tracked count describes exactly the same non-null memory handles.

## Complete allocation/free audit

| Owner | Saved field | Assignment after allocation success | Reset after actual free |
| --- | --- | --- | --- |
| Material shared geometry | `memory_allocation_bytes` | `req.size`, immediately after `gpu.memory = allocate_memory(...) ?` | MaterialGpu Drop: free memory, then null handle and zero bytes |
| Texture array image | `image_allocation_bytes` | image `req.size`, immediately after successful `r.memory` assignment | Textures Drop: free image memory, then null handle and zero bytes |
| Texture temporary staging | `staging_allocation_bytes` | staging-buffer `req.size`, immediately after successful `r.staging_memory` assignment | Successful constructor and Drop both free staging memory before null/zero reset |
| Optional Lambert UBO | `memory_allocation_bytes` | `requirements.size`, immediately after successful `light.memory` assignment | LightGpu Drop: free memory, then null handle and zero bytes |

All four saved fields initialize to zero alongside null handles. Memory-type or
allocation errors leave the pair null/zero. No fallible operation is inserted
between successful handle assignment and its saved-size assignment; subsequent
bind/map/view/descriptor errors therefore leave the successful size owned until
the existing cleanup. Free order and existing wait behavior are unchanged.

All texture constructors share `from_rgba8_internal`. A successful transfer must
complete its existing queue wait before staging is freed/reset; the constructor
returns only after the remaining view/sampler/descriptors succeed. MaterialGpu
inserts a resource only after that return. Thus successful material summaries
have retained staging zero, while a still-owned partial staging allocation is
represented correctly by the checked pair. No failed constructor publishes a
successful MaterialGpu summary.

Source: [materials.rs](../../../../crates/client/src/renderer/materials.rs),
[textures.rs](../../../../crates/client/src/renderer/textures.rs),
[lighting.rs](../../../../crates/client/src/renderer/lighting.rs).

## Independent requirements probes

Test-only `MaterialGpu::queried_allocation_summary` uses fresh
`get_buffer_memory_requirements` for the same live shared geometry buffer and
delegates to test-only leaf queries. Textures query image requirements for their
live image and buffer requirements for any live staging. LightGpu queries its
same live uniform buffer. Each probe checks the memory handle and associated
resource handle before querying; absent memory contributes zero. They read no
new saved allocation-size field, no logical payload statistic and no fixed
driver size. Saved and re-queried numeric summaries can therefore be compared
without treating new bookkeeping as its own size reference.

The pure summary aggregation helper is shared deliberately; independent CPU
category/overflow tests verify that arithmetic separately. Direct Vulkan queries
prove requested requirements for these ordinary owners, not physical residency,
free heap budget, driver overhead, total GPU memory, RGBA parity or performance.
One array image includes all layers and mips; one geometry allocation includes
both vertex and index payload; one UBO includes all supported directional records.
Existing MaterialStats/TextureStats/LightStats retain their logical meanings.

## Preservation and verification limits

No allocation size, number, buffer/image creation, rendering, shader, sampler,
light formula, transfer, synchronization, admission limit or budget is changed.
Only size initialization/assignment/reset, typed helpers/getters and test-only
requirements queries were added to the three owned implementation files.
G014/G015 backend, tests, fixtures and notes are untouched. No new capture/PNG.

This delegate ran no Cargo, GPU or Git commands and did not access originals.
Source review covered all four allocation sites and five free paths (staging has
both successful-release and Drop paths). Coordinator CPU/GPU checks remain to be
reported from actual execution. Pure state transitions and the existing character
BeforeAllocation fault do not prove material driver allocate/bind failure. Driver
OOM, device loss, unknown-idle injection and physical noncoherent execution are
NOT RUN here. Existing Drop ignores its idle result; this task preserves that
behavior and makes no new safety or rollback claim for those error paths.
