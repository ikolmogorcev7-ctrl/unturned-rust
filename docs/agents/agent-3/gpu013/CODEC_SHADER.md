# GPU-013 private draw wire and graphics wrapper

Authority: [GPU_SKIN_DRAW_V1](../../../contracts/GPU_SKIN_DRAW_V1.md).
Assigned foundation base:
`5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25`.
This is a synthetic test-only compute-to-indexed-draw calibration. It adds no
production scene/cache DTO, original pose, normal/tangent policy or timing claim.

## Explicit private draw wire

The new codec retains raw little-endian bytes. It delegates each pose's original
header/palette/source-vertex validation to the accepted GPU-012 codec through
`skin_probe_gpu::draw_validate`; the old skin validator and arithmetic are not
copied or modified. The new `DrawScene` is a private wire container. Numeric
fixtures and expected geometry remain owned by the independent oracle.

| Data | Layout |
| --- | --- |
| Pose A/B | Unchanged separate GPU-012 header16, palette stride64, source vertex stride48 |
| Dynamic position | Unchanged GPU-012 xyz,+0, stride16, capacity1024 |
| Static attribute |32B: UV at0/4, canonical +0 at8/12, linear RGB at16/20/24, canonical +0 at28 |
| Index | u32LE, three per triangle, each less than vertex_count |
| Uniform |128B: column-major renderer_world at0, column-major view_projection at64 |
| Diagnostic push |16B: u32 mode0/1/2 at0, three zero reserved words at4/8/12 |

All scalar encoding/decoding uses explicit `to_le_bytes` / `from_le_bytes` and
`f32::from_bits`; no Rust layout or unsafe cast is uploaded. New padding is checked
by bits, so negative zero is rejected there. Finite signed zero remains permitted
in the authored numeric channels where the contract permits zero.

Raw validation checks64x64 extent, bounded name, unchanged A/B header/source
vertices and palette size, distinct A/B palette bytes, exact static counts,
canonical padding, finite UV[0,1] and RGB[0,2], exact nonempty triangle list,
triangle ceiling2048, index range and exact uniform size. Renderer matrices pass
the existing native `Affine::from_cols` policy; new component magnitudes and the
nonzero normal-f32 floor2^-16 follow the root contract. Decoded attribute/index
arrays are retained only after the complete raw draw scene passes. A/B byte
difference alone does not establish a geometric pose difference; the oracle's
discriminating controls establish that before Vulkan work.

`validate_plan` checks every scene and distinct names, maximum4 scenes, checked
products and sums before instance creation. Four frames and three passes per
scene charge all repeated acceptance readbacks:

- raster:4*4*3*64*64*16 =3,145,728B;
- positions:4*4*1024*16 =262,144B;
- total:3,407,872B, below the fixed4MiB limit.

Input re-reads, guards, descriptor offsets and actual Vulkan allocations are
separate host charges. Codec validation does not replace the oracle's clipping,
triangle conditioning/overlap, stable-mask, transform-schedule and propagated
uncertainty checks. The complete raw and numeric plan must succeed before the
host creates a Vulkan instance or resource.

## Graphics stage arithmetic and interface

The standalone author shader reads position xyz at location0, UV at1 and RGB at2.
Host binding0 uses xyz offset0/stride16; binding1 uses UV offset0 and RGB
offset16/stride32. Position padding is not a vertex attribute or homogeneous W.

The vertex stage constructs geometric W1, evaluates
`world = (renderer_world * vec4(position,1)).xyz` once, then
`clip = view_projection * vec4(world,1)`. It passes worldP, UV and linear RGB as
perspective/center varyings. It performs no skinning, second renderer transform,
coordinate reflection or shader-side Y inversion.

The fragment stage returns worldP/alpha1 in mode0, UV plus fragment builtin Z
and alpha1 in mode1, and linear RGB/alpha1 in mode2. The depth channel uses the
rasterizer's fragment position Z; exporting and perspective-interpolating a
separate NDC-Z varying would have different semantics. There is no texture,
transfer function, color clamp, fog, lighting or implicit material default.

Graphics uniform set0/binding0 contains two mat4x4<f32> values. The separate
graphics push block is16B and does not change the compute storage header. The
shader uses f32/u32 only, with no f16/f64 capability or extension.

`client/build.rs` adds one dedicated graphics registration. Existing shader paths,
entrypoints, validators and options are preserved. The new entrypoints are
`vs_main` and `fs_main`, producing `skin_draw_vs_main.spv` and
`skin_draw_fs_main.spv`. Compilation uses the existing locked Naga27.0.3,
ValidationFlags::all, Capabilities::PUSH_CONSTANT and SPIR-V Options::default.
That default applies the existing single clip-Y adjustment; the host uses a
positive-height viewport and the independent oracle models that single flip.
The accepted GPU-012 compute source is reused unchanged, not rebuilt from a new
skin formula.

## Verification status before the first build

This note initially records source-level inspection only. The new CPU codec
tests cover exact offsets/full execution budgets and malformed raw fields,
matrix/domain/padding/index/mode/count failures. They have not yet been executed
at this checkpoint. The parent runs all Cargo/GPU checks through tools/dev.ps1
with the common GPU lock, then freezes source/compiled hashes before first GPU.
No compiled-SPIR-V, device, synchronization, numerical or performance result is
claimed by this source-only checkpoint.

