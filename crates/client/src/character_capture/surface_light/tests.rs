//! CPU checks only. The numeric answers below are authored independently
//! from world-space plane normals, not from a shader or rendered image.
use super::SurfaceLight;
use glam::{DQuat, DVec2, DVec3, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

#[test]
fn rejects_bad_light_or_angle_before_drawing() {
    assert!(SurfaceLight::new([0., -0., 0.], 0.5).is_err());
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for axis in 0..3 {
            let mut direction = [1., 2., 3.];
            direction[axis] = bad;
            assert!(SurfaceLight::new(direction, 0.5).is_err());
        }
        assert!(SurfaceLight::new([1.; 3], bad).is_err());
        assert!(
            SurfaceLight::new([1.; 3], 0.5)
                .unwrap()
                .for_yaw(bad)
                .is_err()
        );
    }
    for bad in [-f32::MIN_POSITIVE, 1.0 + f32::EPSILON] {
        assert!(SurfaceLight::new([1.; 3], bad).is_err());
    }
}

#[test]
fn finite_extremes_remain_unit_length_with_ambient_unchanged() {
    for size in [f32::from_bits(1), f32::MIN_POSITIVE, 1., f32::MAX] {
        for ambient in [0., 0.25, 1.] {
            let light = SurfaceLight::new([-size, size, size], ambient).unwrap();
            for yaw in [0., f32::MAX, -f32::MAX] {
                let [x, y, z, a] = light.for_yaw(yaw).unwrap();
                assert!((Vec3::new(x, y, z).length() - 1.).abs() < 3e-7);
                assert!((y - 1. / 3_f32.sqrt()).abs() < 1e-7);
                assert_eq!(a.to_bits(), ambient.to_bits());
            }
        }
    }
}

#[test]
fn positive_model_yaw_turns_local_forward_toward_world_x() {
    let light = SurfaceLight::new([5., 0., 0.], 0.25).unwrap();
    for (yaw, expected) in [
        (0., Vec3::X),
        (FRAC_PI_2, Vec3::NEG_Z),
        (-FRAC_PI_2, Vec3::Z),
        (PI, Vec3::NEG_X),
    ] {
        let [x, y, z, _] = light.for_yaw(yaw).unwrap();
        assert!(Vec3::new(x, y, z).distance(expected) < 2e-7);
    }

    // Independently apply the forward quaternion used by world::placement.
    let world = Vec3::new(-2., 3., 6.) / 7.;
    let fixed = SurfaceLight::new(world.to_array(), 0.5).unwrap();
    for yaw in [-2.4, -0.75, 0., 0.39, 2.85] {
        let [x, y, z, _] = fixed.for_yaw(yaw).unwrap();
        let recovered = glam::Quat::from_rotation_y(-yaw) * Vec3::new(x, y, z);
        assert!(recovered.distance(world) < 4e-7);
    }
}

type Triangle = [DVec3; 3];
const FRONT: Triangle = [
    DVec3::new(-1., -0.75, 0.),
    DVec3::new(1., -0.75, 0.),
    DVec3::new(0., 0.75, 0.),
];
const SLOPE: Triangle = [
    DVec3::new(-1., -0.75, 0.75),
    DVec3::new(1., -0.75, -0.75),
    FRONT[2],
];
// Move just the apex of SLOPE toward the camera. The unit normal goes
// from (3,0,4)/5 to (9,-20,12)/25, while topology and UVs stay fixed.
const BENT: Triangle = [SLOPE[0], SLOPE[1], DVec3::new(0., 0.75, 2.5)];

// 320x240, fixed 65 degree vertical field of view, looking at the origin
// from (0,0,+5) or (0,0,-5). Screen Y increases down. Recover the local
// position at a pixel via perspective-correct barycentric interpolation.
fn position(tri: Triangle, yaw: f32, side: f64, pixel: DVec2) -> Vec3 {
    let rotation = DQuat::from_rotation_y(-f64::from(yaw));
    let focal = 120. / 32.5_f64.to_radians().tan();
    let projected = tri.map(|p| {
        let world = rotation * p;
        let depth = 5. - side * world.z;
        let screen = DVec2::new(160., 120.) + DVec2::new(side * world.x, -world.y) * focal / depth;
        (screen, depth)
    });
    let [(a, da), (b, db), (c, dc)] = projected;
    let area = (b - a).perp_dot(c - a);
    let wb = (pixel - a).perp_dot(c - a) / area;
    let wc = (b - a).perp_dot(pixel - a) / area;
    let wa = 1. - wb - wc;
    assert!(
        wa.min(wb).min(wc) > 0.1,
        "control or neighbour near an edge"
    );
    let weights = DVec3::new(wa / da, wb / db, wc / dc);
    ((tri[0] * weights.x + tri[1] * weights.y + tri[2] * weights.z) / weights.element_sum())
        .as_vec3()
}

fn visible_normal(dx: Vec3, dy: Vec3) -> Vec3 {
    let face = dy.cross(dx);
    let squared = face.length_squared();
    if squared.is_normal() {
        face / squared.sqrt()
    } else {
        Vec3::ZERO
    }
}

fn factor(normal: Vec3, [x, y, z, ambient]: [f32; 4]) -> f32 {
    ambient + (1. - ambient) * normal.dot(Vec3::new(x, y, z)).max(0.)
}

fn encode(gain: f32) -> [u8; 3] {
    // Texel RGB (200,112,8) exercises both branches of the sRGB transfer.
    [200, 112, 8].map(|byte| {
        let s = f64::from(byte) / 255.;
        let linear = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        let lit = linear * f64::from(gain);
        let srgb = if lit <= 0.0031308 {
            12.92 * lit
        } else {
            1.055 * lit.powf(1. / 2.4) - 0.055
        };
        (srgb * 255.).round() as u8
    })
}

