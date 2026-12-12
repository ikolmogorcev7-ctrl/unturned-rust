//! Authored analytic references; expected values do not call the Hermite kernel.

use super::*;

const ABS_TOLERANCE: f64 = 2e-6;
const REL_TOLERANCE: f64 = 2e-6;

fn key(time: f32, value: f32, in_derivative: f32, out_derivative: f32) -> ScalarHermiteKey {
    ScalarHermiteKey {
        time,
        value,
        in_derivative,
        out_derivative,
    }
}

fn cubic_keys() -> [ScalarHermiteKey; 4] {
    [
        key(-2.0, -8.0, 12.0, 12.0),
        key(-0.5, -0.125, 0.75, 0.75),
        key(1.25, 1.953125, 4.6875, 4.6875),
        key(4.0, 64.0, 48.0, 48.0),
    ]
}

fn asymmetric_keys() -> [ScalarHermiteKey; 3] {
    [
        key(-2.0, 3.0, 9.0, -1.0),
        key(1.0, -2.0, 4.0, 0.5),
        key(5.0, 6.0, -3.0, 7.0),
    ]
}

fn cubic(time: f64) -> f64 {
    time * time * time
}

fn asymmetric(time: f64) -> f64 {
    if time <= 1.0 {
        let x = time + 2.0;
        3.0 - x - (7.0 / 3.0) * x * x + (19.0 / 27.0) * x * x * x
    } else {
        let x = time - 1.0;
        -2.0 + 0.5 * x + 2.0 * x * x - (13.0 / 32.0) * x * x * x
    }
}

fn next_up(value: f32) -> f32 {
    assert!(value.is_finite());
    if value == 0.0 {
        f32::from_bits(1)
    } else if value > 0.0 {
        f32::from_bits(value.to_bits() + 1)
    } else {
        f32::from_bits(value.to_bits() - 1)
    }
}

fn next_down(value: f32) -> f32 {
    -next_up(-value)
}

fn key_bits(keys: &[ScalarHermiteKey]) -> Vec<[u32; 4]> {
    keys.iter()
        .map(|k| {
            [
                k.time.to_bits(),
                k.value.to_bits(),
                k.in_derivative.to_bits(),
                k.out_derivative.to_bits(),
            ]
        })
        .collect()
}

fn close(actual: f32, expected: f64) -> (f64, f64) {
    assert!(
        actual.is_finite(),
        "nonfinite actual for expected {expected}"
    );
    assert!(expected.is_finite());
    let error = (f64::from(actual) - expected).abs();
    let tolerance = ABS_TOLERANCE + REL_TOLERANCE * expected.abs();
    assert!(
        error <= tolerance,
        "actual={actual:.17e}, expected={expected:.17e}, error={error:.17e}, gate={tolerance:.17e}"
    );
    (error, error / tolerance)
}