Source provenance: the new draw codec/WGSL are author code. The compute source
hash remains `d3b232b80d156fc33f776470da8f2aa2527c66e5184ee2b1ec342f36c97ba8a1`.
Unity source/library notices and local-only raw sources from earlier BRDF stages
are unchanged and are not inputs to this draw wrapper.

## First compiled SPIR-V static witness

After the parent's CPU-only client check compiled the new stages, a separate
read-only Node6 parser inspected the actual little-endian SPIR-V instructions.
Artifact directory (Agent3's own D runtime):
`target/debug/build/native-client-fa8c6d4db2ab7e03/out/`.

| Stage | Bytes | SHA-256 |
| --- | ---: | --- |
| skin_draw_vs_main.spv |2544 |`45f4cb0448a916302fad9fc9bd85f62d9f6e49d83ef1f49abbe83a0cb1311e92` |
| skin_draw_fs_main.spv |2084 |`dadbfa8178996e40e37a0575fdb8af7571c44368d05b14aa3faebe9e0bc3be63` |

Both modules declare only Shader capability1 and32-bit float/unsigned integer
types. Vertex entrypoint `vs_main` uses execution model0; fragment `fs_main` uses
model4 and OriginUpperLeft execution mode7. Vertex uniform members are offsets
0/64, ColMajor, MatrixStride16; descriptor set0/binding0. Input locations0/1/2
have vec3/vec2/vec3 f32 types. Varying locations0/1/2 have no Flat or
NoPerspective decoration, preserving default perspective interpolation.

The vertex module has exactly two OpMatrixTimesVector instructions (word offsets
508/535). Its single OpFNegate (word603) loads/stores the builtin Position
variable `%26` component1 through OpAccessChain at594; constant `%51` is1.
The surrounding instruction chain is load output position586, store Position591,
access Y594, load599, negate603, store607. This is the backend's one clip-Y flip.
The fragment module reads builtin FragCoord15 (`%18`); word489 extracts its
component2 for the depth output. The push members retain offsets0/4/8/12.

This verifies compiled interface/arithmetic structure, not Vulkan execution,
numeric acceptance, memory synchronization or device validation. The parent
records final source/fixture/compiled fingerprints with the pre-GPU freeze.

## Independent author audit helpers

`verify-reference.js` is a separate Node6/CommonJS f64 calculation. It reads only
the adjacent frozen synthetic upload words, independently evaluates skin xyz/S/T,
renderer/clip/screen geometry and indexed per-pixel interpolation, and compares
exact f64 bit strings. Redundant decimal fields use only the tiny snapshot
rounding allowance. It also recomputes all safe interior/clear masks, all512
screen/W corner bounds, matrix/skin lattice conditions, fixed policy bitfields,
upload hashes and full repeated output budget. It does not read engine/GPU
actual values or WGSL to obtain expected values.

`verify-readback.js receipt.json raw-directory-or-chunk-log [new-own-D-report.json]`
audits actual output separately. It checks every active GPU and engine position
against frozen T and their direct difference against2T, every frozen raster
channel against its unchanged root gate, and alpha/clear/padding/tails exactly.
It rehashes complete raw capacities/images, reconstructs all input/position/
staging guard bytes and repeated-frame hashes, verifies source/compiled-stage
bindings, device validation/execution inventory, buffer identity and allocations.
Raw chunk logs and the parent's collected binary-artifact manifest are both
supported. It never uses actual output as an expected source. Optional complete
comparison output uses a new file under Agent3's D outputs; default is stdout.

Both helpers are author code without additional dependencies and pass a Node6
syntax check. Actual fixture/readback audits are NOT RUN at this source checkpoint.
The parent records their real command receipts after freezing the CPU snapshot
and executing software/hardware separately. Parsed device metadata is never
written back by these helpers; raw receipt hashes preserve original u64 tokens.
CI runtime head null is explicitly flagged until external workflow head/run/job
binding is present.

## Independent CPU audit checkpoint

The installed Brackets Node6 executed `verify-reference.js` against the final
pre-GPU candidate snapshot
`a2872e908587df6bb4c54dcb79146f22007be08bf64e8ef0db117b89bc4a5597`:
PASS. Four scenes/eight poses contain3210 computed vertices,9630 skin
coordinates,2048 raster samples/18432 components and23424 clear pixels. The
independent calculation reproduced76212 exact f64 words, all41568 uploaded
words and1,048,576 screen/W box evaluations. Maximum bit difference and redundant
geometry JSON difference were0. The worst predicted gate fraction was
0.17313457763825876, below the unchanged0.5 pre-GPU bound criterion. All four
zero-weight65535 lanes and three active slot255 graphics influences are present.

The same helper independently recalculated all14 designated wrong-model
witnesses from frozen input. Each met10 gates or certified safe exact coverage;
the smallest numeric-only control margin was30.854258018670848 gates for the
incorrect perspective-NDC-depth model. The duplicated-index and padding-W0
controls have certified zero-area/all-behind coverage distinctions. An extra
in-memory mutation check rejected changed gate bits, negative-zero source
padding, a one-ULP changed skin expected bit and a missing sample. Those checks
wrote no files and performed no Vulkan work.

This checkpoint is CPU evidence only. Actual GPU readback audits and validation
are still NOT RUN here; final execution receipts are maintained by the parent.
