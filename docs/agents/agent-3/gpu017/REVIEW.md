# GPU-017 independent review

Assignment base: `dfa40aa8eb27681a26316360c2ed96c704ccda53635e5d6c047b9f016e7e2624`.
Scope: read-only review of the new native scalar module/tests, with this new
note as the reviewer's only writable repository path. The parent owns exact
Git state, builds, tests, CI and the PR. No Cargo/GPU/Git/network command is run
by this reviewer. A review is not an execution pass.

Reviewed prerequisites: current `AGENTS.md`, full
[GPU-017 assignment](../../../assignments/GPU-017.md), full
[NATIVE_SCALAR_HERMITE_V1](../../../contracts/NATIVE_SCALAR_HERMITE_V1.md),
current project progress and the applicable contribution/architecture boundaries.
This task is new native CPU mathematics. Source adapters, Unity evaluation,
weighted/step/wrap/quaternion semantics, renderer paths and old accepted fixtures
remain outside its evidence.

## Before implementation: acceptance risks sent to the authors

- Constructor count checks must precede field access/reservation. Validate all
  keys, their finite/bounded fields, strictly increasing times and f64 durations
  before reserve or copying. Combined-invalid inputs must retain a deterministic
  source index/field order, not depend on allocation behavior.
- Distinct adjacent f32 times, including subnormal times, are admissible. Some
  such intervals have no representable f32 interior query; this does not justify
  a minimum duration. Numeric -0/+0 times are duplicates. For an admissible zero
  key time, either query zero sign is numerically equal and must return the
  original stored value bits. Stored -0 values at endpoints/interior knots and
  singleton curves must remain -0.
- Every non-knot intermediate must be f64, including subtraction for `dt` and
  `dt * derivative`. Written basis and final-sum association must match the
  contract; no `mul_add`, explicit FMA, f32 staging or fast-math rewrite. Bounds
  admission does not authorize an output clamp.
- The search probe must count the actual production binary-search loop. Check
  all 1024 knots, all brackets with representable interior queries, and the range
  checks, with at most 11 iterations. A separate search clone proves less than
  observing the implementation called by `sample`.
- Allocation/capacity probes must traverse the actual production construction
  path. A test-only failure at its reserve boundary proves propagation and
  prevalidation order, not a physical allocator OOM. The post-reserve check must
  inspect actual `Vec::capacity()` times key size before fill. A cap of 16 KiB
  describes retained key capacity, not allocator bookkeeping or RSS. No second
  interval vector, infallible owned-curve Clone, or hidden boxed allocation.
- Analytical polynomial expectations should not reimplement the same Hermite
  basis. Pin steps/tolerances for finite differences; equal caller tangents
  permit C1, while unequal in/out deliberately permit a kink. Do not claim C1
  for every admitted curve.
- Under admitted input bounds, f64/f32 nonfinite-result guards are defensive;
  do not corrupt an immutable curve or bypass constructor invariants merely to
  manufacture a public-path nonfinite result test.

## Independent numerical cross-check before code review

The numeric author supplied a piecewise asymmetric case with knots
`(-2,3,out=-1)`, `(1,-2,in=4,out=0.5)`, `(5,6,in=-3)`.
The following expanded polynomials were independently checked by substitution,
without using a Hermite evaluation routine:

- Left interval, `x=t+2`: `3-x-(7/3)x²+(19/27)x³`.
  It has `(value, derivative)=(3,-1)` at x=0 and `(-2,4)` at x=3.
- Right interval, `x=t-1`: `-2+0.5x+2x²-(13/32)x³`.
  It has `(-2,0.5)` at x=0 and `(6,-3)` at x=4.
- Values at t=`[-1,-0.5,0,2,3,4]` are respectively
  `[10/27,-1.375,-73/27,0.09375,3.75,6.53125]`.

Thus the central key is value-continuous with an intentional derivative kink
from 4 to 0.5. The value 6.53125 at t=4 is an admitted overshoot, exceeding both
right-interval endpoint values. A separate simple control, endpoints values
0/0, duration 2, derivatives +10/-10, has midpoint value 5. These controls expose
missing duration factors, swapped in/out derivatives and output clamping.

A cancellation control was also derived independently and sent to the numeric
author: times `[0,999999]`, endpoint values 0/0, left out derivative 1000000,
right in derivative 999999.9375, query 499999.5. At the midpoint the exact value
is `999999 * (1000000 - 999999.9375) / 8 = 7812.4921875`, exactly representable
as f32. Computing the two duration-times-derivative products in f32 first gives
a rounded product difference 65536 and therefore the wrong answer 8192. This
is a meaningful discriminator for accidental f32 staging; a large symmetric
overshoot alone would not necessarily detect that error under a relative gate.

