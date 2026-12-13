//! Independent scalar Bézier and bind-space geometry for GPU-027.
use super::{BIND_POINTS, CHILD_WEIGHTS, DURATION, MODEL_OFFSET, ORDERS, PARENT_OFFSET, SCALE};

pub(super) type Point = [f64; 3];
pub(super) type Quaternion = [f64; 4];
pub(super) type Positions = [Vec<Point>; 2];
pub(super) const TOLERANCE: f64 = 3e-5;

#[derive(Clone, Copy)]
pub(super) enum Variant {
    Correct,
    RawQuaternion,
    RotationBeforeScale,
}

fn mix<const N: usize>(a: [f64; N], b: [f64; N], u: f64) -> [f64; N] {
    std::array::from_fn(|i| (1. - u) * a[i] + u * b[i])
}

pub(super) fn raw_quaternion(
    start: Quaternion,
    outgoing: Quaternion,
    end: Quaternion,
    incoming: Quaternion,
    duration: f64,
    fraction: f64,
) -> Quaternion {
    let c1 = std::array::from_fn(|i| start[i] + duration * outgoing[i] / 3.);
    let c2 = std::array::from_fn(|i| end[i] - duration * incoming[i] / 3.);
    let a = mix(start, c1, fraction);
    let b = mix(c1, c2, fraction);
    let c = mix(c2, end, fraction);
    mix(mix(a, b, fraction), mix(b, c, fraction), fraction)
}

pub(super) fn norm(raw: Quaternion) -> f64 {
    raw.into_iter()
        .map(|value| value * value)
        .sum::<f64>()
        .sqrt()
}

fn cross([ax, ay, az]: Point, [bx, by, bz]: Point) -> Point {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn rotate([x, y, z, w]: Quaternion, p: Point) -> Point {
    let axis = [x, y, z];
    let twice_cross = cross(axis, p).map(|value| 2. * value);
    let another_cross = cross(axis, twice_cross);
    std::array::from_fn(|i| p[i] + w * twice_cross[i] + another_cross[i])
}

pub(super) fn child_y(time: f64) -> f64 {
    time * (f64::from(DURATION) - time) / 16.
}

pub(super) fn vertices(raw: Quaternion, time: f64, variant: Variant) -> Positions {
    let unit = norm(raw);
    assert!(unit > 1e-8);
    let q = match variant {
        Variant::RawQuaternion => raw,
        _ => raw.map(|value| value / unit),
    };
    let scale = SCALE.map(f64::from);
    let [tx, ty, tz] = PARENT_OFFSET.map(f64::from);
    let [mx, my, mz] = MODEL_OFFSET.map(f64::from);
    ORDERS.map(|order| {
        order
            .iter()
            .map(|&id| {
                let [x, y, z] = BIND_POINTS[id].map(f64::from);
                // Undo rest translation, Z quarter-turn and signed rest scale.
                // The child has a fixed bind offset and the same orientation as
                // the parent. Its bind offset cancels, leaving the weighted Ty.
                let p = [
                    (y - ty) / scale[0],
                    (tx - x) / scale[1] + f64::from(CHILD_WEIGHTS[id]) * child_y(time),
                    (z - tz) / scale[2],
                ];
                let component_scale = |p: Point| std::array::from_fn(|i| scale[i] * p[i]);
                let [x, y, z] = match variant {
                    Variant::RotationBeforeScale => component_scale(rotate(q, p)),
                    _ => rotate(q, component_scale(p)),
                };
                // Apply the parent rest Z quarter-turn, then the model Y
                // quarter-turn and both translations in their respective frames.
                [mx + tz + z, my + ty + x, mz - tx + y]
            })
            .collect()
    })
}

pub(super) fn max_error(a: &[Point], b: &[Point]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(&a, &b)| {
            assert!(a.is_finite() && b.is_finite());
            (a - b).abs()
        })
        .fold(0., f64::max)
}