#[derive(Default)]
struct NumericalSummary {
    comparisons: usize,
    max_absolute: f64,
    max_fraction: f64,
    worst_absolute: (&'static str, f32),
    worst_fraction: (&'static str, f32),
}

impl NumericalSummary {
    fn compare(&mut self, label: &'static str, time: f32, actual: f32, expected: f64) {
        let (error, fraction) = close(actual, expected);
        self.comparisons += 1;
        if error > self.max_absolute {
            self.max_absolute = error;
            self.worst_absolute = (label, time);
        }
        if fraction > self.max_fraction {
            self.max_fraction = fraction;
            self.worst_fraction = (label, time);
        }
    }
}

#[test]
fn independent_polynomial_sweeps_and_hand_computed_anchors() {
    let constant = ScalarHermiteCurve::try_new(&[
        key(-4.0, 2.5, 0.0, 0.0),
        key(-1.5, 2.5, 0.0, 0.0),
        key(6.0, 2.5, 0.0, 0.0),
    ])
    .unwrap();
    let affine = ScalarHermiteCurve::try_new(&[
        key(-3.0, -8.75, 1.75, 1.75),
        key(-0.25, -3.9375, 1.75, 1.75),
        key(2.5, 0.875, 1.75, 1.75),
        key(9.0, 12.25, 1.75, 1.75),
    ])
    .unwrap();
    let third_degree = ScalarHermiteCurve::try_new(&cubic_keys()).unwrap();
    let cancellation = ScalarHermiteCurve::try_new(&[
        key(-100.0, -1_000_000.0, 30_000.0, 30_000.0),
        key(90.0, 729_000.0, 24_300.0, 24_300.0),
    ])
    .unwrap();
    let unequal = ScalarHermiteCurve::try_new(&asymmetric_keys()).unwrap();
    let mut summary = NumericalSummary::default();
    for step in 0..=160 {
        let time = -4.0 + step as f32 / 16.0;
        summary.compare("constant", time, constant.sample(time).unwrap(), 2.5);
    }
    for step in 0..=192 {
        let time = -3.0 + step as f32 / 16.0;
        summary.compare(
            "affine",
            time,
            affine.sample(time).unwrap(),
            1.75 * f64::from(time) - 3.5,
        );
    }
    for step in 0..=128 {
        let time = -2.0 + step as f32 * (3.0 / 64.0);
        summary.compare(
            "cubic",
            time,
            third_degree.sample(time).unwrap(),
            cubic(f64::from(time)),
        );
    }
    for step in 0..=224 {
        let time = -2.0 + step as f32 / 32.0;
        summary.compare(
            "asymmetric",
            time,
            unequal.sample(time).unwrap(),
            asymmetric(f64::from(time)),
        );
    }
    for (time, expected) in [
        (-1.0, 10.0 / 27.0),
        (-0.5, -1.375),
        (0.0, -73.0 / 27.0),
        (2.0, 0.09375),
        (3.0, 3.75),
        (4.0, 6.53125),
    ] {
        summary.compare("hand-anchor", time, unequal.sample(time).unwrap(), expected);
    }
    for time in [
        -99.5, -50.0, -1.0, -0.125, -0.0001, 0.0, 0.0001, 0.125, 1.0, 50.0, 89.5,
    ] {
        summary.compare(
            "high-range-cubic",
            time,
            cancellation.sample(time).unwrap(),
            cubic(f64::from(time)),
        );
    }
    for k in cubic_keys() {
        for time in [next_down(k.time), next_up(k.time)] {
            if (-2.0..=4.0).contains(&time) {
                summary.compare(
                    "cubic-adjacent",
                    time,
                    third_degree.sample(time).unwrap(),
                    cubic(f64::from(time)),
                );
            }
        }
    }
    let h = 1.0_f32 / 1024.0;
    for time in [-2.0 + h, 4.0 - h] {
        summary.compare(
            "near-endpoint",
            time,
            third_degree.sample(time).unwrap(),
            cubic(f64::from(time)),
        );
    }
    println!(
        "GPU017 analytic comparisons={} max_absolute={:.17e} at {} q={:.9e} max_gate_fraction={:.17e} at {} q={:.9e}; gate=2e-6+2e-6*abs(expected)",
        summary.comparisons,
        summary.max_absolute,
        summary.worst_absolute.0,
        summary.worst_absolute.1,
        summary.max_fraction,
        summary.worst_fraction.0,
        summary.worst_fraction.1,
    );
}

#[test]
fn exact_knots_endpoints_and_singletons_preserve_original_signed_zero_bits() {
    let keys = [
        key(-3.0, -0.0, 10.0, -2.0),
        key(-0.0, -0.0, 3.0, -7.0),
        key(2.0, 0.0, 2.0, -4.0),
        key(5.0, -0.0, -1.0, 8.0),
    ];
    let curve = ScalarHermiteCurve::try_new(&keys).unwrap();
    for _ in 0..8 {
        for k in keys {
            assert_eq!(curve.sample(k.time).unwrap().to_bits(), k.value.to_bits());
        }
        assert_eq!(curve.sample(0.0).unwrap().to_bits(), (-0.0_f32).to_bits());
    }
    for k in [key(-0.0, -0.0, 2.0, 9.0), key(2.0, -0.0, 3.0, -5.0)] {
        let singleton = ScalarHermiteCurve::try_new(&[k]).unwrap();
        assert_eq!(
            singleton.sample(k.time).unwrap().to_bits(),
            k.value.to_bits()
        );
        if k.time == 0.0 {
            assert_eq!(singleton.sample(0.0).unwrap().to_bits(), k.value.to_bits());
        }
        for query in [next_down(k.time), next_up(k.time)] {
            assert_eq!(singleton.sample(query), Err(CurveError::OutOfRange));
        }
        for query in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                singleton.sample(query),
                Err(CurveError::NonFiniteSampleTime)
            );
        }
    }
}

