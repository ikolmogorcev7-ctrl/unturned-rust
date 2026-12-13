use super::{DerivativeSide, Playback, VectorKey, VectorKeyError, VectorMode, prepare};

fn key(time_ticks: f32, value: [f32; 3]) -> VectorKey {
    VectorKey {
        time_ticks,
        value,
        incoming: [-0.0, -0.75, 0.125],
        outgoing: [0.25, 0.0, -1.5],
    }
}

fn assert_keys(actual: &[VectorKey], expected: &[VectorKey]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.time_ticks.to_bits(), expected.time_ticks.to_bits());
        assert_eq!(
            actual.value.map(f32::to_bits),
            expected.value.map(f32::to_bits)
        );
        assert_eq!(
            actual.incoming.map(f32::to_bits),
            expected.incoming.map(f32::to_bits)
        );
        assert_eq!(
            actual.outgoing.map(f32::to_bits),
            expected.outgoing.map(f32::to_bits)
        );
    }
}

fn assert_translation_error(duration: u32, keys: &[VectorKey], expected: VectorKeyError) {
    assert_eq!(
        prepare(
            duration,
            Playback::Once,
            VectorMode::TranslationOffset,
            keys
        )
        .err(),
        Some(expected)
    );
}

#[test]
fn translation_keeps_signed_offsets_and_both_derivatives_in_order() {
    let mode = VectorMode::TranslationOffset;
    assert_eq!(mode.neutral_value(), [0.0; 3]);

    let authored = [
        key(-0.0, [-2.0, -0.0, -0.25]),
        VectorKey {
            incoming: [-3.5, 0.5, 2.0],
            outgoing: [-0.0, -0.125, 3.75],
            ..key(f32::from_bits(1), [1.5, -2.0, 0.0])
        },
        key(1.0, [-5.0, 3.0, -4.5]),
    ];
    let mut input = authored;
    let prepared = prepare(1, Playback::Once, mode, &input).unwrap();
    assert_eq!(prepared.duration_ticks(), 1);
    assert_eq!(prepared.playback(), Playback::Once);
    assert_eq!(prepared.mode(), mode);
    assert_keys(&input, &authored);

    input[1] = key(0.75, [5.0, 6.0, 7.0]);
    assert_ne!(input[1], authored[1]);
    assert_keys(prepared.keys(), &authored);
}

#[test]
fn scale_uses_positive_factors_even_for_a_signed_rest_scale() {
    let mode = VectorMode::ScaleMultiplier;
    assert_eq!(mode.neutral_value(), [1.0; 3]);

    let authored = [key(0.0, [0.5, 2.0, 3.0]), key(1.0, [2.0, 1.0, 0.25])];
    let prepared = prepare(1, Playback::Once, mode, &authored).unwrap();
    assert_eq!(prepared.mode(), mode);
    assert_keys(prepared.keys(), &authored);

    // Check the meaning of the prepared factors with signed input from a caller.
    let [x, y, z] = prepared.keys()[0].value;
    let rest = [-2.0, 3.0, -4.0];
    assert_eq!([rest[0] * x, rest[1] * y, rest[2] * z], [-1.0, 6.0, -12.0]);

    let smallest_positive = [authored[0], key(1.0, [1.0, 1.0, f32::from_bits(1)])];
    let prepared = prepare(1, Playback::Once, mode, &smallest_positive).unwrap();
    assert_keys(prepared.keys(), &smallest_positive);
    for value in [0.0, -0.0, -0.25] {
        let mut bad = authored;
        bad[1].value[2] = value;
        assert_eq!(
            prepare(1, Playback::Once, mode, &bad).err(),
            Some(VectorKeyError::NonPositiveScale {
                key: 1,
                component: 2,
            })
        );
    }
}

#[test]
fn preparation_preserves_scale_derivatives_even_at_risk_of_crossing_zero() {
    let authored = [
        VectorKey {
            outgoing: [-8.0, 0.5, 0.0],
            ..key(0.0, [1.0; 3])
        },
        VectorKey {
            incoming: [8.0, 0.75, -0.0],
            ..key(1.0, [1.0; 3])
        },
    ];
    // These X keys would give 1 + (-8)/8 - 8/8 = -1 at the Hermite midpoint.
    // Preparation validates the stored keys. Playback owns the midpoint check.
    let prepared = prepare(1, Playback::Loop, VectorMode::ScaleMultiplier, &authored).unwrap();
    assert_keys(prepared.keys(), &authored);
}

#[test]
fn duration_and_record_count_have_inclusive_bounds() {
    let two = [key(0.0, [0.0; 3]), key(1.0, [0.0; 3])];
    let mode = VectorMode::TranslationOffset;
    let shortest = prepare(1, Playback::Once, mode, &two).unwrap();
    assert_keys(shortest.keys(), &two);

    for ticks in [0, 60_001, u32::MAX] {
        assert_translation_error(ticks, &two, VectorKeyError::Duration { ticks });
    }
    for received in [0, 1] {
        assert_translation_error(1, &two[..received], VectorKeyError::KeyCount { received });
    }

    let mut largest: Vec<_> = (0_u16..1023)
        .map(|index| key(f32::from(index), [0.0; 3]))
        .collect();
    largest.push(key(60_000.0, [0.0; 3]));
    let prepared = prepare(60_000, Playback::Loop, mode, &largest).unwrap();
    assert_keys(prepared.keys(), &largest);
    assert_eq!(std::mem::size_of_val(prepared.keys()), 40_960);

    largest.insert(1, key(0.5, [0.0; 3]));
    assert_translation_error(
        60_000,
        &largest,
        VectorKeyError::KeyCount { received: 1025 },
    );
}

