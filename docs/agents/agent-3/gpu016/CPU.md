# GPU-016-B pure successful-allocation bookkeeping

Assigned base: `f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca`.
Contract: MATERIAL_ALLOCATION_BYTES_V1. This stage observes requested bytes of
successful explicit material allocations. It changes no material/character
budgets, renderer admission, source/native DTO, shader, upload or sampling math.

## Agreed numeric API and error boundary

The owner implementation in materials.rs supplies these crate-visible Copy values:

- `AllocationUsage { allocations:u32, bytes:u64 }`.
- `AllocationUsage::from_live_parts(is_live:bool,bytes:u64)` validates one actual
  handle/size pair. Null/zero is empty; nonnull/positive is one live allocation.
  Both null/nonzero and nonnull/zero return `AccountingInvariant`.
- `checked_add(self,other)` validates aggregate empty/nonempty pairs and checked
  u32 counts/u64 bytes; failures are separately `AllocationCountOverflow` and
  `AllocationBytesOverflow`, without wrap/saturation.
- `MaterialAllocationSummary::from_categories(geometry,texture_images,
  light_uniform,retained_staging)` keeps four independent categories.
  `resident_material=geometry+texture_images+light_uniform` and
  `tracked_material=resident_material+retained_staging`.

The Renderer readonly wrapper preserves the typed result directly:
`std::result::Result<Option<MaterialAllocationSummary>,AllocationAccountingError>`.
`map(...).transpose()` therefore needs no Box/error heap allocation. It returns
None when no MaterialScene owner exists. No Vulkan query, wait, allocation, lock,
upload, JSON/value construction or owner mutation belongs in this getter.

An all-zero pure summary is not a fake Renderer or evidence of None; the actual
legacy Renderer None result is checked by the separate tiny Vulkan harness.

## Eight new CPU tests

`material_memory_tests.rs` uses only numeric records and typed errors. No ash
Device, Renderer, Vulkan handle or allocation/free is fabricated. Tests cover:

1. Null0/live-positive, positive size1 and arbitrary u64 values, with both
   inconsistent handle/size pairs rejected.
2. Empty addition identity, several independent images, and invalid aggregate
   pairs rejected from either operand.
3. Independent overflow paths: maximum valid u32 count plus1 with representable
   bytes, and two representable counts whose u64 byte addition overflows.
   Exact last representable count/byte sums remain valid.
4. Geometry, three images and optional light kept separate, including the empty
   summary. The numeric example is geometry4096 +images512/1024/2048 +light320:
   resident five allocations/8000bytes. The320 test value is not LIGHT_BYTES288
   or a claimed driver requirement; queried allocation bytes are independent of
   logical payload bytes.
5. Two retained staging allocations256/768 add two allocations/1024bytes ONLY
   to tracked: seven allocations/9024bytes. Clearing staging after a modeled free
   preserves resident five/8000 and reduces tracked to exactly resident, once.
6. Every category rejects both inconsistent aggregate pairs. Both overflow
   classes propagate through resident construction AND tracked staging addition.
7. Pure numeric lifecycle: a requirements query or preallocation failure keeps
   the saved null/zero state; simulated success becomes live/requested-size;
   later numeric failure does not erase the successful record; completed modeled
   free/reset returns null/zero. Intermediate invalid pairs are rejected.
8. Copy value independence and explicit exclusion of separate main/depth/readback/
   legacy texture/character usage. No global total or double counting is inferred.

These tests prove helper arithmetic/state semantics, not an actual driver failure
or correct Vulkan call placement by themselves. Owner allocation/free inspection
and actual fresh requirements probes are separate evidence. u64::MAX cases test
arithmetic only; they do not claim that such an allocation can succeed on a GPU.

## Owner bookkeeping obligations and exclusions

The size source is the SAME VkMemoryRequirements.size passed to allocate_memory.
Publish it immediately after successful handle assignment, with no fallible step
between handle and size. If bind/map/descriptor construction then fails, the
partial owner retains its successful pair until existing cleanup. After actual
free_memory, reset both fields; do not zero bytes before free or hide stale bytes
by returning zero whenever the handle is null. Texture constructors already free
staging before successful return, so retained staging is then exactly empty.

Resident images count actual allocations, not image layers/mips/views/descriptors.
Geometry and optional light count once. Tracked counts must match the existing
live_memory_allocation_count getter. Renderer main/depth/readback/legacy texture
and character allocations are excluded even when those owners change on resize
or character replacement. Logical MaterialStats/TextureStats/LightStats remain
unchanged. No observed total is physical residency, VRAM heap budget, driver
overhead, global GPU footprint, RSS or a new allocation budget.

## Execution boundary

The delegated CPU author supplied eight tests and did not execute Cargo/GPU/Git
or edit existing production/character/engine files. Root coordinates actual test
commands, heads and results. Later GPU016 evidence is numeric-only: zero captures,
zero PNG, <=64KiB receipt, two tiny sequential material scenarios, saved values
compared against fresh queries of the SAME live buffer/image requirements.

Character BeforeAllocation injection checks material retention; it is not
material allocate/bind driver-failure proof. Real OOM/device-loss/unknown-idle
injection and physical noncoherent execution stay NOT RUN unless actually
performed. Existing owner cleanup behavior is not rewritten or newly certified.
No renderer pixel parity, original source/appearance or FPS claim follows.