#[test]
fn distinct_adjacent_and_subnormal_times_have_no_artificial_minimum_duration() {
    for time in [-1_000_000.0_f32, -1.0, -0.0, 1.0] {
        let following = next_up(time);
        let curve = ScalarHermiteCurve::try_new(&[
            key(time, -0.0, 0.0, 0.0),
            key(following, 0.25, 0.0, 0.0),
        ])
        .unwrap();
        assert_eq!(curve.sample(time).unwrap().to_bits(), (-0.0_f32).to_bits());
        assert_eq!(
            curve.sample(following).unwrap().to_bits(),
            0.25_f32.to_bits()
        );
        assert_eq!(curve.sample(next_down(time)), Err(CurveError::OutOfRange));
        assert_eq!(
            curve.sample(next_up(following)),
            Err(CurveError::OutOfRange)
        );
    }
    let tiny = f32::from_bits(1);
    for keys in [
        [
            key(0.0, -1.0, 0.0, 0.0),
            key(f32::from_bits(2), 1.0, 0.0, 0.0),
        ],
        [
            key(-f32::from_bits(2), -1.0, 0.0, 0.0),
            key(-0.0, 1.0, 0.0, 0.0),
        ],
    ] {
        let curve = ScalarHermiteCurve::try_new(&keys).unwrap();
        let query = if keys[0].time == 0.0 { tiny } else { -tiny };
        close(curve.sample(query).unwrap(), 0.0);
    }
}

fn replace_field(key: &mut ScalarHermiteKey, field: CurveField, value: f32) {
    match field {
        CurveField::Time => key.time = value,
        CurveField::Value => key.value = value,
        CurveField::InDerivative => key.in_derivative = value,
        CurveField::OutDerivative => key.out_derivative = value,
    }
}

const FIELDS: [CurveField; 4] = [
    CurveField::Time,
    CurveField::Value,
    CurveField::InDerivative,
    CurveField::OutDerivative,
];

#[test]
fn every_key_field_rejects_nonfinite_and_out_of_bound_values() {
    for field in FIELDS {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut keys = [key(-2.0, 1.0, 2.0, 3.0), key(2.0, 4.0, 5.0, 6.0)];
            replace_field(&mut keys[1], field, bad);
            assert_eq!(
                ScalarHermiteCurve::try_new(&keys).err(),
                Some(CurveError::NonFiniteKey { index: 1, field })
            );
        }
        for bad in [
            -1_000_001.0,
            1_000_001.0,
            next_down(-1_000_000.0),
            next_up(1_000_000.0),
        ] {
            let mut keys = [key(0.0, 1.0, 2.0, 3.0)];
            replace_field(&mut keys[0], field, bad);
            assert_eq!(
                ScalarHermiteCurve::try_new(&keys).err(),
                Some(CurveError::OutOfBounds { index: 0, field })
            );
        }
        for boundary in [-1_000_000.0, 1_000_000.0] {
            let mut keys = [key(0.0, 1.0, 2.0, 3.0)];
            replace_field(&mut keys[0], field, boundary);
            let curve = ScalarHermiteCurve::try_new(&keys).unwrap();
            assert_eq!(key_bits(curve.keys()), key_bits(&keys));
            assert_eq!(
                curve.sample(keys[0].time).unwrap().to_bits(),
                keys[0].value.to_bits()
            );
        }
    }
}

#[test]
fn sample_rejects_nonfinite_and_neighboring_outside_queries_without_clamping() {
    let curve = ScalarHermiteCurve::try_new(&cubic_keys()).unwrap();
    for time in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(curve.sample(time), Err(CurveError::NonFiniteSampleTime));
    }
    for time in [next_down(-2.0), next_up(4.0), -1_000_000.0, 1_000_000.0] {
        assert_eq!(curve.sample(time), Err(CurveError::OutOfRange));
    }
}

