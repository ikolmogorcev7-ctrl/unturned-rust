# GPU-012 private codec and compute shader

Authority: [GPU_SKIN_POSITIONS_V1](../../../contracts/GPU_SKIN_POSITIONS_V1.md),
assigned base`b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb`.
This is synthetic, private test-only native position interop, not a scene DTO,
asset converter, original pose/animation proof or production graphics pipeline.

## Explicit word layout and preflight

All fields are encoded/decoded explicitly as little-endian u32/f32 words.
No unsafe cast, struct upload, bytemuck or assumed Rust layout is used.

| Storage binding | Payload | Offset/stride |
| --- | --- | --- |
| 0 readonly | separate header |16B: version0,count4,palette_count8,reserved12 |
| 1 readonly | column-major palette |64B: four float4 columns at0/16/32/48 |
| 2 readonly | vertices |48B: position xyz/+0 at0, indices4u32 at16, weights4f32 at32 |
| 3 read/write | output capacity1024 |16B: position xyz/+0 |

Header is never push constants or an embedded payload prefix. Descriptor ranges
are16, palette_count*64, vertex_count*48 and1024*16 respectively. Maximum raw
payload sum81936B; repeated full-capacity readback for16distinct fixtures524288B,
below root4MiB limit. Allocation/guard/alignment bytes are separately host-owned.

The raw validator checks exact header/length/count/product/stride/padding before
retaining geometry. Its bounded16KiB stack palette and per-record stack vertex
are scratch only. Every palette entry (including unused entries) passes the
independent oracle's domain and existing `Affine::from_cols` checks; every
vertex passes raw-index/finite/unchanged weight-sum and numerical schedule checks.
Only after the complete input succeeds are decoded palette/vertex Vecs retained.
The typed packer validates all input before allocating its wire Vecs.

Zero weights and matrix zeros preserve authored sign. Every index must be
zero-extended u16, even for weight0; positive weights require a valid slot.
Weight0 may retain65535. Wire position.w and output.w require canonical+0;
active output xyz allows either zero sign but rejects nonzero subnormals,
NaN and infinities. No validation path invokes Vulkan.

`decode_output` treats count/stride/length/nonfinite/subnormal/padding as
transport failures. Valid finite xyz can still be mathematically wrong: the
parent comparator applies the independently frozen per-coordinate expected/T.
Intentional output canaries/tail/guards are checked separately, never decoded
as active coordinates. Ordinary CPU negatives cover all raw structural groups,
domain and weight violations; signed-zero/65535 preservation is checked in
each influence lane.

## Frozen shader expression and control flow

WGSL uses core f32/u32, four storage bindings and workgroup64. Header/count checks
and invocation<count occur before all vertex loads/output writes. For each of
four lanes in authored order, a zero-weight branch continues BEFORE index lookup
and palette loading. There is no eager select or speculative multiply-by-zero
source guard. The shader never intentionally reads an invalid slot.

Geometric point is constructed as `vec4(vertex.position.xyz,1.0)`; padding is
not homogeneous W. For each active lane the literal expression is:

```text
transformed = ((M[0].xyz * geometric.x + M[1].xyz * geometric.y)
               + M[2].xyz * geometric.z) + M[3].xyz * geometric.w
result = result + transformed * weight
```

The source specifies left-associated affine sums and original lane order;
ordinary f32 and permitted FMA contraction are covered by the independent
preflight and root gamma64 criterion. Actual device ISA/FMA schedule is not
inferred from source or compiler reflection. There is no divide, normalization,
clamp, basis reflection, normal matrix or fallback synthetic weight.

Canonical UTF8/LF shader source:2352B, SHA256
`d3b232b80d156fc33f776470da8f2aa2527c66e5184ee2b1ec342f36c97ba8a1`.
Codec/oracle/fixture and compiled SPIR-V hashes are captured from the frozen
sources and actual test artifacts in the parent receipts, separately from this
static source description.

## Local pre-GPU SPIR-V and control-flow witness

