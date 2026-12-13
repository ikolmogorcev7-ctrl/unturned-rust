//! Scalar world-space oracle for the authored two-link leg.
//
// The bind leg points down from (1, 2, 0). The hip turns by a and the
// knee turns by another a. Their one-unit links therefore end at offsets
// (sin(a), -cos(a)) and (sin(2a), -cos(2a)). No clip, rig, or test output
// is read by this calculation.

pub(super) const TOLERANCE: f64 = 2e-5;
pub(super) const GROUND_Y: f64 = 1.25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Marker {
    Support,
    Hip,
    Knee,
    Toe,
    Heel,
    Brace,
}

pub(super) const COMMON: [Marker; 4] = [Marker::Support, Marker::Hip, Marker::Knee, Marker::Toe];

pub(super) fn local(marker: Marker, time: f64) -> [f64; 3] {
    let a = (30. * time).to_radians();
    let (sin_a, cos_a) = a.sin_cos();
    let (sin_double, cos_double) = (2. * a).sin_cos();
    let knee = [1. + sin_a, 2. - cos_a, 0.];
    let foot = [knee[0] + sin_double, knee[1] - cos_double, 0.5];
    match marker {
        Marker::Support => [-1., 0., 0.25],
        Marker::Hip => [1., 2., 0.],
        Marker::Knee => knee,
        Marker::Toe => foot,
        Marker::Heel => [foot[0], foot[1], 0.75],
        Marker::Brace => [1., 2., 0.5],
    }
}

pub(super) fn world(marker: Marker, time: f64) -> [f64; 3] {
    let [x, y, z] = local(marker, time);
    // Exact +90 degree yaw, followed by translation (4, 1.25, -3).
    [4. + z, GROUND_Y + y, -3. - x]
}

pub(super) fn error(actual: [f32; 3], expected: [f64; 3]) -> f64 {
    assert!(actual.iter().all(|value| value.is_finite()));
    actual
        .into_iter()
        .zip(expected)
        .map(|(value, want)| (f64::from(value) - want).abs())
        .fold(0., f64::max)
}