#[test]
fn counts_ordering_and_combined_invalid_input_have_deterministic_precedence() {
    assert_eq!(
        ScalarHermiteCurve::try_new(&[]).err(),
        Some(CurveError::Empty)
    );
    let too_many = [key(f32::NAN, f32::NAN, f32::NAN, f32::NAN); 1025];
    assert_eq!(
        ScalarHermiteCurve::try_new(&too_many).err(),
        Some(CurveError::TooManyKeys)
    );
    let full: Vec<_> = (0..1024)
        .map(|i| key(i as f32, i as f32, 1.0, 1.0))
        .collect();
    assert_eq!(
        ScalarHermiteCurve::try_new(&full).unwrap().keys().len(),
        1024
    );
    for times in [[1.0, 1.0], [1.0, -1.0], [-0.0, 0.0], [0.0, -0.0]] {
        let keys = [key(times[0], 0.0, 0.0, 0.0), key(times[1], 0.0, 0.0, 0.0)];
        assert_eq!(
            ScalarHermiteCurve::try_new(&keys).err(),
            Some(CurveError::NonIncreasingTime { index: 1 })
        );
    }
    for _ in 0..16 {
        for (first, &first_field) in FIELDS.iter().enumerate() {
            let mut keys = [key(-1.0, 0.0, 0.0, 0.0), key(1.0, 0.0, 0.0, 0.0)];
            for &field in &FIELDS[first..] {
                replace_field(&mut keys[0], field, f32::NAN);
            }
            keys[1].time = f32::NAN;
            assert_eq!(
                ScalarHermiteCurve::try_new(&keys).err(),
                Some(CurveError::NonFiniteKey {
                    index: 0,
                    field: first_field
                })
            );
        }
        // Earlier source index wins over a later nonfinite field.
        let keys = [
            key(-1.0, 1_000_001.0, 0.0, 0.0),
            key(f32::NAN, 0.0, 0.0, 0.0),
        ];
        assert_eq!(
            ScalarHermiteCurve::try_new(&keys).err(),
            Some(CurveError::OutOfBounds {
                index: 0,
                field: CurveField::Value
            })
        );
        // Field order also wins when the earlier field is finite but out of bounds.
        for (first, &first_field) in FIELDS.iter().enumerate() {
            let mut keys = [key(0.0, 0.0, 0.0, 0.0)];
            replace_field(&mut keys[0], first_field, 1_000_001.0);
            for &later in &FIELDS[first + 1..] {
                replace_field(&mut keys[0], later, f32::NAN);
            }
            assert_eq!(
                ScalarHermiteCurve::try_new(&keys).err(),
                Some(CurveError::OutOfBounds {
                    index: 0,
                    field: first_field
                })
            );
        }
        // The current index's fields are checked before its ordering relation.
        let keys = [key(1.0, 0.0, 0.0, 0.0), key(0.0, f32::NAN, 0.0, 0.0)];
        assert_eq!(
            ScalarHermiteCurve::try_new(&keys).err(),
            Some(CurveError::NonFiniteKey {
                index: 1,
                field: CurveField::Value
            })
        );
        // After its valid fields, current ordering fails before later fields.
        let keys = [
            key(1.0, 0.0, 0.0, 0.0),
            key(0.0, 0.0, 0.0, 0.0),
            key(f32::NAN, 0.0, 0.0, 0.0),
        ];
        assert_eq!(
            ScalarHermiteCurve::try_new(&keys).err(),
            Some(CurveError::NonIncreasingTime { index: 1 })
        );
    }
}

#[test]
fn construction_preserves_input_and_owns_independent_immutable_key_storage() {
    let mut authored = asymmetric_keys();
    let before = key_bits(&authored);
    let curve = ScalarHermiteCurve::try_new(&authored).unwrap();
    assert_eq!(key_bits(&authored), before);
    assert_eq!(key_bits(curve.keys()), before);
    assert_ne!(curve.keys().as_ptr(), authored.as_ptr());
    let pointer = curve.keys().as_ptr();
    authored[0].value = 100.0;
    authored[1].out_derivative = -100.0;
    assert_ne!(key_bits(&authored), before);
    for _ in 0..128 {
        assert_eq!(curve.keys().as_ptr(), pointer);
        assert_eq!(key_bits(curve.keys()), before);
        close(curve.sample(2.0).unwrap(), 0.09375);
    }
}

