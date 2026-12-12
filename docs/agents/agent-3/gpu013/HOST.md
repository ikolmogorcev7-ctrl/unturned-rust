# GPU-013: test-only host recording and ownership

This is a source-level execution plan, not a GPU PASS or performance receipt.
Root runs builds and hardware/software tests after the independent CPU freeze.

## Accepted compute and exact buffer consumption

The host loads the existing `skin_probe_cs_main.spv` without copying or changing
skin arithmetic. Four compute storage descriptors retain the GPU012 ABI:
header16, palette64P, source vertices48N, output capacity1024*16. The header
remains separate storage, with no compute push constants.

The dynamic position buffer has both STORAGE_BUFFER and VERTEX_BUFFER usage.
Compute binding3 and graphics vertex binding0 use the same actual VkBuffer and
payload byte offset. Recording asserts equality when descriptors are written
and again before each indexed draw. Receipt fields include both handle hex
values, offsets and allocation identity. Position fetch is RGB32/stride16;
the graphics shader supplies geometric W=1 and ignores the wire pad.

After one dispatch the command stream contains an explicit buffer barrier:
COMPUTE_SHADER/SHADER_WRITE -> VERTEX_INPUT/VERTEX_ATTRIBUTE_READ. Then the
same position buffer feeds three indexed triangle-list draws. No position
readback, upload, buffer copy/replacement or further dispatch occurs between
compute and those draws. Indices are immutable UINT32; static UV/RGB uses a
separate binding1/stride32 buffer. Each draw uses instanceCount1/vertexOffset0.

## One resource set across A/B/A/B

Each scene owns eight buffers (header, palette, source, dynamic position,
static attributes, indices, graphics uniform, staging) and one color image.
All nine explicit VkDeviceMemory allocations are retained across four frames.
The device and two pipelines persist across scenes. The receipt counts queried
allocation sizes separately from payload and guard/alignment bytes; this is
not a driver memory/RSS bound.

Immutable header/source/static/index/uniform buffers are uploaded once. Each
frame waits the preceding signaled fence before updating the palette and
reinitializing output/staging sentinels. Positions retain GPU012 qNaN active
canary `7fc01234`, inactive byte `6b`, guards `a5`. Both storage and uniform
offsets satisfy queried alignment; alignment is capped at64KiB. Position/input
prefixes are >=64bytes and suffixes64bytes.

The64x64 RGBA32F attachment is reused for worldP, UV+depth and color. Every pass
clears[-17,-19,-23,-29], draws, transitions COLOR_ATTACHMENT->TRANSFER_SRC and
copies to its own tightly packed staging span. Every staging pass has64byte
prefix/suffix; pass stride65664, total196992. Across passes AND frames the
image transitions back from TRANSFER_SRC before the next color pass.

HOST dependencies cover compute, vertex/index/uniform and transfer users.
The final dependency covers compute output, prior vertex reads and transfer
writes before HOST read/write. Position/staging/input mapping and invalidation
occur only after all three draws/copies and fence completion. No GPU-derived
position ever supplies an expected value or replacement vertex upload.

Every frame verifies full input buffers including guards. A/A_repeat and
B/B_repeat compare full position capacity/guards, complete images, staging
guards and readonly input bytes. Frame output exposes actual guarded input
bytes and payload offsets for host-side negative controls; no deliberately
invalid GPU access or omitted barrier is used to test a checker.

A repeat mismatch returns all four actual frames with false repeat flags so
the parent can preserve both differing runs before failing acceptance. After
completed readback, a guard/input/validation failure emits bounded
`GPU013_HOST_FAILURE_JSON` manifest/chunk records before returning an error.
Those records contain actual guarded positions (prefix, active span, capacity
tail and suffix), guarded staging, all six guarded inputs and all three image
payloads, with resource identity, lengths and SHA-256. Chunks contain at most
1536 raw bytes; eleven payloads are each capped by the256KiB logical-buffer
bound. The successful path emits no additional failure data. A failed Vulkan
completion or failed memory mapping cannot be presented as a completed
readback and retains its explicit error instead.

## Capability and lifetime boundary

The selected queue must support GRAPHICS|COMPUTE on Vulkan1.1+. Before scene
allocation the host checks compute64/group16, four storage descriptors,
uniform/push/vertex/index/varying/framebuffer/viewport limits, descriptor
alignments, nine simultaneous allocations, RGBA32F attachment/transfer image
properties and RGB32/RG32 vertex-buffer format support. Subpixel precision>=8
and viewport bounds covering[0,64] are required. Queried properties and format
capability witnesses are retained in metadata; unsupported/validation absence
is failure, never a passing skip.

Core f32/u32 only; optional device features/extensions are not enabled. Explicit
Khronos validation and synchronization validation remain active through device
and instance teardown. Each mapped allocation uses RAII unmap; noncoherent
memory flushes/invalidates the whole allocation at offset0/WHOLE_SIZE. Actual
execution of that branch must be reported separately.

Partial initialization records handles immediately. A pending-submission owner
waits queue completion before referenced scene resources can drop on submit
errors/timeouts. Device loss allows destruction but sets sticky failure;
unknown idle errors abort before freeing potentially pending resources.

The complete raw output plan is checked by the parent before instance creation.
The host also caps4 scenes and charges4frames*(3*65536+16384) per scene before
its allocations: maximum3407872bytes<4MiB. Input rereads/guards/alignment and
actual allocations are separate charges. No original runtime, animation,
normal/tangent correctness, visual parity, speedup or FPS claim follows.
