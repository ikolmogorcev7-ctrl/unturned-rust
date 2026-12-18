# GPU-012: independent native position reference

This document describes the authored synthetic fixtures and executable scalar
preflight **before any new skinning GPU execution**. Actual CPU/GPU runs and
the exact freeze commit are recorded separately by the Agent3 parent.

Assigned base:
`b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb`.
Authority: [GPU_SKIN_POSITIONS_V1](../../../contracts/GPU_SKIN_POSITIONS_V1.md)
and [NATIVE_RIG_V1](../../../contracts/NATIVE_RIG_V1.md). No root contract,
engine API, source adapter or existing BRDF formula/fixture is changed.

## Independent expected values and fixed gate

`oracle.rs` widens the exact final transmitted f32 matrix, position and weight
words to f64. For each of the four supplied influence lanes in order, it skips
zero weight before indexing and independently evaluates each scalar coordinate:

```text
tx = f64(M[c,0]) * f64(x)
ty = f64(M[c,1]) * f64(y)
tz = f64(M[c,2]) * f64(z)
expected[c] += f64(w) * (((tx + ty) + tz) + f64(M[c,3]))
S[c] += abs(f64(w)) * (abs(tx) + abs(ty) + abs(tz) + abs(f64(M[c,3])))
T[c] = 2e-6 + gamma64 * S[c]
u = 2^-24
gamma64 = (64*u)/(1-64*u)
```

S is computed before cancellation, not from `abs(expected)` or a blended matrix.
The root gate is fixed literally; there is no tuning to actual GPU data. Engine
serial deformation is a separate numerical crosscheck against the same expected
and T. It never produces expected. No glam transform, shader, SPIR-V, compute
output or GPU readback participates in the independent reference calculation.
GPU-vs-engine, if reported, receives 2T by triangle inequality rather than
bitwise equality or the one-sided T.

The snapshot records every expected xyz/S/T both as readable f64 numbers and
exact 16-hex-digit f64 bit strings. The comparator uses frozen xyz/T bits.
Domain and criterion constants have exact bit strings too. Recomputed CPU
snapshot numbers alone may differ by `1e-12+2e-12*abs(frozen)` for parser/platform
rounding; upload words, criterion/domain bit fields and inventory are exact.
Current engine f32 positions are deliberately omitted from the frozen snapshot,
because they are measured results rather than independent expected values.

## Final-word domain and executable arithmetic checks

Position xyz: zero or magnitude [2^-12,64]. Matrix upper3x3: zero or magnitude
[2^-12,16]. Translation xyz: zero or magnitude [2^-12,64]. Positive weights:
[2^-16,1], with f64 sum of the four actual f32 weights within1e-4 of one.
Signed zero in position, matrix and weights is preserved. Position/output padding
is separately canonical +0. Every raw index is at most65535, including ignored
lanes; only positive-weight indices must fall inside the transmitted palette.

All palette entries, even unused entries, undergo the existing
`Affine::from_cols` validation: exact numerical bottom row [0,0,0,1], invertible
finite matrix and finite native inverse. The weighted blend is allowed to be
singular because only positions are computed.

The executable f32 preflight checks products, partial sums, weighted results and
accumulations for finite-normal-or-exact-zero results. Its candidate set contains
all ordered binary sum trees for the four affine products, including either
leaf product contracted into its parent add via `f32::mul_add`. It then checks
the four original-order weighted accumulations with separate multiply/add and
FMA alternatives. This includes the shader's declared literal affine schedule:

```text
((M[0].xyz*x + M[1].xyz*y) + M[2].xyz*z) + M[3].xyz*1
result = result + transformed*weight, lanes0..3
```

Extra parenthesizations are conservative preflight experiments; they do not
authorize reordering influence lanes, renormalizing weights or changing source
arithmetic. Each executed candidate is checked, and per-fixture input and
intermediate minimum-nonzero/maximum magnitudes and check counts are frozen.
Every coordinate's S/T is retained, with per-fixture extrema.

The root envelope also excludes subnormal dependence structurally. Nonzero
position/matrix/translation f32 values are multiples of2^-35 and weights are
multiples of2^-39. Expanded weighted terms and cancellation sums lie on a2^-109
lattice, above minimum normal f32 2^-126. Rounding the permitted operations does
not create smaller nonzero values here. The executable checks remain mandatory;
the lattice argument is not used to skip them. Inputs outside this domain fail
before Vulkan rather than expanding the claim to arbitrary f32 arithmetic.