#[test]
fn timestamps_must_be_finite_increasing_and_match_exact_endpoints() {
    let valid = [key(-0.0, [0.0; 3]), key(0.25, [0.0; 3]), key(1.0, [0.0; 3])];
    for time_ticks in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut bad = valid;
        bad[1].time_ticks = time_ticks;
        assert_translation_error(1, &bad, VectorKeyError::NonFiniteTime { key: 1 });
    }
    for time_ticks in [0.0, -0.125] {
        let mut bad = valid;
        bad[1].time_ticks = time_ticks;
        assert_translation_error(1, &bad, VectorKeyError::TimeNotIncreasing { key: 1 });
    }

    let mut bad = valid;
    bad[0].time_ticks = f32::from_bits(1);
    assert_translation_error(1, &bad, VectorKeyError::StartTime);
    let mut bad = valid;
    bad[2].time_ticks = f32::from_bits(1.0_f32.to_bits() - 1);
    assert_translation_error(1, &bad, VectorKeyError::EndTime);
}

#[test]
fn loops_check_every_endpoint_component_with_numerical_equality() {
    let mut first = key(0.0, [1.25, 2.0, 3.0]);
    first.incoming[2] = -2.0;
    let mut last = key(1.0, first.value);
    last.outgoing[2] = 4.0;

    for mode in [VectorMode::TranslationOffset, VectorMode::ScaleMultiplier] {
        let closed = [first, last];
        let prepared = prepare(1, Playback::Loop, mode, &closed).unwrap();
        assert_eq!(prepared.playback(), Playback::Loop);
        assert_keys(prepared.keys(), &closed);

        for component in 0..3 {
            let mut open = closed;
            open[1].value[component] = f32::from_bits(last.value[component].to_bits() + 1);
            assert_eq!(
                prepare(1, Playback::Loop, mode, &open).err(),
                Some(VectorKeyError::OpenLoop)
            );
            let prepared = prepare(1, Playback::Once, mode, &open).unwrap();
            assert_keys(prepared.keys(), &open);
        }
    }

    let signed_zero = [key(-0.0, [1.0, -0.0, 1.0]), key(1.0, [1.0, 0.0, 1.0])];
    let prepared = prepare(
        1,
        Playback::Loop,
        VectorMode::TranslationOffset,
        &signed_zero,
    )
    .unwrap();
    assert_keys(prepared.keys(), &signed_zero);
}

#[test]
fn nonfinite_components_reject_the_whole_track() {
    let valid = [key(0.0, [-4.0, 1.0, 3.0]), key(1.0, [-2.0, 2.0, -0.0])];
    for component in 0..3 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bad = valid;
            bad[1].value[component] = value;
            assert_translation_error(
                1,
                &bad,
                VectorKeyError::NonFiniteValue { key: 1, component },
            );

            let mut bad = valid;
            bad[1].incoming[component] = value;
            assert_translation_error(
                1,
                &bad,
                VectorKeyError::NonFiniteDerivative {
                    key: 1,
                    side: DerivativeSide::Incoming,
                    component,
                },
            );

            let mut bad = valid;
            bad[1].outgoing[component] = value;
            let original = bad;
            assert_translation_error(
                1,
                &bad,
                VectorKeyError::NonFiniteDerivative {
                    key: 1,
                    side: DerivativeSide::Outgoing,
                    component,
                },
            );
            assert_keys(&bad, &original);
        }
    }
}

#[test]
fn magnitude_limit_applies_to_values_and_both_derivatives() {
    let limit = 1_000_000.0_f32;
    let beyond = f32::from_bits(limit.to_bits() + 1);
    let valid = [
        key(0.0, [-4.0, 1.0, 3.0]),
        VectorKey {
            incoming: [limit, 0.5, -limit],
            outgoing: [-limit, -0.25, limit],
            ..key(1.0, [-limit, limit, 0.75])
        },
    ];
    let prepared = prepare(1, Playback::Once, VectorMode::TranslationOffset, &valid).unwrap();
    assert_keys(prepared.keys(), &valid);

    for value in [-beyond, beyond] {
        let mut bad = valid;
        bad[1].value[2] = value;
        assert_translation_error(
            1,
            &bad,
            VectorKeyError::ValueLimit {
                key: 1,
                component: 2,
            },
        );

        let mut bad = valid;
        bad[1].incoming[2] = value;
        assert_translation_error(
            1,
            &bad,
            VectorKeyError::DerivativeLimit {
                key: 1,
                side: DerivativeSide::Incoming,
                component: 2,
            },
        );

        let mut bad = valid;
        bad[1].outgoing[2] = value;
        assert_translation_error(
            1,
            &bad,
            VectorKeyError::DerivativeLimit {
                key: 1,
                side: DerivativeSide::Outgoing,
                component: 2,
            },
        );
    }
}
