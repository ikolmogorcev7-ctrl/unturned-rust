# GPU_SKIN_POSITIONS_V1 — controlled Vulkan position skinning

Root-owned contract for assigned GPU-012, after accepted GPU-011/INT010.
Code prerequisite `59415a2e85e5749a39f4168ba8bd6bf16de4c67fe2f36f3bfa77de3ff20c7218`.
The published assignment and ownership policy activate the worker task.
No new shared Rust codec/oracle is implemented or promised here; the worker
implements the new private test-only protocol described below.

## Scope and ownership

This is a bounded, synthetic, test-only compute interop with the accepted
`engine::rig` position kernel. Inputs are explicitly validated native values.
It introduces no production scene/cache DTO, asset decoder, source-pose adapter,
normal/tangent deformation, character graphics pipeline or animation evaluator.
No original Unity/runtime/golden equivalence or performance claim follows.

Root owns this contract, its numerical policy and acceptance review. Agent3
implements the NEW PRIVATE test-only manual byte codec, raw-input validation,
independent scalar f64 oracle, synthetic fixtures, WGSL compute shader, Vulkan
harness, thin test registration and GPU receipts in `skin_probe_gpu/` and its
thin module/shader wrappers. Agent3 freezes and root reviews those new artifacts
against this contract. The existing root-owned BRDF codecs/oracles/fixtures are
unchanged. Existing `engine::rig` APIs are sufficient; do not extend or edit them.
Source pose/binding/assets conversion and generation identity remain root work.
There is no dependency on an unimplemented shared/root skin codec. If an actual
need to change a shared/root API arises, submit a concrete proposal and stop only
that dependent work until the lead supplies a prerequisite; prefer this bounded
private ABI without introducing such a dependency.

Native input and output positions are renderer mesh-local. Each palette entry
is an already evaluated, validated native `engine::rig::Affine`, obtained through
`SkinPalette::matrices()?` and each entry's `Affine::to_cols()`. Palette order is
explicit and preserved.
No further renderer/world/rootBone transform or Unity/native reflection occurs.

For four influence lanes in the supplied order:

`out.xyz = sum_i(weight_i * (palette[index_i] * vec4(position.xyz, 1)).xyz)`.

Skip an exactly zero weight BEFORE any palette indexing/loading. Do not use an
eager `select` or multiply-by-zero as an out-of-range access guard. Preserve
weights and indices; no clamp, renormalization, synthetic weight1, reordering,
projective divide or normal-matrix operation is permitted. Position padding is
not homogeneous W. The geometric W is implicitly one; output padding is +0.

## Byte ABI and logical bounds

Version1 uses little-endian 32-bit words. Encode/decode each word explicitly;
do not upload Rust struct memory or rely on Rust layout/alignment/unsafe casts.
One descriptor set, compute stage only, with four STORAGE_BUFFER bindings:

| Binding | Access | Payload | Exact descriptor range |
| --- | --- | --- | --- |
| 0 | readonly | Separate 16-byte header | 16 bytes |
| 1 | readonly | Column-major f32 palette, stride64 | palette_count * 64 |
| 2 | readonly | Vertex records, stride48 | vertex_count * 48 |
| 3 | read/write | Position output, stride16; capacity1024 | 1024 * 16 |

The header is a SEPARATE storage buffer, not push constants and not a prefix
inside another descriptor. Its offsets are 0:version=1, 4:vertex_count,
8:palette_count, 12:reserved=0, all u32LE. Counts are 1..1024 vertices and
1..256 palette entries. The fixed output capacity1024 is not another wire field.

Each palette record is sixteen f32LE values, four columns of a mat4x4 at
offsets0/16/32/48. Each vertex is:

| Byte offset | Words | Meaning |
| --- | --- | --- |
| 0 | f32 x,y,z,+0 | Position; fourth word must be canonical 0x00000000 |
| 16 | u32 i0,i1,i2,i3 | Zero-extended u16 palette indices |
| 32 | f32 w0,w1,w2,w3 | Authored weights, unchanged |

