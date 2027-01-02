# GPU-015 — actual live material allocation getters

Assigned clean foundation base supplied by the coordinator:
`cf3ce660121107ba3b3d8a778cb99e99d98b4cdc9e920f9ddbcf5c3b6a92b04a`.
This checkpoint is a source audit and narrow implementation; the coordinator
owns Renderer routing/accounting integration and all build/CPU/GPU execution.

## Getter boundary

- `Textures::live_memory_allocation_count(&self) -> u32` counts its non-null
  image-memory handle and defensively counts a still-live staging-memory handle.
  The two boolean terms each contribute zero or one; their sum is bounded by two.
  A successfully returned resident texture has no staging allocation and
  contributes one image allocation. Layers/mip levels do not add separate memory
  handles: the constructor binds one allocation to its single array image.
- `LightGpu::live_memory_allocation_count(&self) -> u32` counts its non-null
  uniform-memory handle, contributing zero or one regardless of directional count.
- `MaterialGpu::live_memory_allocation_count(&self) -> Result<u32>` starts with
  its non-null shared vertex/index memory, adds every owned `Textures` getter,
  then its optional `LightGpu` getter. Every aggregate addition is checked.
  Geometry shares one VkBuffer/allocation; index offset is not another allocation.

The getters expose counts only. They borrow owners immutably, make no Vulkan
calls, create no resource or valid-path heap allocation, perform no waits and do
not mutate uploads, handles or statistics. Existing upload/record/drop functions,
sampling/mips, material/light semantics and shaders are unchanged.

Source: [MaterialGpu](../../../../crates/client/src/renderer/materials.rs),
[Textures](../../../../crates/client/src/renderer/textures.rs),
[LightGpu](../../../../crates/client/src/renderer/lighting.rs). The exact getter
name is shared intentionally so Renderer can combine the existing owners without
opening private memory handles or duplicating resource-layout assumptions.

## Why texture staging is absent at character installation

All texture entry points (`new`/`new_with_encoding`, `from_rgba8`,
`from_rgba8_nearest` and `from_rgba8_sampled`) reach the same private
`Textures::from_rgba8_internal` constructor. On its successful path:

1. It allocates image memory and separate temporary staging memory.
2. It records/submits the transfer and requires `queue_wait_idle` to succeed.
3. It destroys the staging buffer, frees staging memory and resets both handles
   to null; it also destroys/resets the temporary command pool.
4. It finishes image-view/sampler/descriptors before returning `Ok(r)`.

`MaterialGpu::new` inserts each resource only after that constructor returns
successfully. It then allocates/binds/uploads its one shared geometry buffer
before publishing `Ok(gpu)`. Optional `LightGpu::new` likewise completes its
single UBO allocation and upload before publishing its owner. Therefore no
successfully installed renderer resource can retain the texture staging used by
these constructors. An error path does not publish an installed resource; this
audit does not introduce or claim a change to existing failure cleanup behavior.
The defensive staging term still prevents a silent undercount if a future owner
retains such a handle.

At the existing limit of64 material texture resources, a complete unlit owner
has at most65 explicit allocations and Lambert at most66 (one shared geometry,
64 image memories, and optional one light UBO). These are bounds, not getter
results: actual counts depend on non-null handles. With N completed resources,
the corresponding complete owners contribute1+N or2+N. Views, descriptor objects,
samplers and swapchain-owned images are not explicit VkDeviceMemory allocations.
The resource limit is the existing `MAX_RESOURCES` check in material preparation.

## Renderer integration and byte limits

Renderer must separately include every other actual live owner: main vertex
memory, current depth/readback memory and any legacy `Textures`, then the checked
material result and existing old/candidate character accounting. Its integration
must use checked sums and remaining device allocation-count allowance before each
character allocation and each depth/readback allocation during recreation. The
getters create no profile admission rule and do not weaken the frozen legacy
MaterialScene rejection.

These existing material/texture/light owners do not retain their driver memory
requirement sizes in a queryable field. Their logical vertex/index, mip/upload and
UBO byte statistics are not actual allocation bytes or VRAM/RSS measurements.
GPU-015 therefore exposes exact allocation counts without inventing allocation
sizes. Driver internal allocations and allocator overhead remain excluded.

## Checks and boundaries at this checkpoint

Read assignment/contract and audited successful constructor/ownership paths.
Only three getter hunks and this note were changed by this delegate. No Cargo,
GPU or Git commands were run; no original data was read or written. Renderer
integration, pure checked-count/admission tests and hardware/software Vulkan
measurements remain for the coordinator and are not claimed as passed here.