#[test]
fn constructor_probes_cover_real_reserve_capacity_and_zero_copy_failure_paths() {
    // A bad last key must not hide an early allocation behind validation of
    // the preceding 1023 keys. Exercise every field at the maximum count.
    for field in FIELDS {
        for bad in [f32::NAN, 1_000_001.0] {
            let mut keys: Vec<_> = (0..1024).map(|i| key(i as f32, 0.0, 0.0, 0.0)).collect();
            replace_field(&mut keys[1023], field, bad);
            let mut probe = ConstructionProbe::default();
            assert!(
                ScalarHermiteCurve::try_new_with_probe(&keys, ConstructionFault::None, &mut probe)
                    .is_err()
            );
            assert_eq!(probe.validated_keys, 1023);
            assert_eq!(probe.reserve_attempts, 0);
            assert_eq!(probe.reserve_calls, 0);
            assert_eq!(probe.copied_keys, 0);
            assert!(!probe.capacity_checked);
        }
    }
    let mut late_duplicate: Vec<_> = (0..1024).map(|i| key(i as f32, 0.0, 0.0, 0.0)).collect();
    late_duplicate[1023].time = 1022.0;
    let mut late_probe = ConstructionProbe::default();
    assert_eq!(
        ScalarHermiteCurve::try_new_with_probe(
            &late_duplicate,
            ConstructionFault::None,
            &mut late_probe
        )
        .err(),
        Some(CurveError::NonIncreasingTime { index: 1023 })
    );
    assert_eq!(late_probe.validated_keys, 1023);
    assert_eq!(late_probe.reserve_calls, 0);
    assert_eq!(late_probe.copied_keys, 0);
    assert!(!late_probe.capacity_checked);
    for keys in [
        Vec::new(),
        vec![key(f32::NAN, 0.0, 0.0, 0.0)],
        vec![key(0.0, 0.0, 0.0, 0.0); 2],
        vec![key(0.0, 0.0, 0.0, 0.0); 1025],
    ] {
        let mut probe = ConstructionProbe::default();
        assert!(
            ScalarHermiteCurve::try_new_with_probe(&keys, ConstructionFault::None, &mut probe)
                .is_err()
        );
        assert_eq!(probe.reserve_attempts, 0);
        assert_eq!(probe.reserve_calls, 0);
        assert_eq!(probe.copied_keys, 0);
        assert!(!probe.capacity_checked);
    }
    let keys = cubic_keys();
    let mut refused = ConstructionProbe::default();
    assert_eq!(
        ScalarHermiteCurve::try_new_with_probe(
            &keys,
            ConstructionFault::ReserveFailure,
            &mut refused
        )
        .err(),
        Some(CurveError::Allocation)
    );
    assert!(refused.preflight_passed);
    assert_eq!(refused.validated_keys, keys.len());
    assert_eq!(refused.reserve_attempts, 1);
    assert_eq!(refused.reserve_calls, 0);
    assert_eq!(refused.copied_keys, 0);
    let full: Vec<_> = (0..1024).map(|i| key(i as f32, 0.0, 0.0, 0.0)).collect();
    let mut capacity = ConstructionProbe::default();
    assert_eq!(
        ScalarHermiteCurve::try_new_with_probe(
            &full,
            ConstructionFault::OverreserveOneKey,
            &mut capacity
        )
        .err(),
        Some(CurveError::Capacity)
    );
    assert!(capacity.capacity_checked);
    assert_eq!(capacity.reserve_attempts, 1);
    assert_eq!(capacity.reserve_calls, 1);
    assert!(capacity.actual_capacity >= 1025);
    assert_eq!(
        capacity.actual_capacity_bytes,
        capacity.actual_capacity * std::mem::size_of::<ScalarHermiteKey>()
    );
    assert!(capacity.actual_capacity_bytes > 16 * 1024);
    assert_eq!(capacity.copied_keys, 0);
    let mut success = ConstructionProbe::default();
    let curve =
        ScalarHermiteCurve::try_new_with_probe(&full, ConstructionFault::None, &mut success)
            .unwrap();
    assert_eq!(std::mem::size_of::<ScalarHermiteKey>(), 16);
    assert_eq!(success.validated_keys, 1024);
    assert_eq!(success.preflight_bytes, 16 * 1024);
    assert!(success.preflight_passed);
    assert_eq!(success.reserve_attempts, 1);
    assert_eq!(success.reserve_calls, 1);
    assert_eq!(success.copied_keys, 1024);
    assert!(success.capacity_checked);
    assert_eq!(success.actual_capacity, curve.keys().len());
    assert_eq!(success.actual_capacity_bytes, 16 * 1024);
    println!(
        "GPU017 storage actual_keys={} actual_capacity={} retained_bytes={} reserve_calls={} copied={} invalid_preflight_reserve=0/copy=0 controlled_capacity_copy=0",
        curve.keys().len(),
        success.actual_capacity,
        success.actual_capacity_bytes,
        success.reserve_calls,
        success.copied_keys
    );
}