Output records are f32LE x,y,z,+0; the fourth word must be 0x00000000.
Active xyz must be zero or normal finite f32; reject nonzero subnormals.
Active xyz signed zero is allowed. Matrix zeros and zero weights may have
either sign as accepted by the existing native API; do not canonicalize them.
Every raw index must be <=65535, including zero-weight lanes. Positive weights
require index < palette_count; zero weights may use 65535 and are ignored.

Every weight is finite and in [0,1]. Sum the four transmitted f32 weights in
f64 and require abs(sum-1) <= 1e-4. Never alter weights to satisfy the check.
All positions and matrix components are finite. `Affine::from_cols` must accept
each matrix: numerically exact bottom row [0,0,0,1], invertible, finite inverse.
Do not introduce a projective-row epsilon or silently repair malformed input.

Input header and all payload lengths are exact; reject missing/trailing bytes,
invalid version/reserved/padding, count/index/stride mismatch and checked-product
overflow before Vulkan allocation. The raw codec validates the complete bounded
input before retaining geometry/output arrays; it invokes no Vulkan API.

Maximum payloads per dispatch: header16, palette16384, vertices49152,
output-capacity16384 bytes; total81936 bytes, before guards/alignment. At most16
distinct fixtures, each rendered twice; aggregate raw full-capacity readback
including repeats <=4MiB. Validate the planned complete execution before creating
the Vulkan instance. Charge logical, guard/alignment and actual allocation bytes
separately; none of these numbers bounds driver-internal allocations or RSS.

## Numerical domain frozen before GPU

GPU-012 intentionally tests a well-scaled subset of the native CPU API. These
additional bounds apply to final quantized f32 values, not their author literals:

| Field | Allowed magnitude |
| --- | --- |
| Position xyz | zero, or 2^-12 <= abs(value) <= 64 |
| Upper-left matrix3x3 | zero, or 2^-12 <= abs(value) <= 16 |
| Matrix translation xyz | zero, or 2^-12 <= abs(value) <= 64 |
| Positive weight | 2^-16 <= value <= 1 |

The affine bottom row remains exactly [0,0,0,1]. Each palette matrix is validated
individually; a singular weighted blend is allowed because only positions are
computed. Negative scale, invertible shear, signed coordinates and cancellation
are valid within this domain. Zero/nonzero classifications use the actual f32
values. Finite values outside this envelope fail as out-of-domain before GPU;
they do not expand this calibration into a full-range f32 guarantee.

All relevant products, affine partial sums, weighted results and accumulations
must be finite normal f32 or exact zero. No overflow, nonzero subnormal input,
intermediate or output, underflow/FTZ dependence or relaxed approximate arithmetic
is part of this slice. The private CPU preflight checks the declared schedule
and derives the frozen cases so these restrictions hold, including permitted FMA
contraction. Do not merely check that the final result or S is finite: m*x can
overflow before a small weight is applied. Publish the exact domain constants,
per-case observed input/S/intermediate ranges and scope limits in the CPU freeze.
The envelope also provides a subnormal exclusion argument: bounded nonzero
position/matrix/translation f32 values are multiples of2^-35 and weights of2^-39.
Expanded weighted terms and cancellation sums lie on a2^-109 lattice, above the
minimum normal f32 magnitude2^-126; multiply/add/FMA rounding does not introduce
smaller nonzero values here. Keep executable zero-or-normal preflight checks too.

## Independent expected values and fixed criterion

Build synthetic native engine fixtures through existing Skeleton/Pose/Binding/
Palette APIs. Capture the final palette f32 words actually uploaded. The oracle
then widens those exact matrix/position/weight words to f64 and independently
evaluates each scalar coordinate; it does not call glam transform_point, the
engine deformation kernel, WGSL, SPIR-V, another GPU probe or GPU output to
produce expected values. Hand-computable independent cases anchor layout and
semantics; engine CPU deformation is an additional crosscheck, not the oracle.

