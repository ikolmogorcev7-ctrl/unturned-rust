# GPU-017 independent native scalar references

Assigned base: `dfa40aa8eb27681a26316360c2ed96c704ccda53635e5d6c047b9f016e7e2624`.
Scope: new native finite unweighted scalar curve only. These authored synthetic
fixtures contain no Unity/SDK data and do not establish original animation or
playback semantics. All coefficients and gates below are declared before the
first Cargo execution. The delegated test author does not run Cargo/GPU/Git;
the coordinating agent records actual commands and results separately.

## Independent expected values

Expected values use expanded authored polynomials in ordinary scalar f64,
never the implementation's Hermite basis, search helper or sampled output.
Input key values/derivatives are exact dyadic f32 values unless explicitly noted.

| Fixture | Knot times | Independent value polynomial | Authored slopes |
| --- | --- | --- | --- |
| Constant | -4, -1.5, 6 | 2.5 | 0 |
| Affine | -3, -0.25, 2.5, 9 | 1.75t - 3.5 | 1.75 |
| Cubic | -2, -0.5, 1.25, 4 | t³ | 3t² |
| Cancellation cubic | -100, 90 | t³; values -1e6/729000 | 30000/24300 |
| Smooth knot | -2, 1, 3 | t³ | 3t² |
| Asymmetric left | -2 to 1; x=t+2 | 3-x-(7/3)x²+(19/27)x³ | left OUT=-1, right IN=4 |
| Asymmetric right | 1 to 5; x=t-1 | -2+x/2+2x²-(13/32)x³ | left OUT=0.5, right IN=-3 |

The asymmetric knot is `(time=1,value=-2,in=4,out=0.5)` and deliberately
has a derivative discontinuity. First IN=9 and last OUT=7 are unused by their
adjacent segments. Unequal durations 3 and 4 distinguish lost duration factors;
different IN/OUT distinguish swapped derivatives. Hand-derived anchors are:

| t | Expected exact value |
| ---: | ---: |
| -1 | 10/27 |
| -0.5 | -1.375 |
| 0 | -73/27 |
| 2 | 0.09375 |
| 3 | 3.75 |
| 4 | 6.53125 |

Endpoint substitution gives the left polynomial value -2/derivative 4 at x=3,
and the right polynomial value 6/derivative -3 at x=4. Another agent independently
checked those substitutions and all six anchors before execution. The t=4 value
also proves permitted overshoot above both adjacent endpoint values.

Additional no-clamp controls: endpoints value 0 at times 0/2 with slopes +10/-10
have midpoint 5; times -1e6/+1e6 with slopes +1e6/-1e6 have midpoint 5e11.
Tiny distinct f32 times (including subnormals) are valid: keys at 0 and twice
the smallest positive f32 with values -1/+1 and zero slopes give midpoint 0.
The high-range cubic additionally samples 0 and +/-0.0001: large cancelling
terms must still match t³ under the unchanged value gate, exposing forbidden
f32 intermediates without copying the kernel arithmetic into the oracle.
An independent midpoint cancellation identity is `dt*(out-in)/8`: times
0/999999, endpoint values 0/0, OUT=1000000, IN=999999.9375 and q=499999.5
give exactly 7812.4921875. Both uploaded products are exactly representable in
f64; prematurely rounding them to f32 yields 8192. This anchor requires exact
output bits in addition to the ordinary gate and specifically distinguishes
f64 duration-times-slope from f32 staging. It was independently proposed and
checked by the source-review agent before execution.

## Fixed comparison and finite differences

Every nonexact value comparison uses the contract gate:

`abs(actual_f32 - expected_f64) <= 2e-6 + 2e-6*abs(expected_f64)`.

The polynomial sweep prints its comparison count, maximum absolute error,
maximum fraction of this gate and corresponding fixture/query. Exact knots,
endpoints and singleton values use f32 bit equality, including negative zero;
they do not spend a numerical tolerance.

Finite differences are additional local controls with a preselected exactly
representable step `h=1/256`, not a universal C1 theorem. For t³ at knot t=1:
backward expected difference is `3-3h+h²`, forward is `3+3h+h²`.
Each estimate must match its independent finite-difference expression within
`1e-4`; each must lie within `0.012` of derivative 3, and their difference is
at most `0.024`. This reserves f32 output rounding divided by h and the explicit
O(h) one-sided truncation term.

For the asymmetric knot t=1, backward expected difference is
`4-4h+(19/27)h²`, forward is `0.5+2h-(13/32)h²`. Each has the same `1e-4`
estimate gate; distances to the appropriate endpoint derivative are bounded
by `0.016`, and their separation must exceed `3.4`. C0 samples at both knot
sides also match the independent polynomials and lie within `0.016` of -2.
Near first/last endpoints and adjacent-to-knot f32 queries are checked directly
against the polynomial with the standard value gate.
Global first/last derivative controls use the same h=1/256: t³ at -2 gives
forward `12-6h+h²`, and at 4 gives backward `48-12h+h²`. Each estimate must
match this independent finite-difference expression within `1e-3` and the
appropriate endpoint derivative within `0.048`. The larger estimate gate
reserves f32 rounding near value 64 divided by h; the derivative gate also
covers the explicit maximum truncation term 12h. These two endpoint checks
have their own printed maximum and do not alter the value comparison gate.

## Validation and executable resource probes

Negatives cover all four key fields with NaN, both infinities, exact +/-1e6
and +/-1000001, and the next f32 outside each bound. Count 0/1/1024/1025,
duplicate/decreasing/negative-zero versus positive-zero times, every nonfinite
query and neighboring out-of-range f32 queries are checked. Mixed-invalid cases
pin the deterministic order: count, then source index, each field in
Time/Value/InDerivative/OutDerivative order, then that index's time ordering.
No sort, deduplication or epsilon time merge is assumed.

Core-owned cfg(test) probes exercise the same constructor/search bodies as the
public API. Invalid input must reserve/copy zero keys. Successful construction
reports the actual try_reserve_exact call and actual retained Vec capacity,
bounded by 16 KiB, before fill. A controlled pre-allocator ReserveFailure proves
the error path, not operating-system allocator OOM. OverreserveOneKey requests
1025 keys (16400 bytes) for 1024 valid inputs on the real constructor path. The
same production 16 KiB guard checks actual Vec capacity and rejects before any
key copy; this does not lower the guard or fabricate a capacity value. Sampling all 1024 knots
and 1023 intervening brackets must take at most 11 binary-search iterations.
Repeated sampling must preserve owned-key pointer, length, capacity and bits.

No malformed private curve is fabricated merely to reach NonFiniteResult:
the admitted finite input domain keeps legitimate interpolation far below f32
overflow. No claim is made about allocator RSS or universally observable lack
of heap activity from a private loop counter; source review additionally checks
that sampling performs no allocation, locks, logging or I/O.

## Actual checks

Not yet run by the delegated author. Coordinating agent owns execution through
`tools/dev.ps1 -Agent 3`, exact command logs, formatting, Clippy, workspace tests,
release, ownership and CI. GPU/original/Unity/performance checks are not required
for this CPU-only native mathematics task and are not claimed here.
