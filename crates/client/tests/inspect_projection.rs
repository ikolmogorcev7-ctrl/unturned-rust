//! CPU-only checks for the future inventory Inspect camera.
#[path = "../src/inspect_projection.rs"]
mod inspect_projection;

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use inspect_projection::{Camera, FAR, NEAR};
use std::f32::consts::TAU;

fn close(value: f32, expected: f32, limit: f32) {
    assert!((value - expected).abs() <= limit, "{value} vs {expected}");
}

fn pixel(square: [f32; 4], clip: Vec4) -> Vec2 {
    let [x, y, w, h] = square;
    Vec2::new(x, y) + 0.5 * (Vec2::ONE + clip.truncate().truncate() / clip.w) * Vec2::new(w, h)
}

#[test]
fn fits_both_ui_modes_and_rejects_bad_inputs() {
    let rect = [20., 140., 410., 1080.];
    let camera = Camera::new(rect, 0., 1.05, true).unwrap();
    assert_eq!(camera.square(), [-185., 270., 820., 820.]);
    let flat = Camera::new(rect, 0., 1.05, false).unwrap();
    assert_eq!(flat.square(), [20., 475., 410., 410.]);
    let short = Camera::new([2.5, 0., 450., 230.5], 0., 0.3, true).unwrap();
    assert_eq!(short.square(), [112.25, 0., 230.5, 230.5]);
    assert!(camera.ray(Vec2::new(-185., 270.)).is_some());
    assert!(camera.ray(Vec2::new(634.99, 1089.99)).is_some());
    for p in [[-185.01, 680.], [225., 269.9], [635., 680.], [225., 1090.]] {
        assert!(camera.ray(p.into()).is_none());
    }
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(Camera::new(rect, bad, 1., true).is_none());
        assert!(Camera::new(rect, 0., bad, false).is_none());
        assert!(camera.project(Vec3::splat(bad)).is_none());
        assert!(camera.ray(Vec2::splat(bad)).is_none());
        for i in 0..4 {
            let mut r = rect;
            r[i] = bad;
            assert!(Camera::new(r, 0., 1., true).is_none());
        }
    }
    assert!(Camera::new(rect, 0., f32::MAX, true).is_none());
    for r in [[0., 0., -1., 1.], [0., 0., 1., 0.], [f32::MAX, 0., 1., 1.]] {
        assert!(Camera::new(r, 0., 1., true).is_none());
    }
}

#[test]
fn native_basis_agrees_with_portrait_and_positive_vulkan_viewport() {
    let center = Vec2::new(231., 327.);
    for turns in [-0.25, 0., 0.083, 0.25, 0.5, 0.75, 1.] {
        let c = Camera::new([31., 27., 400., 600.], turns, 1.05, true).unwrap();
        // Existing portrait.rs uses this quaternion and a fixed standing anchor.
        let legacy =
            Quat::from_rotation_x(-20_f32.to_radians()) * Quat::from_rotation_y(turns * TAU);
        for point in [
            Vec3::new(0.42, 0.9, -0.5),
            Vec3::new(-0.2, 1.7, 0.6),
            Vec3::new(0., 0.15, 0.),
        ] {
            let p = legacy * (point - Vec3::Y * 1.05);
            let lens = 300. / 22.5_f32.to_radians().tan();
            let old = center - p.truncate() * lens / (3.5 + p.z);
            let image = c.project(point).unwrap();
            assert!(image.pixel.distance(old) < 0.001);
            assert!((image.depth - image.view_z / 16.).abs() > 0.5);
            let raw = c.vulkan_matrix() * point.extend(1.);
            let naga = c.wgsl_matrix() * point.extend(1.);
            assert_eq!(raw, naga * Vec4::new(1., -1., 1., 1.));
            close(raw.w, image.view_z, 1e-6);
            close(raw.z / raw.w, image.depth, 1e-6);
            assert!(pixel(c.square(), raw).distance(image.pixel) < 0.001);
            let ray = c.ray(image.pixel).unwrap();
            close(ray.direction().length(), 1., 2e-7);
            let delta = point - ray.origin();
            assert!(delta.dot(ray.direction()) > 0.);
            assert!(delta.cross(ray.direction()).length() < 2e-6);
        }
    }
    let quarter = Camera::new([0., 0., 100., 100.], 0.25, 0., true).unwrap();
    assert!(quarter.ray(Vec2::splat(50.)).unwrap().origin().x > 3.);
    assert!(quarter.project(Vec3::Z).unwrap().pixel.x < 50.);
    let front = Camera::new([0., 0., 100., 100.], 0., 0., true).unwrap();
    assert!(front.project(Vec3::X).unwrap().pixel.x < 50.);
    assert!(front.project(Vec3::Y).unwrap().pixel.y < 50.);
}