For coordinate c, using the same quantized input words and only active lanes:

`S_c = sum_i(abs(w_i) * (abs(M_i[c,0]*x) + abs(M_i[c,1]*y)`
`      + abs(M_i[c,2]*z) + abs(M_i[c,3])))`.

All terms in S are evaluated independently in f64 before cancellation; do not
replace S with abs(expected), an already combined matrix or actual GPU values.
Under the domain above S_c <= 12544; using sum(weights)<=1.0001 gives the tighter
bound S_c <= 3136.3136. Neither bound replaces actual per-coordinate S. Constants:

`u = 2^-24; gamma64 = (64*u)/(1-64*u); T_c = 2e-6 + gamma64*S_c`.

Accept a finite GPU coordinate only if abs(actual_f32 - expected_f64) <= T_c.
Apply the same T_c to the engine serial result against that independent expected.
If reporting a direct GPU-vs-engine comparison, use <=2*T_c by triangle inequality,
not exact equality or T_c. Canonical output padding is an exact separate check.

The gamma64 term is a conservative ordinary-f32 rounding model for four affine
transforms, weighted products and accumulation, including FMA contraction. The
2e-6 floor covers the bounded host-f64/reference calculation and near-zero cases.
It is not a universal bound for arbitrary Vulkan arithmetic modes or out-of-domain
input. Report both absolute/relative errors and fraction of the allowed error;
relative error near zero is descriptive and never replaces the absolute gate.

Agent3 freezes its new private codec/oracle, uploaded words, hand cases, every
expected xyz, S/T, domain and discrimination checks in a distinct commit BEFORE
any new skinning GPU execution/readback; root reviews the exact freeze and final
head against this contract. Freeze literal expression/order and compiler/options.
Use the frozen criterion without fitting it to GPU results. Never loosen it after
observing actual output; a needed change requires a new reviewed calibration
version/restart and preserves the failed evidence. Keep CPU expected and GPU
actual files separate. Upload words, criterion/domain constants and inventory
are checked exactly. Recomputed CPU-f64 expected/S values may differ from frozen
snapshot numbers by at most 1e-12+2e-12*abs(frozen), solely for platform/parser
rounding; the GPU comparator uses the frozen expected and frozen T values.
This separate CPU snapshot check cannot change GPU gates. It is not a ready-made
Rust API promised here.

## Required fixtures and negative controls

Required vertex batches: 1/17/65/513/1024, workgroup64 and fixed output capacity1024.
Require palette counts1/17/256, active slot255, palette order different from any
construction traversal, all four influences active, repeated valid indices, and
zero-weight65535 in each of the four lanes across the frozen inventory.

Hand/f64 controls include identity, pure translation, asymmetric off-diagonal
matrix (detect transpose), nonuniform/negative scale, invertible shear, four
different matrices, moderate cancellation and a singular blended matrix with
valid position output. Include non-identity renderer-relative engine construction
and at least one case where sum(weights) differs from1 by approximately8e-5
on each side while remaining legal. These detect hidden renormalization and
homogeneous division. Expected is recomputed from final uploaded palette words.

Before GPU, demonstrate that transpose, forgotten translation, incorrect geometric
W, weight normalization/division and wrong palette order exceed the frozen T
on designated controls by a documented margin. Do not make brittle correctness
claims from fixtures where an intentional error lies inside the allowed gate.

Negative raw cases cover counts0/1025 and palette0/257, overflow/truncated/trailing
payloads, version/reserved/padding (including -0 padding), raw index>65535,
positive out-of-range index, NaN/Inf, negative/>1/zero-total/bad-sum weights,
non-affine/singular matrices, invalid numerical domain and unsafe arithmetic.
They must fail before Vulkan allocation. Zero sentinel cases remain valid.

## Vulkan, readback and lifecycle proof