After the parent compiled the new shader, a separate CPU-only parser inspected
the actual `target/debug/build/native-client-27b182ab087bdcdd/out/skin_probe_cs_main.spv`
in the Agent3 runtime. No Vulkan API, shader dispatch or GPU readback was used.
This particular local artifact is4080B, SHA256
`86a1af95ba32bf9789780248d0254bfa98dcdeaceed51b0a39b9818bfa88f687`.
Compiler/profile-specific actual runtime hashes remain separately recorded in
the GPU receipts; this local hash is not asserted to identify an uninspected CI
binary or driver ISA.

Reflection found SPIR-V1.0, sole `OpCapability Shader`, float32 and unsigned
int32 types, four StorageBuffer variables, no PushConstant storage class, set0
bindings0/1/2/3 and NonWritable on the three inputs. Array strides are64/48/16;
header member offsets0/4/8/12 and vertex offsets0/16/32 match the manual codec.
Palette matrix is ColMajor with MatrixStride16. LocalSize is64/1/1.

A CFG predecessor/dominator analysis identified the actual SSBO data loads:

- The vertex `OpLoad` at word683, block87, is dominated by block81's unsigned
  `invocation.x >= header.vertex_count` conditional. True target88 returns;
  false target87 reaches the vertex load.
- The palette `OpLoad` at word849, block126, is dominated by block120's
  `OpFOrdEqual(weight,constant0)` conditional. True target127 continues the
  influence loop; false target126 reaches the palette load. Ordered float
  equality includes both signed zero values. No eager palette load precedes
  that branch in this artifact.
- Output composite160 uses float constant46 with literal bits0 as its last
  operand, proving canonical+0 padding independently of xyz signs.

These IDs/word offsets identify the exact artifact above, not a stable ABI for
future compiler builds. The analysis script and full reflection are local only:
`D:\UnturnedRust\agents\agent-3\outputs\gpu012-spv-static-audit.js` and `.json`.
The parent subsequently reported the targeted CPU suite **8PASS/1GPUignored**;
those tests were not run by this reviewer. Actual GPU/device/lifecycle proof is
still required and is not inferred from reflection.

## Independent executable CPU reference audit

`verify-reference.js` is an author-created Node6-compatible helper. It reads only
the adjacent synthetic `fixtures.json`, explicitly decodes its u32/f32 words and
computes scalar xyz/S/T without WGSL, GPU output or engine deformation. It uses
two32bit parts for f64 hex conversion; no64bit integer passes through JS Number.
It also independently recalculates the six wrong-variant control margins and
checks hand-anchor consistency. Native inverse policy and the separate f32/FMA
preflight remain required; this helper does not replace them.

The current pre-GPU catalog reproduced all16209expected/S/T f64 words **exactly**
from27684uploaded words (10fixtures/1801vertices/5403coordinates), maxdifference0.
Layout/domain/count/readback bounds and root u/gamma64/floor bits are checked.
These are CPU-only results, not GPU readback or a performance measurement.

```powershell
& 'C:\Program Files (x86)\Brackets\node.exe' ./docs/agents/agent-3/gpu012/verify-reference.js
```

By default the helper prints compact JSON and writes no files. An optional output
path must resolve under `D:\UnturnedRust\agents\agent-3\outputs\`; creation uses
exclusive `wx` and preserves existing evidence. The report includes the actual
canonical LF fixture hash, inventory, exact f64 word count and control margins.

## Thin build registration

`compile_skin_compute` reads only the new standalone shader and writes
`skin_probe_cs_main.spv` into Cargo OUT_DIR. Naga27.0.3 parses WGSL, validates
all flags with empty optional capabilities, and emits compute `cs_main` using
`spv::Options::default()`. No PUSH_CONSTANT capability is needed for this shader.
Old scene/material/Lambert and BRDF compute/raster paths/functions are unchanged.
Root old BRDF WGSL/shared kernel, codecs, oracle, formulas, gates and fixtures
are untouched. Compilation, SPV reflection and actual CPU/GPU checks must be
reported only after running them; this note alone is static evidence.
