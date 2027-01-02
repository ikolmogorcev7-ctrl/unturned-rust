# NATIVE_SCALAR_HERMITE_V1 — native finite scalar curve

Root publication после INT015 source da9a67679a931dc5623c367826140444f42c79309e6c97f4335b90d0c05d0106, tree73001f62. Exact starting publication SHA передаётся ведущим после CI; SDK/Steam readonly, mutable paths только own D runtime.

После закрытого G016 memory gap вернуться к отложенному native scalar kernel (ранний G016-A).
Владелец Agent3 получает ТОЛЬКО явное исключение engine module, потому что renderer/GPU здесь не нужен.
Это native building block; source adapter/Unity evaluator/weighted/wrap/quaternion semantics остаются root.
C011 raw weighted_mode0 НЕ доказывает unweighted source semantics и не разрешает automatic source join.

### API, validation, storage

Новый `native_engine::animation_curve`, normal compile, без dependencies/features/Cargo edits:

- `ScalarHermiteKey { time:f32, value:f32, in_derivative:f32, out_derivative:f32 }` — Copy native input.
- `ScalarHermiteCurve::try_new(keys:&[ScalarHermiteKey]) -> Result<Self,CurveError>`;
  private immutable owned keys, borrowed `keys()`, `sample(time:f32)->Result<f32,CurveError>`.
- Typed fixed-size errors: Empty/TooManyKeys, NonFiniteKey{index,field}, OutOfBounds{index,field},
  NonIncreasingTime{index}, Allocation/Capacity, NonFiniteSampleTime, OutOfRange, NonFiniteResult.
  No String/Vec in errors; same first failing source index/field order on repeated construction.

Before allocation/copy: count1..=1024, every time/value/in/out finite и abs≤1_000_000;
strictly increasing times в caller order, без sorting/dedup/epsilon merging. -0/+0 times дубликаты.
Каждый dt вычислять `f64::from(t1)-f64::from(t0)`, require positive finite; не вводить arbitrary
minimum dt и не отвергать разные соседние f32 times из-за f32 subtraction/overflow.

`try_reserve_exact(count)` fallible; checked count*sizeof(Key)≤16KiB BEFORE reserve,
actual capacity*sizeof(Key)≤16KiB AFTER reserve и до fill. Не derived infallible Clone всей curve,
не Vec::with_capacity/collect/boxed allocation под видом fallible. Никакого второго interval Vec.
16KiB — retained key allocation bound, не allocator/RSS promise. Keys slice не позволяет mutation.

### Sampling — точная семантика

- Reject NaN/Inf query. Любое finite time за closed [first,last] => OutOfRange; без clamp/wrap/extrapolate.
  Это действует и для singleton: только численно equal key.time даёт original value bits.
- Exact endpoints И exact interior knots возвращают stored value f32 bits напрямую (включая -0).
- Bounded binary search (≤11 iterations для1024 keys), no linear scan; choose adjacent keys вокруг query.
  Sampling не выделяет память, не делает I/O, locks, logging, threads, pool или source lookups.
- Non-knot calculation: ВСЕ промежуточные значения f64. s=(q-t0)/dt; s2=s*s; s3=s2*s.
  h00=(2*s3-3*s2)+1; h10=(s3-2*s2)+s; h01=(-2*s3)+3*s2; h11=s3-s2.
  a=h00*v0; b=h10*(dt*out0); c=h01*v1; d=h11*(dt*in1).
  y=((a+b)+c)+d; fixed written order, no mul_add/FMA/fast-math/f32 intermediate.
  Check finite f64 and f32 representability, cast once, recheck finite f32. No output clamp:
  Hermite может overshoot input value bounds. Не выводить duration*slope в f32.

Derivative здесь value per time unit: left uses OUT derivative, right uses IN derivative;
dt multiplier обязателен при uneven gaps. Different in/out at a knot разрешают kink;
value continuity обязательна, derivative continuity только когда caller задал equal in/out.
API не интерпретирует Unity tangent modes, weights, step/infinite slopes, infinity/wrap codes,
clip metadata, quaternion/TRS/rig/frame/cache или playback. Нет нового source decode/original run.

### G017 meaningful acceptance

- Independent constant/affine/cubic p(t)=t^3; uneven gaps, asymmetric in/out выявляют swapped slopes/lost dt.
- Exact knot/end/singleton bits incl -0; adjacent times/outside range; NaN/Inf fields/queries;
  bounds exact/+1; duplicate/decreasing/±0 times; count0/1/1024/1025; fallible capacity; input unchanged.
- Analytical near-end values/end derivatives; both knot sides C0, equal tangents C1, deliberate kink.
  Finite differences только с заранее chosen step/tolerance, не universal C1 claim.
- Nonexact tolerance abs≤2e-6+2e-6*abs(expected_f64); expected polynomial independent of kernel.
  Deterministic repeat, search≤11 counter, real preflight/capacity probes, no giant allocations.
- Own Agent3 usual checks/CI; no GPU/original/FPS run needed for pure math.