// Build native points directly from optical axes, without inverting the tested matrix.
fn point(x: f32, y: f32, z: f32) -> Vec3 {
    let (sin, cos) = 20_f32.to_radians().sin_cos();
    let up = Vec3::new(0., cos, sin);
    let forward = Vec3::new(0., -sin, cos);
    Vec3::X * x + up * y + forward * (z - 3.5)
}

#[test]
fn planes_use_axial_depth_and_the_ray_starts_at_near() {
    let c = Camera::new([0., 0., 512., 512.], 0., 0., true).unwrap();
    let ray = c.ray(Vec2::splat(256.)).unwrap();
    assert!(ray.origin().distance(point(0., 0., 0.01)) < 1e-6);
    assert_eq!((NEAR, FAR), (0.01, 16.));
    for z in [-1., 0., 0.009, 0.01, 0.011, 0.5, 15.999, 16., 16.001, 16.1] {
        let p = point(0., 0., z);
        let clip = c.vulkan_matrix() * p.extend(1.);
        let image = c.project(p);
        assert_eq!(image.is_some(), (0.01..=16.).contains(&z), "Z {z}");
        if let Some(q) = image {
            let expected = (1. - 0.01_f64 / f64::from(z)) / (1. - 0.01 / 16.);
            close(q.depth, expected as f32, 0.00005);
            close(clip.z / clip.w, q.depth, 0.0001);
            assert!((0.0..=1.0).contains(&q.depth));
            if z == NEAR || z == FAR {
                assert_eq!(q.depth, if z == NEAR { 0. } else { 1. });
            }
        } else if z == 16.001 {
            // The analytic overrun is smaller than one f32 ULP at NDC 1.
            // Classify with view Z above. Bound the raw matrix independently.
            let expected = (1. - 0.01 / f64::from(z)) / (1. - 0.01 / 16.);
            assert!(expected > 1. && expected - 1. < f64::from(f32::EPSILON));
            assert!((f64::from(clip.z / clip.w) - expected).abs() < 2. * f64::from(f32::EPSILON));
        } else {
            assert!(clip.z < 0. || clip.z > clip.w);
        }
    }
    for a in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
        let inside = a * 0.414;
        let outside = a * 0.415;
        assert!(c.project(point(inside.x, inside.y, 1.)).is_some());
        assert!(c.project(point(outside.x, outside.y, 1.)).is_none());
    }
}

#[test]
fn neighbouring_depths_can_tie_but_must_not_swap() {
    let c = Camera::new([0., 0., 64., 64.], 0., 0., true).unwrap();
    // Invert the pitch analytically and walk nearby native coordinates.
    // The projected depth must preserve the order even at f32 exponent changes.
    for z in [
        0.05, 0.12508, 0.25016, 0.50031, 1.00063, 2.00125, 4.0025, 8.005,
    ] {
        let p = point(0., 0., z);
        let mut last = 0.;
        for i in -512..=512 {
            let at = p + Vec3::Z * (i as f32 * 0.0000005);
            let d = c.project(at).unwrap().depth;
            assert!(d >= last, "at {at:?}: {last} then {d}");
            last = d;
        }
    }
}