fn check_patch(
    triangle: Triangle,
    yaw: f32,
    side: f64,
    light: SurfaceLight,
    expected_gain: f32,
    expected_rgb: [u8; 3],
) {
    let params = light.for_yaw(yaw).unwrap();
    let [a, b, c] = triangle;
    // Independent plane equation, oriented using the actual observer.
    let eye = DQuat::from_rotation_y(f64::from(yaw)) * (DVec3::Z * side * 5.);
    let mut normal = (b - a).cross(c - a).normalize();
    if normal.dot(eye - a) < 0. {
        normal = -normal;
    }
    for tri in [
        [a, b, c],
        [a, c, b],
        [b, c, a],
        [b, a, c],
        [c, a, b],
        [c, b, a],
    ] {
        let sample = |p| position(tri, yaw, side, p);
        for y in 119..=121 {
            for x in 159..=161 {
                let pixel = DVec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let p = sample(pixel);
                let n = visible_normal(sample(pixel + DVec2::X) - p, sample(pixel + DVec2::Y) - p);
                assert!(
                    n.as_dvec3().distance(normal) < 3e-5,
                    "{pixel}: {n} vs {normal}"
                );
                let gain = factor(n, params);
                assert!(
                    (gain - expected_gain).abs() < 3e-5,
                    "{pixel}: {gain} vs {expected_gain}"
                );
                assert_eq!(encode(gain), expected_rgb);
            }
        }
    }
}

#[test]
fn fixed_world_light_yaw_pose_and_winding_match_analytic_srgb() {
    let light = SurfaceLight::new([3., 0., 4.], 0.25).unwrap();
    let turn = 0.75_f32.atan();
    // L=(3,0,4)/5, so the frontal world normals +Z, (-3,0,4)/5 and
    // (3,0,4)/5 give N.L = 4/5, 7/25 and 1, respectively.
    check_patch(FRONT, 0., 1., light, 0.85, [186, 104, 7]);
    check_patch(FRONT, turn, 1., light, 0.46, [141, 77, 4]);
    check_patch(FRONT, -turn, 1., light, 1., [200, 112, 8]);
    check_patch(SLOPE, 0., 1., light, 1., [200, 112, 8]);
    check_patch(BENT, 0., 1., light, 0.70, [170, 95, 6]);
    // The bent plane's downward component is 4/5.
    let below = SurfaceLight::new([0., -1., 0.], 0.25).unwrap();
    check_patch(BENT, 0., 1., below, 0.85, [186, 104, 7]);
}

#[test]
fn opposite_observer_backlight_grazing_and_ambient_endpoints() {
    let forward = SurfaceLight::new([0., 0., 1.], 0.25).unwrap();
    check_patch(FRONT, 0., -1., forward, 0.25, [106, 57, 2]);
    for (ambient, gain, rgb) in [
        (0., 0., [0; 3]),
        (0.25, 0.25, [106, 57, 2]),
        (1., 1., [200, 112, 8]),
    ] {
        let back = SurfaceLight::new([0., 0., -1.], ambient).unwrap();
        check_patch(FRONT, 0., 1., back, gain, rgb);
    }
    let grazing = SurfaceLight::new([1., 0., 0.], 0.25).unwrap();
    check_patch(FRONT, 0., 1., grazing, 0.25, [106, 57, 2]);
}

#[test]
fn collapsed_or_unusable_derivatives_contribute_only_ambient() {
    let params = SurfaceLight::new([0., 0., 1.], 0.25)
        .unwrap()
        .for_yaw(0.)
        .unwrap();
    for (dx, dy) in [
        (Vec3::ZERO, Vec3::Y),
        (Vec3::ONE, -2. * Vec3::ONE),
        (Vec3::X * 1e-10, Vec3::NEG_Y * 1e-10),
        (Vec3::X * 1e10, Vec3::NEG_Y * 1e10),
        (Vec3::splat(f32::NAN), Vec3::Y),
    ] {
        let n = visible_normal(dx, dy);
        assert_eq!(n, Vec3::ZERO);
        assert_eq!(factor(n, params), 0.25);
        assert_eq!(encode(factor(n, params)), [106, 57, 2]);
    }
    // A small but well-defined face must still light up at close range.
    assert!(visible_normal(Vec3::X * 1e-5, Vec3::NEG_Y * 1e-5).distance(Vec3::Z) < 2e-7);
}

// A narrow source contract check only. Naga validation and actual Vulkan
// rendering belong to integration once build.rs registers this variant.
#[test]
fn lit_source_keeps_the_existing_vertex_and_descriptor_interface() {
    fn declarations(source: &str) -> Vec<&str> {
        source
            .lines()
            .map(str::trim)
            .filter(|line| {
                line.starts_with("@group(")
                    || line.starts_with("fn vs_main(")
                    || line.starts_with("fn fs_main(")
                    || line.starts_with("var<push_constant>")
            })
            .collect()
    }
    let unlit = include_str!("../../renderer/character_surface.wgsl");
    let lit = include_str!("../../renderer/character_surface_lit.wgsl");
    assert_eq!(declarations(lit), declarations(unlit));
    let fields = lit
        .split_once("struct Push {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    let fields: Vec<_> = fields
        .lines()
        .map(|line| line.split("//").next().unwrap().trim())
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(fields, ["mvp: mat4x4<f32>,", "light: vec4<f32>,"]);
}