## Authored inventory and engine construction

Ten fixtures contain1801vertices/5403xyz coordinates. Full output capacity is
always1024records; ten fixtures rendered twice charge327680raw readback bytes.

| Fixture | Vertices | Palette | Principal control |
| --- | ---: | ---: | --- |
| identity-one |1|1|Identity, active lane0, zero65535 in other lanes |
| translation-seventeen |17|1|Translation, active lane1 |
| asymmetric-sixtyfive |65|17|Asymmetric off-diagonal matrix, active lane2 |
| four-influences-513 |513|17|Four different active matrices and authored weights |
| slot255-repeated-1024 |1024|256|Active slot255, repeated valid indices, full capacity |
| singular-blend-zero |17|17|Individually invertible matrices blend to singular zero |
| negative-nonuniform-cancellation |65|17|Negative/nonuniform scales and moderate cancellation |
| weight-sum-plus |17|17|Sum approximately1+8e-5; no hidden normalization |
| weight-sum-minus |17|17|Sum approximately1-8e-5; no homogeneous division |
| explicit-renderer-relative |65|17|Nonidentity explicit renderer frame, active lane3 |

All fixtures use public Skeleton/Pose/SkinBinding/SkinPalette APIs. The root node
is placed after its descendants in input indices; native traversal evaluates it
without reordering palette slots. The supplied palette order reverses the bone
input indices and differs from traversal. Pose has a nonidentity instance and
renderer-node transform. One fixture additionally passes a different explicit
renderer frame to `update_with_renderer`. Final palette words are captured only
from `SkinPalette::matrices()?.map(Affine::to_cols)`.

These are author-created native binds/poses, not original character evidence.
Native bind matrices are explicit identity inputs for this synthetic construction.
Only the final captured palette is used by the independent scalar oracle. The
construction metadata, palette-node order and exact upload words are frozen.

## Hand anchors and intentionally wrong variants

The first vertices anchor independent hand calculations:

| Control | Position input | Expected xyz |
| --- | --- | --- |
| Identity |[1,-2,3]|[1,-2,3]|
| Translation [4,-3,2] |[2,-3,4]|[6,-6,6]|
| Asymmetric matrix |[2,-3,4]|[5.5,6,8.25]|
| Four matrices/weights [.125,.25,.375,.25] |[2,-3,4]|[2.0625,-4.25,5.03125]|
| Equal opposite invertible transforms |[2,-3,4]|[0,0,0]|
| Moderate nonuniform cancellation |[2,-3,4]|[.25,0,0]|

The snapshot publishes wrong-result/T fractions for transpose, forgotten
translation, geometric W0, normalized weights, homogeneous division and reversed
palette order. Designated controls must exceed10T **before GPU**. The first
independent hand anchors are checked exactly in f64. There is no adversarial
invalid GPU access: malformed data and sentinel handling are host-side checks.

## CPU-only evidence before freeze

The parent's targeted imported_gpu CPU run, recorded in
`D:\UnturnedRust\agents\agent-3\outputs\gpu012-cpu-draft2.log`, completed
8tests PASS with the skinning GPU test still ignored. The numerical child ran
neither Cargo nor GPU and inspected these results read-only. The authored hand
anchors, complete domain checks and all designated discrimination gates passed.

The draft CPU snapshot records the following margins (wrong-result divided by T):

| Designated wrong variant | Margin |
| --- | ---: |
| Transpose, asymmetric-sixtyfive |153086.84223896434|
| Forgotten translation, translation-seventeen |160718.27629873983|
| Incorrect geometric W0, translation-seventeen |160718.27629873983|
| Weight normalization, weight-sum-plus |19.28222732982281|
| Homogeneous division, weight-sum-minus |19.28506439963451|
| Wrong palette order, asymmetric-sixtyfive |249083.8808447433|

The minimum observed nonzero arithmetic candidate is0.0078125; maximum observed
intermediate magnitude16.375; maximum S19.125. These are measurements of this
CPU catalog, not the numerical-domain endpoints or performance figures. Every
fixture's actual input/intermediate/S/T extrema and check counts are retained
in the frozen snapshot rather than replaced by the global summary. Input ranges
scan every uploaded palette entry, including unused entries, as well as positions
and weights; intermediate ranges describe only active computations.

Actual GPU results still require execution after the exact freeze commit.
Original source pose/bind/animation, normal/tangent
deformation, draw-buffer consumption, visual parity, performance and FPS remain
outside this calibration.