#[test]
fn unequal_depth_preserves_perspective_uv_and_linear_ndc_depth() {
    let c = Camera::new([0., 0., 640., 640.], 0., 0., true).unwrap();
    let tri = [
        point(-0.3, -0.2, 1.),
        point(0.5, -0.5, 2.),
        point(0., 1.2, 5.),
    ];
    let uv = [Vec2::ZERO, Vec2::X, Vec2::Y];
    let target = tri[0] * 0.25 + tri[1] * 0.25 + tri[2] * 0.5;
    let q = c.project(target).unwrap();
    let clips = tri.map(|v| c.vulkan_matrix() * v.extend(1.));
    let [a, b, d] = clips.map(|v| pixel(c.square(), v));
    let area = (b - a).perp_dot(d - a);
    let s = (q.pixel - a).perp_dot(d - a) / area;
    let t = (b - a).perp_dot(q.pixel - a) / area;
    let weights = [1. - s - t, s, t];
    let mut uv_over_w = Vec2::ZERO;
    let mut inverse_w = 0.;
    let mut depth = 0.;
    for i in 0..3 {
        let factor = weights[i] / clips[i].w;
        uv_over_w += uv[i] * factor;
        inverse_w += factor;
        depth += clips[i].z * factor;
    }
    assert!(Vec2::new(s, t).distance(Vec2::new(0.25, 0.5)) > 0.25);
    assert!((uv_over_w / inverse_w).distance(Vec2::new(0.25, 0.5)) < 1e-6);
    close(inverse_w.recip(), 3.25, 3e-6);
    close(q.depth, depth, 1e-6);
}

#[test]
fn oriented_box_hit_is_a_distance_even_with_signed_scale() {
    let c = Camera::new([0., 0., 500., 600.], 0.125, 0.95, true).unwrap();
    let ray = c.ray(Vec2::new(391., 255.)).unwrap();
    let dir = ray.direction();
    let rot = Quat::from_rotation_arc(Vec3::Z, dir) * Quat::from_rotation_y(0.6);
    let center = ray.origin() + 4. * dir;
    let half = Vec3::new(0.4, 0.2, 0.2);
    for scale in [0.001, -0.5, 1.5] {
        let m = Mat4::from_scale_rotation_translation(Vec3::new(2., 3., scale), rot, center);
        // The near local Z face is the first one reached.
        let expected = 4. - 0.2 * scale.abs() / 0.6_f32.cos();
        close(ray.intersect_box(m, half, 8.).unwrap(), expected, 2e-6);
        assert!(ray.intersect_box(m, half, expected - 0.0001).is_none());
        let miss = Mat4::from_translation(rot * Vec3::Y) * m;
        assert!(ray.intersect_box(miss, half, 8.).is_none());
    }
}

#[test]
fn rejects_broken_boxes_parallel_misses_and_hits_outside_ray_segment() {
    let c = Camera::new([0., 0., 400., 400.], 0., 1.05, true).unwrap();
    let ray = c.ray(Vec2::splat(200.)).unwrap();
    let half = Vec3::splat(0.125);
    let at = |t| Mat4::from_translation(ray.origin() + ray.direction() * t);
    for t in [-1., 0., 9.] {
        assert!(ray.intersect_box(at(t), half, 8.).is_none());
    }
    assert!(ray.intersect_box(at(17.), half, 30.).is_none());
    assert!(ray.intersect_box(at(15.9), half, 30.).is_some());
    let tangent = Mat4::from_translation(Vec3::X * 0.125) * at(2.);
    assert!(ray.intersect_box(tangent, half, 8.).is_some());
    let miss = Mat4::from_translation(Vec3::X * 0.126) * at(2.);
    assert!(ray.intersect_box(miss, half, 8.).is_none());
    for m in [
        Mat4::ZERO,
        Mat4::NAN,
        Mat4::from_scale(Vec3::new(1., 1., 0.)),
        Mat4::from_cols(Vec4::X, Vec4::X, Vec4::Z, Vec4::W),
        c.vulkan_matrix(),
    ] {
        assert!(ray.intersect_box(m, half, 8.).is_none());
    }
    for bad in [-1., f32::NAN, f32::INFINITY] {
        assert!(ray.intersect_box(at(1.), half, bad).is_none());
        assert!(ray.intersect_box(at(1.), Vec3::splat(bad), 8.).is_none());
    }
    assert!(ray.intersect_box(at(1.), Vec3::ZERO, 8.).is_none());
}

