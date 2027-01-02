use super::{DerivativeSide, Playback, RotationKey, RotationKeyError, SignMode, prepare};

const IDENTITY: [f32; 4] = [0.0, -0.0, 0.0, 1.0];
const QUARTER: [f32; 4] = [
    0.0,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    std::f32::consts::FRAC_1_SQRT_2,
];
const HALF: [f32; 4] = [0.0, 0.0, 1.0, 0.0];
const THREE_QUARTERS: [f32; 4] = [
    0.0,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    -std::f32::consts::FRAC_1_SQRT_2,
];

fn key(time_ticks: f32, value: [f32; 4]) -> RotationKey {
    RotationKey {
        time_ticks,
        value,
        incoming: [-0.0, -0.25, 1.0, 2.0],
        outgoing: [0.0, 0.75, -1.5, 0.125],
    }
}

fn negated(key: RotationKey) -> RotationKey {
    RotationKey {
        value: key.value.map(|component| -component),
        incoming: key.incoming.map(|component| -component),
        outgoing: key.outgoing.map(|component| -component),
        ..key
    }
}

fn key_bits(key: &RotationKey) -> (u32, [u32; 4], [u32; 4], [u32; 4]) {
    (
        key.time_ticks.to_bits(),
        key.value.map(f32::to_bits),
        key.incoming.map(f32::to_bits),
        key.outgoing.map(f32::to_bits),
    )
}

fn assert_keys(actual: &[RotationKey], expected: &[RotationKey]) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(key_bits(actual), key_bits(expected), "key {index}");
    }
}

fn assert_rejects(duration: u32, keys: &[RotationKey], expected: RotationKeyError) {
    assert_eq!(
        prepare(duration, Playback::Once, SignMode::ShortestArc, keys).err(),
        Some(expected),
    );
}

#[test]
fn shortest_arc_compares_each_key_with_the_adjusted_previous_key() {
    let coherent = [
        key(0.0, IDENTITY),
        key(0.5, QUARTER),
        key(1.25, HALF),
        key(2.0, THREE_QUARTERS),
    ];
    let authored = [
        coherent[0],
        negated(coherent[1]),
        coherent[2],
        negated(coherent[3]),
    ];
    let original = authored;

    let prepared = prepare(2, Playback::Once, SignMode::ShortestArc, &authored).unwrap();
    assert_eq!(prepared.duration_ticks(), 2);
    assert_eq!(prepared.playback(), Playback::Once);
    assert_eq!(prepared.sign_mode(), SignMode::ShortestArc);
    assert_keys(prepared.keys(), &coherent);
    assert_keys(&authored, &original);
}

#[test]
fn preserve_mode_keeps_bits_and_shortest_arc_leaves_the_first_sign_as_authored() {
    let near_unit_negative = [-0.0, 0.0, -0.0, -0.999_96];
    let first = key(-0.0, near_unit_negative);
    let authored = [first, key(1.0, IDENTITY)];
    let preserved = prepare(1, Playback::Once, SignMode::Preserve, &authored).unwrap();
    assert_eq!(preserved.sign_mode(), SignMode::Preserve);
    assert_keys(preserved.keys(), &authored);

    let adjusted = prepare(1, Playback::Once, SignMode::ShortestArc, &authored).unwrap();
    assert_keys(adjusted.keys(), &[first, negated(authored[1])]);
}

#[test]
fn half_turn_zero_dot_keeps_the_authored_sign_and_derivatives() {
    let reversed_half_turn = [-0.0, 0.0, -1.0, -0.0];
    let authored = [key(0.0, IDENTITY), key(1.0, reversed_half_turn)];
    let prepared = prepare(1, Playback::Once, SignMode::ShortestArc, &authored).unwrap();
    assert_keys(prepared.keys(), &authored);
}

#[test]
fn full_turn_loop_closes_in_orientation_and_keeps_the_negative_endpoint() {
    let authored = [
        key(0.0, IDENTITY),
        key(1.0, QUARTER),
        key(2.0, HALF),
        key(3.0, THREE_QUARTERS),
        key(4.0, IDENTITY.map(|component| -component)),
    ];
    for mode in [SignMode::Preserve, SignMode::ShortestArc] {
        let prepared = prepare(4, Playback::Loop, mode, &authored).unwrap();
        assert_eq!(prepared.playback(), Playback::Loop);
        assert_keys(prepared.keys(), &authored);
    }
}

#[test]
fn loop_compares_normalized_orientations_with_a_small_tolerance() {
    let near = [
        key(0.0, [0.0, 0.0, 0.0, 0.999_96]),
        key(1.0, [-0.0, 0.0, -0.000_05, -1.000_02]),
    ];
    let prepared = prepare(1, Playback::Loop, SignMode::Preserve, &near).unwrap();
    assert_keys(prepared.keys(), &near);

    let apart = [key(0.0, IDENTITY), key(1.0, [0.0, 0.0, 0.000_2, 1.0])];
    for mode in [SignMode::Preserve, SignMode::ShortestArc] {
        assert_eq!(
            prepare(1, Playback::Loop, mode, &apart).err(),
            Some(RotationKeyError::OpenLoop),
        );
        let once = prepare(1, Playback::Once, mode, &apart).unwrap();
        assert_keys(once.keys(), &apart);
    }
}

