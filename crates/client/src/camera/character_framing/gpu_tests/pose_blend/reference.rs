//! Scalar f64 geometry for the authored rig. This module reads no engine output.
use super::{BIND_POINTS, CLIPS, MODEL_OFFSET, REST_OFFSETS, WEIGHTS};

pub(super) type Point = [f64; 3];
pub(super) const TOLERANCE: f64 = 3e-5;
pub(super) const SEGMENT_LENGTH: f64 = 1.25;

#[derive(Clone, Copy)]
pub(super) enum Blend {
    Shortest,
    ReversedAxes,
    LinearAngles,
    LongArc,
}

type Quaternion = [f64; 4];

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}

fn subtract(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn lerp(a: Point, b: Point, weight: f64) -> Point {
    std::array::from_fn(|i| (1. - weight) * a[i] + weight * b[i])
}

fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn euler(angles: Point) -> Quaternion {
    // Closed form for active X, then Y, then Z rotations.
    let [(sx, cx), (sy, cy), (sz, cz)] = angles.map(|deg| (0.5 * deg.to_radians()).sin_cos());
    [
        sx * cy * cz - cx * sy * sz,
        cx * sy * cz + sx * cy * sz,
        cx * cy * sz - sx * sy * cz,
        cx * cy * cz + sx * sy * sz,
    ]
}

fn angle_input(clip: usize, joint: usize) -> Point {
    let [x, y, z, ..] = CLIPS[clip][joint];
    [x, y, z].map(f64::from)
}

pub(super) fn endpoint_dots() -> [f64; 2] {
    std::array::from_fn(|joint| dot(euler(angle_input(0, joint)), euler(angle_input(1, joint))))
}

fn rotate(q: Quaternion, point: Point) -> Point {
    let [x, y, z, w] = q;
    let v = [x, y, z];
    let [px, py, pz] = point;
    let cross = [y * pz - z * py, z * px - x * pz, x * py - y * px];
    let scale = w * w - dot(v, v);
    let along_axis = 2. * dot(v, point);
    std::array::from_fn(|i| scale * point[i] + along_axis * v[i] + 2. * w * cross[i])
}

fn rotation(joint: usize, from: usize, to: usize, w: f64, blend: Blend) -> Quaternion {
    let a = angle_input(from, joint);
    let b = angle_input(to, joint);
    if matches!(blend, Blend::LinearAngles) {
        return euler(lerp(a, b, w));
    }
    let endpoint = |angles: Point| {
        if matches!(blend, Blend::ReversedAxes) {
            // Invert all three rotations and conjugate their product.
            let [x, y, z, w] = euler(angles.map(|v| -v));
            [-x, -y, -z, w]
        } else {
            euler(angles)
        }
    };
    let a = endpoint(a);
    let mut b = endpoint(b);
    let mut cosine = dot(a, b);
    if cosine < 0. && !matches!(blend, Blend::LongArc) {
        b = b.map(|v| -v);
        cosine = -cosine;
    }
    // Project the second endpoint onto the tangent at the first to form a
    // basis of the great-circle plane. The fixture has no coincident endpoints.
    assert!(cosine.abs() < 0.95);
    let tangent_scale = (1. - cosine * cosine).sqrt();
    let (sin, cos) = (w * cosine.acos()).sin_cos();
    std::array::from_fn(|i| cos * a[i] + sin * (b[i] - cosine * a[i]) / tangent_scale)
}

fn rest_bases(joint: usize, [x, y, z]: Point) -> Point {
    if joint == 0 { [-y, x, z] } else { [x, z, -y] }
}

fn inverse_rest(joint: usize, point: Point) -> Point {
    let [x, y, z] = subtract(point, REST_OFFSETS[0].map(f64::from));
    let in_hip = [y, -x, z];
    if joint == 0 {
        in_hip
    } else {
        let [x, y, z] = subtract(in_hip, REST_OFFSETS[1].map(f64::from));
        [x, -z, y]
    }
}

fn model([x, y, z]: Point) -> Point {
    add([z, y, -x], MODEL_OFFSET.map(f64::from))
}

pub(super) struct Pose {
    rotations: [Quaternion; 2],
    offsets: [Point; 2],
}

impl Pose {
    pub(super) fn new(from: usize, to: usize, w: f64, blend: Blend) -> Self {
        let offset = |clip: usize, joint: usize| {
            let [_, _, _, x, y, z] = CLIPS[clip][joint];
            [x, y, z].map(f64::from)
        };
        Self {
            rotations: std::array::from_fn(|j| rotation(j, from, to, w, blend)),
            offsets: std::array::from_fn(|j| {
                add(
                    REST_OFFSETS[j].map(f64::from),
                    lerp(offset(from, j), offset(to, j), w),
                )
            }),
        }
    }

    fn rig_point(&self, joint: usize, mut point: Point) -> Point {
        for j in (0..=joint).rev() {
            point = add(
                rest_bases(j, rotate(self.rotations[j], point)),
                self.offsets[j],
            );
        }
        point
    }

    pub(super) fn joint_probe(&self, joint: usize, local: Point) -> Point {
        model(self.rig_point(joint, local))
    }

    pub(super) fn vertices(&self) -> [Point; 4] {
        std::array::from_fn(|index| {
            let point = BIND_POINTS[index].map(f64::from);
            let from_hip = self.rig_point(0, inverse_rest(0, point));
            let from_knee = self.rig_point(1, inverse_rest(1, point));
            model(lerp(from_hip, from_knee, f64::from(WEIGHTS[index])))
        })
    }
}

pub(super) fn lerp_vertices(a: [Point; 4], b: [Point; 4], w: f64) -> [Point; 4] {
    std::array::from_fn(|i| lerp(a[i], b[i], w))
}

pub(super) fn length(a: Point, b: Point) -> f64 {
    let difference = subtract(a, b);
    dot(difference, difference).sqrt()
}

pub(super) fn max_error(a: Point, b: Point) -> f64 {
    assert!(a.into_iter().chain(b).all(f64::is_finite));
    subtract(a, b).into_iter().map(f64::abs).fold(0., f64::max)
}