Use a private headless Vulkan1.1+ compute context, core f32/u32 only. Require a
compute-capable queue, workgroup64/invocation limits and groupCountX>=16, four
storage descriptors/per-stage resources and required buffer-range/alignment/
allocation/host-visible-memory capabilities. No optional f16, float64, atomics
or special floating-point mode is required or silently enabled.

Each descriptor offset respects minStorageBufferOffsetAlignment. Use >=64-byte
prefix/suffix guards outside every descriptor payload; cap alignment at64KiB,
each logical buffer including guards/alignment at256KiB, and each actual memory
allocation at16MiB, checking requirements before allocation. Fail unsupported
capabilities explicitly. Record all actual bytes; no driver/RSS bound is claimed.

Shader bounds-checks invocation index against vertex_count BEFORE vertex access
or output writes. Palette loads occur only in the positive-weight branch. Every
active xyz and canonical padding is written. Initialize active output to a
documented quiet-NaN canary; initialize inactive capacity tail and guards to
documented exact sentinels. Check the entire tail and every guard bitwise and
decode only the active vertex_count*16 bytes as position records. Do not treat
intentional tail/canary patterns as active output transport data.

Use explicit HOST->COMPUTE and COMPUTE->HOST dependencies, completion fences and
proper noncoherent flush/invalidate handling before host reads. Compare all
input buffers including header/palette/vertices/guards after dispatch. Repeat
identical rendering/readback and require full output-capacity/tail/guards and
inputs to remain bit-identical, even though CPU-vs-GPU xyz equality is numerical.

Keep malformed output length/stride/nonfinite/padding failures distinct from a
finite wrong xyz numerical failure. Inject each class into recorded readback on
the host, plus a guard/tail mutation, and prove the respective checker rejects it.
Do not intentionally issue invalid GPU memory accesses to test host validation.

Require Khronos validation AND synchronization validation for software Vulkan
and real hardware separately, through teardown. Missing capability/layer or
device loss is failure/explicit unsupported, never a passing skip. Handle partial
initialization, submission failure/timeout and teardown with resource owners and
completion guards; no host access/free while device work can still be pending.
Device-loss cleanup must remain a failed calibration, not a successful receipt.
Report coherent/noncoherent execution truthfully; an unexecuted physical memory
branch is NOT RUN even if its implementation/policy was reviewed.

## Evidence, regression and acceptance boundary

Use the existing imported_gpu entrypoint and common GPU lock. Store complete raw
active f32 words, output tail/guard checks and per-coordinate comparisons on D
in separate CPU-expected/GPU-actual artifacts. Commit only synthetic fixtures,
source notices and compact metadata receipts in Agent3 notes. Include exact
assigned base/head, pre-GPU freeze commit, codec/oracle/fixture/shader canonical
hashes, compiled SPIR-V hash, compiler/options, uploaded buffer hashes, device/
driver/queue/limits/validation, bytes/dispatch/repeat/fault inventory, maximum
errors and worst case/vertex/coordinate/S/T/fraction. Link local full trace
sizes/hashes and software workflow/run/job/head metadata without fabricating
an unset runtime head field. Pin any helper extraction in the same evidence.

Optional shared TEST-ONLY Vulkan machinery extraction may touch old BRDF
harness ownership/lifecycle wrappers. It must leave BRDF formulas, WGSL kernels,
criteria, frozen fixtures, root oracle/codec and production paths unchanged.
No generic production renderer framework or unrelated cleanup belongs here.
Preserve accepted BRDF compute/raster and legacy GPU regressions; compare their
numeric gates, input/source fingerprints and deterministic traces where applicable.
Run normal workspace/fmt/Clippy/release/ownership checks and software+hardware
GPU regressions through the prescribed per-agent environment and GPU lock.

Acceptance establishes native synthetic position compute interop only. Original
bind/source pose/animation, normal/tangent policy, draw-buffer consumption and
production character graphics, visual parity, speedup and FPS remain separate.