#[test]
fn duration_and_key_counts_have_inclusive_bounds() {
    let two = [key(0.0, IDENTITY), key(1.0, IDENTITY)];
    let shortest = prepare(1, Playback::Once, SignMode::Preserve, &two).unwrap();
    assert_keys(shortest.keys(), &two);

    for duration in [0, 60_001, u32::MAX] {
        assert_rejects(
            duration,
            &two,
            RotationKeyError::Duration { ticks: duration },
        );
    }

    assert_rejects(1, &[], RotationKeyError::KeyCount { received: 0 });
    assert_rejects(1, &two[..1], RotationKeyError::KeyCount { received: 1 });
    let too_many = [two[0]; 1025];
    assert_rejects(1, &too_many, RotationKeyError::KeyCount { received: 1025 });

    let mut largest: Vec<_> = (0_u16..1023)
        .map(|index| key(f32::from(index) / 2.0, IDENTITY))
        .collect();
    largest.push(key(60_000.0, IDENTITY));
    let longest = prepare(60_000, Playback::Once, SignMode::Preserve, &largest).unwrap();
    assert_keys(longest.keys(), &largest);
}

#[test]
fn times_require_finite_strictly_increasing_ticks_and_exact_endpoints() {
    let valid = [key(0.0, IDENTITY), key(1.0, QUARTER), key(2.0, HALF)];
    for time in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut bad = valid;
        bad[1].time_ticks = time;
        assert_rejects(2, &bad, RotationKeyError::NonFiniteTime { key: 1 });
    }
    for time in [0.0, -0.25] {
        let mut bad = valid;
        bad[1].time_ticks = time;
        assert_rejects(2, &bad, RotationKeyError::TimeNotIncreasing { key: 1 });
    }

    let mut bad = valid;
    bad[0].time_ticks = 0.25;
    assert_rejects(2, &bad, RotationKeyError::StartTime);
    let mut bad = valid;
    bad[2].time_ticks = f32::from_bits(2.0_f32.to_bits() - 1);
    assert_rejects(2, &bad, RotationKeyError::EndTime);
}

#[test]
fn near_unit_values_are_preserved_while_zero_and_out_of_tolerance_values_fail() {
    let inside = [
        key(0.0, [0.0, 0.0, 0.0, 0.999_96]),
        key(1.0, [0.0, 0.0, 0.0, 1.000_04]),
    ];
    let prepared = prepare(1, Playback::Once, SignMode::Preserve, &inside).unwrap();
    assert_keys(prepared.keys(), &inside);

    for length in [0.0, 0.999_94, 1.000_06, f32::MAX] {
        let bad = [inside[0], key(1.0, [0.0, 0.0, 0.0, length])];
        assert_rejects(1, &bad, RotationKeyError::NonUnitValue { key: 1 });
    }
}

#[test]
fn every_value_and_derivative_component_must_be_finite() {
    let valid = [key(0.0, IDENTITY), key(1.0, QUARTER)];
    for component in 0..4 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bad = valid;
            bad[1].value[component] = value;
            assert_rejects(
                1,
                &bad,
                RotationKeyError::NonFiniteValue { key: 1, component },
            );
            let mut bad = valid;
            bad[1].incoming[component] = value;
            assert_rejects(
                1,
                &bad,
                RotationKeyError::NonFiniteDerivative {
                    key: 1,
                    side: DerivativeSide::Incoming,
                    component,
                },
            );
            let mut bad = valid;
            bad[1].outgoing[component] = value;
            assert_rejects(
                1,
                &bad,
                RotationKeyError::NonFiniteDerivative {
                    key: 1,
                    side: DerivativeSide::Outgoing,
                    component,
                },
            );
        }
    }
}

#[test]
fn derivative_limit_is_inclusive_for_both_sides_and_signs() {
    let mut valid = [key(0.0, IDENTITY), key(1.0, QUARTER)];
    valid[1].incoming = [-1_000_000.0, 1_000_000.0, -1_000_000.0, 1_000_000.0];
    valid[1].outgoing = [1_000_000.0, -1_000_000.0, 1_000_000.0, -1_000_000.0];
    let prepared = prepare(1, Playback::Once, SignMode::ShortestArc, &valid).unwrap();
    assert_keys(prepared.keys(), &valid);

    let over_limit = f32::from_bits(1_000_000.0_f32.to_bits() + 1);
    for slope in [over_limit, -over_limit] {
        let mut bad = valid;
        bad[1].incoming[2] = slope;
        assert_rejects(
            1,
            &bad,
            RotationKeyError::DerivativeLimit {
                key: 1,
                side: DerivativeSide::Incoming,
                component: 2,
            },
        );
        let mut bad = valid;
        bad[1].outgoing[3] = slope;
        assert_rejects(
            1,
            &bad,
            RotationKeyError::DerivativeLimit {
                key: 1,
                side: DerivativeSide::Outgoing,
                component: 3,
            },
        );
    }
}

#[test]
fn final_key_failure_leaves_input_unchanged_and_a_corrected_retry_works() {
    let mut authored = [
        key(0.0, IDENTITY),
        negated(key(1.0, QUARTER)),
        key(2.0, HALF),
    ];
    let valid = authored;
    authored[2].outgoing[3] = f32::NAN;
    let original = authored;

    assert_rejects(
        2,
        &authored,
        RotationKeyError::NonFiniteDerivative {
            key: 2,
            side: DerivativeSide::Outgoing,
            component: 3,
        },
    );
    assert_keys(&authored, &original);

    authored[2] = valid[2];
    let adjusted = prepare(2, Playback::Once, SignMode::ShortestArc, &authored).unwrap();
    assert_keys(adjusted.keys(), &[valid[0], negated(valid[1]), valid[2]]);
}