#[test]
fn all_maximum_count_knots_and_brackets_use_the_actual_bounded_binary_search() {
    let keys: Vec<_> = (0..1024)
        .map(|i| key(i as f32, i as f32, 1.0, 1.0))
        .collect();
    let curve = ScalarHermiteCurve::try_new(&keys).unwrap();
    let before = key_bits(curve.keys());
    let pointer = curve.keys().as_ptr();
    let mut maximum = 0;
    let mut comparisons = 0;
    for _ in 0..2 {
        for i in (0..1024).rev() {
            let time = i as f32;
            let mut probe = SampleProbe::default();
            let actual = curve.sample_with_probe(time, &mut probe).unwrap();
            assert_eq!(actual.to_bits(), time.to_bits());
            assert_eq!(probe.exact_knot, Some(i));
            assert!(probe.search_iterations <= 11);
            maximum = maximum.max(probe.search_iterations);
            comparisons += 1;
        }
        for i in 0..1023 {
            let time = i as f32 + 0.5;
            let mut probe = SampleProbe::default();
            close(
                curve.sample_with_probe(time, &mut probe).unwrap(),
                f64::from(time),
            );
            assert_eq!(probe.bracket, Some([i, i + 1]));
            assert_eq!(probe.exact_knot, None);
            assert!(probe.search_iterations <= 11);
            maximum = maximum.max(probe.search_iterations);
            comparisons += 1;
        }
    }
    assert_eq!(curve.keys().as_ptr(), pointer);
    assert_eq!(key_bits(curve.keys()), before);
    println!(
        "GPU017 actual binary search comparisons={comparisons} max_iterations={maximum} contract_max=11 unchanged_key_pointer/length/bits=true"
    );
}

