# GPU-017 native scalar Hermite implementation

Assigned clean foundation base supplied by the coordinator:
`dfa40aa8eb27681a26316360c2ed96c704ccda53635e5d6c047b9f016e7e2624`.
Read current AGENTS, GPU-017 and NATIVE_SCALAR_HERMITE_V1 completely. The source
module was created before the coordinator's thin `lib.rs` export. This delegate
owns only the new implementation and this note; independent tests/fixtures,
export, build execution and final receipts belong to the coordinating agents.

## Public boundary and deterministic validation

`ScalarHermiteKey` is Copy with explicit time/value/in_derivative/out_derivative
f32 fields. `ScalarHermiteCurve::try_new` owns one private key Vec; `keys()` only
borrows a readonly slice. The curve has no Clone implementation or additional
interval/key caches. Caller Arc sharing remains possible without a deep copy.

Errors are fixed-size Copy values: count errors, indexed NonFiniteKey/OutOfBounds,
indexed NonIncreasingTime, Allocation/Capacity and the three sampling errors.
`CurveField` names Time, Value, InDerivative and OutDerivative explicitly.
Constructor precedence is count, then each source index's Time/Value/In/Out,
then that index's relation/duration to its predecessor, then the next index.
There is no sorting, epsilon merge, repair or mutation of caller input.

Before allocation or copying, all1..1024 keys must be finite and each component's
absolute value at most1000000. Every interval duration uses exact conversion of
both source f32 times to f64 before subtraction and must be positive finite.
Different adjacent/subnormal f32 times are accepted; -0/+0 times are duplicates.
No arbitrary minimum duration is imposed.

## Fallible retained storage and real per-call probes

The constructor checks count*sizeof(Key) using checked arithmetic before reserve.
The compile-time key size is16bytes. `Vec::try_reserve_exact(count)` is the only
production reserve. The actual Vec capacity*sizeof(Key) is checked against16384
bytes before any key push. All pushes fit the already verified capacity; there
is no infallible fallback reservation, collect, boxed allocation or second Vec.
The16KiB limit covers retained key capacity, not allocator overhead or RSS.

Test-only `try_new_with_probe` reaches the same constructor body as public
`try_new`. A per-call report records validated keys, preflight bytes/result,
reserve attempts, actual try_reserve_exact call count, actual observed capacity
and bytes, capacity guard execution and actual copied-key count. It is not a
global allocator hook or a separate dummy constructor.

- `ConstructionFault::None` follows the ordinary real reserve/fill path.
- `ReserveFailure` is an explicit controlled refusal after preflight but before
  invoking the allocator: reserve_attempts1/reserve_calls0/copies0. This is not
  evidence of an actual allocator OOM.
- `OverreserveOneKey` changes only that test call's reserve request to count+1,
  at most1025keys/16400requested key bytes. With1024 valid inputs it observes a
  real oversized Vec capacity and hits the unchanged16384-byte guard before
  copying. It neither lowers the production ceiling nor fakes a capacity value;
  the rejected temporary Vec is dropped and no curve is published.

Malformed late input is rejected before reserve or copy. No failed constructor
returns a partially filled curve. Actual allocation-failure behavior beyond the
controlled branch is not claimed as executed by source review.

## Sampling and arithmetic

Nonfinite query times are rejected first, finite queries outside the closed key
range return OutOfRange. Endpoints, interior knots and numerically equal singleton
queries return stored f32 values directly, preserving authored -0 value bits.
Singleton -0/+0 time equality has ordinary numeric meaning without value repair.

For other samples a lower-bound binary search finds the adjacent pair. At most11
actual iterations are required for1024 keys. Test-only `sample_with_probe` counts
the same loop and records the exact knot or chosen bracket; the ordinary sampler
does not scan keys or allocate, perform I/O, lock, log or access source data.

The implementation spells out f64 dt, s, s2, s3, four basis terms and four weighted
terms in the association written by NATIVE_SCALAR_HERMITE_V1. Left OUT and right IN
derivatives are multiplied by f64 dt before their basis terms. The final sum is
`((a+b)+c)+d`. No f32 duration/slope intermediate, mul_add/FMA primitive or fast-math
setting is introduced. Finite f64/f32 range is checked, the non-knot result casts
once to f32, then the cast result is checked finite. Tiny finite values may round
to subnormal or signed zero; no extra minimum magnitude or output clamp exists.
Hermite overshoot beyond the admitted input value range is allowed.

## Source review and execution boundaries

An independent read-only review of the actual constructor/search/arithmetic paths
found no blocking issue or API mismatch. Independent numeric tests own polynomial,
asymmetric and cancellation references; their expected values are not produced
by this implementation. The coordinator records actual CPU/fmt/Clippy/workspace/
release/CI results and numeric/search/storage measurements after running them.

This delegate ran no Git, Cargo, GPU, network or original decode, and changed no
old source/notes, renderer, rig, cache, CLI, dependency or settings. GPU execution
is not required for this pure CPU task. Source/Unity tangent modes/weights/wrap,
quaternion/TRS/rig/frame/evaluator and original runtime/visual/performance parity
remain outside the API; no automatic join to source weighted_mode0 is authorized.