#[test]
fn off_axis_ray_reaches_the_far_plane_beyond_sixteen_metres() {
    let c = Camera::new([10., 10., 320., 320.], 0.3, 0.7, false).unwrap();
    let ray = c.ray(Vec2::new(319., 12.)).unwrap();
    let along = |t| Mat4::from_translation(ray.origin() + t * ray.direction());
    let half = Vec3::splat(0.01);
    assert!(ray.intersect_box(along(17.), half, 20.).is_some());
    assert!(ray.intersect_box(along(19.), half, 20.).is_none());
    assert!(ray.intersect_box(along(17.), half, 8.).is_none());
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    rect: [f32; 4],
    yaw_turns: f32,
    height_m: f32,
    point: [f32; 3],
    pixel: [f64; 2],
    view_z: f64,
}

#[test]
#[ignore = "Local CPU controls from GPU-057 under UNTURNED_AGENT_OUTPUTS"]
fn inspect_source_points() {
    use std::{fs::File, io::Read, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap());
    let file = File::open(root.join("projection-058/inputs/points.json")).unwrap();
    // Bound the local test input before serde builds the list.
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).unwrap();
    assert!(bytes.len() as u64 <= MAX_BYTES);
    let points: Vec<Control> = serde_json::from_slice(&bytes).unwrap();
    assert!(!points.is_empty());
    let mut worst = [(0.0, 0); 6];
    let mut distinguished = [0_usize; 5];
    for (i, p) in points.iter().enumerate() {
        let c = Camera::new(p.rect, p.yaw_turns, p.height_m, true).unwrap();
        let point = Vec3::from(p.point);
        let q = c.project(point).unwrap();
        let raw = c.vulkan_matrix() * point.extend(1.);
        let expected = glam::DVec2::from(p.pixel);
        let z = (1. - 0.01 / p.view_z) / (1. - 0.01 / 16.);
        // Some symmetric points cannot tell a wrong convention apart.
        // Require independent witnesses for every mutation in this corpus.
        let different = |cam: Camera, v| {
            cam.project(v)
                .is_none_or(|hit| hit.pixel.as_dvec2().distance(expected) > 1.)
        };
        let wrong_yaw = Camera::new(p.rect, -p.yaw_turns, p.height_m, true).unwrap();
        let narrow = Camera::new(p.rect, p.yaw_turns, p.height_m, false).unwrap();
        let fixed = Camera::new(p.rect, p.yaw_turns, 1.05, true).unwrap();
        distinguished[0] += usize::from(different(c, point * Vec3::new(1., 1., -1.)));
        distinguished[1] += usize::from(different(wrong_yaw, point));
        distinguished[2] += usize::from(different(narrow, point));
        distinguished[3] += usize::from(different(fixed, point));
        distinguished[4] += usize::from((p.view_z / 16. - z).abs() > 0.1);
        let ray = c.ray(expected.as_vec2()).unwrap();
        let delta = point - ray.origin();
        assert!(delta.dot(ray.direction()) > 0.);
        let errors = [
            (q.pixel.as_dvec2() - expected).abs().max_element(),
            (pixel(c.square(), raw).as_dvec2() - expected)
                .abs()
                .max_element(),
            (f64::from(q.view_z) - p.view_z).abs(),
            (f64::from(q.depth) - z).abs(),
            (f64::from(raw.z / raw.w) - z).abs(),
            f64::from(delta.cross(ray.direction()).length()),
        ];
        for (k, limit) in [0.025, 0.025, 5e-5, 1e-6, 1e-6, 5e-5]
            .into_iter()
            .enumerate()
        {
            assert!(errors[k] <= limit, "point {i}, component {k}: {errors:?}");
            if errors[k] > worst[k].0 {
                worst[k] = (errors[k], i);
            }
        }
    }
    assert!(!distinguished.contains(&0));
    println!("controls={} peaks={worst:?}", points.len());
    println!("distinguished={distinguished:?}");
}
