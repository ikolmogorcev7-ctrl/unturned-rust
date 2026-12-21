# GPU-014 retained resource owner

Assigned foundation base:
`b3adff19b86dd91468d451a2975d70b17693cc68a3af60e67eda6192923fb6df`.

Source implementation only at this checkpoint; build/GPU execution belongs to
the coordinating parent. No measured correctness or performance result is implied.

`CharacterGpu` is an optional child of the existing production DeviceContext.
The context still requests Vulkan1.0, selects GRAPHICS+present and retains its
existing features. This path consumes CPU-deformed mesh-local positions; it does
not reuse the GPU013 compute device or claim GPU skinning/original appearance.

Each mesh owns one persistent position buffer and one immutable index buffer.
Both have64-byte `a5` prefix/suffix guards. The position payload is stride12 and
the index payload is UINT32. Indices upload once at successful installation.
Initial mapped writes fill the logical span then replace the payload, so their
explicit host byte charge is logical+payload; no packing/staging allocation is
made. Per-frame position copies go directly from borrowed slices to retained
mapped memory. Their temporary push data and barriers are fixed stack arrays.
`transient_geometry_heap_packing_bytes=0` refers to geometry packing only. During
pipeline installation/recreation, `read_spv` temporarily allocates two shader-code
vectors; `pipeline_build_transient_spirv_bytes` records their actual combined
capacity in bytes. Those vectors are dropped before construction returns and
never allocated per frame.

The parent supplies an exact count of every other live explicit allocation on
the same context, plus the old character allocation/logical totals. Before EACH
candidate allocation the owner checks the actual driver requirement against8MiB,
the selected compatible heap, remaining maxMemoryAllocationCount and the steady
and transactional count/byte limits. Core maintenance3 maximum-allocation-size
queries are unavailable under the preserved Vulkan1.0 instance without additional
extensions; capabilities record `None` explicitly. Real vkAllocateMemory failures
remain fallible. Heap capacity is not claimed to be free VRAM or an RSS bound.

Candidate resources are local RAII owners and never submitted. A fresh resource
handle is minted only after all buffers, initial maps and the pipeline succeed.
The controlled test fault before allocation4 records three created candidate
allocations: actual old+candidate peak7, prospective peak8. A successful two-mesh
replacement can reach actual peak8. Neither failure path changes the old owner's
handles, bytes or successful counters. Every partial owner destroys its own buffer
before freeing memory; shader modules and partial pipeline creation are guarded.
The fourth unbound VkBuffer already exists while querying its memory requirement:
that controlled failure therefore reaches8 actual VkBuffer objects but7 actual
VkDeviceMemory allocations. Separate report fields record both object and
allocation peaks; the prospective allocation count remains8.
`candidate_buffer_logical_bytes` and
`peak_old_plus_candidate_buffer_logical_bytes` count every successfully created
VkBuffer immediately after creation, including that final unbound object. Their
checked candidate/old+candidate sums must fit2400512/4801024bytes BEFORE creation.
Separate `candidate_allocation_backed_logical_bytes` and
`peak_old_plus_candidate_allocation_backed_logical_bytes` advance only after
vkAllocateMemory succeeds. Prospective allocation totals remain separate and
unchanged; a failed last allocation therefore includes all four candidate buffer
sizes in the buffer-object logical peak, but only three in the allocation-backed
logical peak.

All frame inputs and future counters are checked before the first map; the parent
also validates before acquiring a swapchain image. The parent's existing preceding
fence proves GPU reads completed before updates/replacement. A HOST_WRITE to
VERTEX_INPUT dependency covers vertex/index reads outside the render pass. No
per-frame device idle is introduced. Map owners always unmap; compatible coherent
memory is preferred, while noncoherent maps flush/invalidate the whole allocation
at offset0/WHOLE_SIZE. GPU/map errors are explicit, without a GPU-wide rollback claim.

The independent character pipeline uses SRGB RGBA8/BGRA8, position-only RGB32,
MVP64+linear tint16 push bytes, depth test/write LEQUAL, sample1, CullNone and no
blending. Naga's existing default clip-Y flip and positive viewport are unchanged.
No gamma operation is added in WGSL. The pipeline/layout are explicitly released
before their render pass; resize recreates them while retaining geometry/index
residency. Failed recreation leaves the optional pipeline unavailable.

Stats distinguish successful host uploads, queue submissions and fence-confirmed
completion. Test-only snapshots require submitted==completed and expose guarded
bytes, exact buffer/allocation identities, offsets, actual allocations and memory
coherence; their vectors never enter ordinary frame rendering. The parent must
drop this child before DeviceContext and stop unknown-completion cleanup before
any submitted resource can be freed.