## Actual implementation and test review

Read the complete new `crates/engine/src/animation_curve.rs` and its new
`animation_curve/tests.rs`, including their formatted versions and the numeric
author's `NUMERIC.md`. No blocking finding remains from this read-only review.

- The public API owns one private `Vec<ScalarHermiteKey>` and exposes only a
  borrowed key slice. The curve has Debug but no owned Clone. Key size is
  statically checked as 16 bytes; errors contain only fixed-size variants,
  indices and field enums. No new dependency, decoder, unsafe constructor or
  secondary interval allocation was introduced in these files.
- Public `try_new` and its cfg(test) probes call the same `construct` body.
  Count checks precede key access, and source-index/field/time-order validation
  precedes `Vec::new`, reserve and all copies. Every duration is an f64
  subtraction; there is no minimum positive duration or f32 duration check.
  The checked requested byte count precedes the single `try_reserve_exact`;
  actual returned capacity and its checked byte product are then checked
  against the unchanged 16 KiB bound before the first push.
- The reserve refusal is explicitly a per-call host refusal immediately before
  the allocator call: one attempt, zero real reserve calls, zero copied keys.
  The capacity test takes 1024 valid inputs and requests one extra actual key
  of real capacity (1025 keys, at least 16400 bytes), then traverses the same
  production 16 KiB guard. It does not fabricate a reported capacity or lower
  the guard. Rejecting that temporary overreserve before copying is distinct
  from retaining an oversized successful curve. No giant allocation is used.
- Public `sample` and the cfg(test) search probe call the same
  `sample_internal` body. Nonfinite/range checks precede search. Endpoints
  return stored value bits, covering singleton numeric +/-0 equality as well.
  The lower-bound search halves the interval; for at most 1024 entries its
  worst loop count is at most 11. For interpolation, prior range and endpoint
  checks ensure `first < query < last`, so the resulting lower bound is between
  1 and last, making both adjacent-key accesses valid. Interior exact matches
  return stored bits before interpolation.
- Each written arithmetic operation matches the contract association:
  f64 query/time subtraction, division, powers, four basis terms,
  `dt * left.out_derivative`, `dt * right.in_derivative`, four products, then
  `((a+b)+c)+d`. No `mul_add`, explicit FMA, f32 staging, source lookup or output
  clamp occurs. The f64 result is checked against finite f32 bounds and cast
  once; finite subnormal/zero rounding is not rejected by a new lower bound.
  Inspection of the entire sampling body found no allocation, I/O, lock,
  logging, worker pool or thread creation. This source finding is not an
  allocator instrumentation or performance measurement claim.
- The tests' independent expanded polynomials and pinned one-sided difference
  expectations were checked algebraically, including both global endpoints.
  The exact 7812.4921875 cancellation control is now present and asserts f32
  bits. Subnormal midpoint cases, unused derivative field validation,
  count/field/order precedence, exact bounds/adjacent outside values,
  signed-zero keys, immutable ownership, all 1024 knots and all 1023 intervening
  brackets are covered. Actual production probes are used rather than a second
  test implementation of construction or binary search.

Review scope does not include comparing Git history or executing the tests.
The parent must record actual fmt/Clippy/workspace/release/ownership/CI commands,
their exact heads and results. Controlled reserve/capacity probes do not prove
physical allocator OOM, RSS accounting or every allocator's allocation policy.
No malformed private curve was fabricated to force defensive NonFiniteResult.
No runtime, original-animation, Unity evaluator, GPU or performance claim.

## Targeted follow-up: malformed final key before reservation

Reviewed the later test-only addition to the constructor probe test. For each
of the four fields it supplies 1024 keys, with only key index 1023 changed to
NaN or 1000001. The preceding 1023 keys remain valid and strictly increasing.
Each case observes exactly 1023 validated keys, zero reserve attempts, zero
real reserve calls, zero copied keys and no post-reserve capacity check. The
separate final duplicate-time case pins NonIncreasingTime at index 1023 and
observes the same late preflight boundary with no reserve/copy. These cases
close the early-versus-late validation coverage gap through the actual shared
constructor body; they do not alter its arithmetic or error policy.

The added assertion that the caller array differs after caller mutation makes
the independent-storage test's setup observable, while the subsequent owned
key bits and sample remain unchanged. No blocking finding in this test delta.
The reviewer made no source edits and did not execute Cargo/GPU/Git commands;
the parent owns the renewed unit/Clippy/workspace results.