#[test]
fn local_c0_conditional_c1_and_deliberate_kink_match_pinned_difference_controls() {
    const H: f64 = 1.0 / 256.0;
    const DIFFERENCE_GATE: f64 = 1e-4;
    let smooth = ScalarHermiteCurve::try_new(&[
        key(-2.0, -8.0, 12.0, 12.0),
        key(1.0, 1.0, 3.0, 3.0),
        key(3.0, 27.0, 27.0, 27.0),
    ])
    .unwrap();
    let kink = ScalarHermiteCurve::try_new(&asymmetric_keys()).unwrap();
    let left_time = (1.0 - H) as f32;
    let right_time = (1.0 + H) as f32;
    let mut max_difference_error = 0.0_f64;
    for (
        curve,
        center,
        left_expected,
        right_expected,
        left_derivative,
        right_derivative,
        derivative_gate,
    ) in [
        (
            &smooth,
            1.0,
            3.0 - 3.0 * H + H * H,
            3.0 + 3.0 * H + H * H,
            3.0,
            3.0,
            0.012,
        ),
        (
            &kink,
            -2.0,
            4.0 - 4.0 * H + (19.0 / 27.0) * H * H,
            0.5 + 2.0 * H - (13.0 / 32.0) * H * H,
            4.0,
            0.5,
            0.016,
        ),
    ] {
        let at_knot = f64::from(curve.sample(1.0).unwrap());
        assert_eq!(at_knot, center);
        let left = f64::from(curve.sample(left_time).unwrap());
        let right = f64::from(curve.sample(right_time).unwrap());
        let backward = (at_knot - left) / H;
        let forward = (right - at_knot) / H;
        for (estimate, expected) in [(backward, left_expected), (forward, right_expected)] {
            let error = (estimate - expected).abs();
            assert!(
                error <= DIFFERENCE_GATE,
                "finite difference {estimate} vs {expected}: {error}"
            );
            max_difference_error = max_difference_error.max(error);
        }
        assert!((backward - left_derivative).abs() <= derivative_gate);
        assert!((forward - right_derivative).abs() <= derivative_gate);
        if center == 1.0 {
            assert!((backward - forward).abs() <= 0.024);
            close(left as f32, cubic(f64::from(left_time)));
            close(right as f32, cubic(f64::from(right_time)));
        } else {
            assert!((backward - forward).abs() > 3.4);
            assert!((left - center).abs() <= 0.016);
            assert!((right - center).abs() <= 0.016);
            close(left as f32, asymmetric(f64::from(left_time)));
            close(right as f32, asymmetric(f64::from(right_time)));
        }
    }
    println!(
        "GPU017 one-sided finite differences=4 h={H:.17e} max_difference_error={max_difference_error:.17e} fixed_gate={DIFFERENCE_GATE:.17e}; conditional_C1_and_explicit_kink=true"
    );
    let endpoints = ScalarHermiteCurve::try_new(&cubic_keys()).unwrap();
    let forward = (f64::from(endpoints.sample((-2.0 + H) as f32).unwrap()) + 8.0) / H;
    let backward = (64.0 - f64::from(endpoints.sample((4.0 - H) as f32).unwrap())) / H;
    let endpoint_difference_gate = 1e-3;
    let mut endpoint_max_error = 0.0_f64;
    for (estimate, expected, slope) in [
        (forward, 12.0 - 6.0 * H + H * H, 12.0),
        (backward, 48.0 - 12.0 * H + H * H, 48.0),
    ] {
        let error = (estimate - expected).abs();
        assert!(error <= endpoint_difference_gate);
        assert!((estimate - slope).abs() <= 0.048);
        endpoint_max_error = endpoint_max_error.max(error);
    }
    println!(
        "GPU017 global-endpoint finite differences=2 h={H:.17e} max_difference_error={endpoint_max_error:.17e} fixed_gate={endpoint_difference_gate:.17e} slope_gate=0.048"
    );
}

#[test]
fn overshoot_is_not_clamped_and_duration_times_derivative_is_f64() {
    for (times, derivatives, expected) in [
        ([0.0, 2.0], [10.0, -10.0], 5.0_f64),
        (
            [-1_000_000.0, 1_000_000.0],
            [1_000_000.0, -1_000_000.0],
            5e11_f64,
        ),
    ] {
        let curve = ScalarHermiteCurve::try_new(&[
            key(times[0], 0.0, 0.0, derivatives[0]),
            key(times[1], 0.0, derivatives[1], 0.0),
        ])
        .unwrap();
        let query = ((f64::from(times[0]) + f64::from(times[1])) * 0.5) as f32;
        close(curve.sample(query).unwrap(), expected);
    }
    // At the midpoint, the independent identity is dt*(out-in)/8.
    // f32 staging rounds the two products before cancellation and yields 8192.
    let cancellation = ScalarHermiteCurve::try_new(&[
        key(0.0, 0.0, 0.0, 1_000_000.0),
        key(999_999.0, 0.0, next_down(1_000_000.0), 0.0),
    ])
    .unwrap();
    let expected = 7812.4921875_f64;
    let actual = cancellation.sample(499_999.5).unwrap();
    close(actual, expected);
    assert_eq!(actual.to_bits(), (expected as f32).to_bits());
    println!(
        "GPU017 independent duration/slope cancellation actual={actual:.9e} expected={expected:.9e} f32_staging_wrong=8192 exact_bits=true"
    );
}
