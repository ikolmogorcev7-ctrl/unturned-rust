use glam::{DVec2, DVec3, Vec2, Vec3};
use native_client::{
    item_billboards::{self, Light, Order, Vertex},
    item_particles::Billboard,
};

use crate::portrait_particles::{Error, Run};
use native_client::{inspect_projection::Camera as Inspect, item_emitters::MAX_OUTPUT};

const SMALL: [u32; 2] = [1440, 810];
const WIDE: [u32; 2] = [3440, 1440];
type Packet = [u32; 32];

fn inspect(size: [u32; 2], yaw: f32, height: f32) -> Inspect {
    Inspect::new([20., 140., 410., size[1] as f32 - 360.], yaw, height, true).unwrap()
}

fn tag(kind: f32) -> Packet {
    let mut p = [0; 32];
    p[11] = kind.to_bits();
    p
}

fn mesh(camera: &Inspect) -> Packet {
    let mut p = tag(-3.);
    [p[0], p[1], p[8], p[9]] = camera.square().map(f32::to_bits);
    p
}

fn record(packets: &[Packet]) -> Run {
    let mut run = Run::default();
    for (index, packet) in packets.iter().enumerate() {
        run.observe(index, packet);
    }
    run
}

fn shift(p: &mut Packet, dy: f32) {
    p[1] = (f32::from_bits(p[1]) + dy).to_bits();
}

#[test]
fn empty_ui_single_last_and_next_widget() {
    let camera = inspect(SMALL, 0., 1.);
    let ui = tag(-4.);
    let tri = mesh(&camera);
    for list in [&[][..], &[ui, tag(-5.), tag(-3.001), tag(0.)]] {
        assert!(
            record(list)
                .finish(list, &camera, 0., SMALL)
                .unwrap()
                .is_none()
        );
    }
    for (packets, first, end) in [
        (&[tri][..], 0, 1),
        (&[tri, ui], 0, 1),
        (&[ui, tri, tri], 1, 3),
        (&[ui, ui, tri, tri, ui, tag(-5.)], 2, 4),
    ] {
        let plan = record(packets)
            .finish(packets, &camera, 0., SMALL)
            .unwrap()
            .unwrap();
        assert_eq!(plan.triangles(), first..end);
        assert_eq!(plan.viewport(), [0., 140., 450., 450.]);
        assert_eq!(plan.after(0), Ok(None));
        assert_eq!(plan.after(1), Ok(Some(end)));
        assert_eq!(plan.after(MAX_OUTPUT), Ok(Some(end)));
        assert_eq!(plan.after(MAX_OUTPUT + 1), Err(Error::TooManyQuads));
        assert_eq!(plan.after(usize::MAX), Err(Error::TooManyQuads));
    }
}

#[test]
fn reject_disjoint_runs_and_corrupt_middle_before_any_insertion() {
    let c = inspect(WIDE, 0., 1.);
    let t = mesh(&c);
    let list = [t, tag(-5.), t];
    for skip_ui in [true, false] {
        let mut run = Run::default();
        run.observe(0, &t);
        if !skip_ui {
            run.observe(1, &list[1]);
        }
        run.observe(2, &t);
        assert_eq!(
            run.finish(&list, &c, 0., WIDE).unwrap_err(),
            Error::MultipleRuns
        );
    }
    for (word, value) in [
        (0, 0.),
        (1, 270.5),
        (8, 0.),
        (9, 821.),
        (8, f32::INFINITY),
        (0, f32::NAN),
    ] {
        let mut other = t;
        other[word] = value.to_bits();
        for list in [[t, other, t], [other; 3]] {
            assert_eq!(
                record(&list).finish(&list, &c, 0., WIDE).unwrap_err(),
                Error::Viewport
            );
        }
    }
    for indices in [[2, 2], [2, 1], [usize::MAX, 0]] {
        let mut run = Run::default();
        for i in indices {
            run.observe(i, &t);
        }
        assert_eq!(
            run.finish(&[t; 3], &c, 0., WIDE).unwrap_err(),
            Error::PacketOrder
        );
    }
}

#[test]
fn cached_boundaries_require_same_list_and_page_translation() {
    let c = inspect(WIDE, 0., 1.);
    let t = mesh(&c);
    let ui = tag(0.);
    let mut run = Run::default();
    run.observe(1, &t);
    run.observe(2, &t);
    for changed in [
        &[][..],
        &[ui, t],
        &[ui, ui, t],
        &[ui, t, ui],
        &[t, t, t],
        &[ui, t, t, t],
    ] {
        assert_eq!(
            run.finish(changed, &c, 0., WIDE).unwrap_err(),
            Error::StaleList
        );
    }
    let mut list = [ui, t, t, ui];
    for p in &mut list {
        shift(p, 45.);
    }
    assert_eq!(
        run.finish(&list, &c, 0., WIDE).unwrap_err(),
        Error::StaleList
    );
    assert_eq!(
        run.finish(&list, &c, f32::NAN, WIDE).unwrap_err(),
        Error::Viewport
    );
    let plan = run.finish(&list, &c, 45., WIDE).unwrap().unwrap();
    assert_eq!(plan.viewport(), [-185., 315., 820., 820.]);
    assert_eq!(plan.after(2).unwrap(), Some(3));
}

#[test]
fn closed_offscreen_and_resized_lists_have_no_stale_draw() {
    let c = inspect(WIDE, 0., 1.);
    let t = mesh(&c);
    let wide = record(&[t]);
    for (dy, visible) in [
        (-1090., false),
        (-1089.5, true),
        (1169., true),
        (1170., false),
        (1440., false),
    ] {
        let mut items = [t];
        shift(&mut items[0], dy);
        let plan = wide.finish(&items, &c, dy, WIDE).unwrap();
        assert_eq!(plan.is_some(), visible);
        if let Some(p) = plan {
            assert_eq!(p.viewport(), [-185., 270. + dy, 820., 820.]);
        }
    }
    assert!(wide.finish(&[t], &c, 0., [0, 1440]).unwrap().is_none());
    let closed = Run::default();
    assert!(closed.finish(&[], &c, 0., WIDE).unwrap().is_none());
    let next = inspect(SMALL, 0.25, 0.5);
    assert_eq!(
        wide.finish(&[t], &next, 0., SMALL).unwrap_err(),
        Error::Viewport
    );
    let list = [tag(-1.), mesh(&next)];
    let plan = record(&list)
        .finish(&list, &next, 0., SMALL)
        .unwrap()
        .unwrap();
    assert_eq!(plan.after(1), Ok(Some(2)));
    assert_eq!(plan.viewport(), [0., 140., 450., 450.]);
    for (left, visible) in [
        (-100., false),
        (-99.5, true),
        (1439.5, true),
        (1440., false),
    ] {
        let c = Inspect::new([left, 10., 100., 100.], 0., 1., true).unwrap();
        let list = [mesh(&c)];
        assert_eq!(
            record(&list)
                .finish(&list, &c, 0., SMALL)
                .unwrap()
                .is_some(),
            visible
        );
    }
}

#[test]
fn same_cached_list_can_lose_and_regain_all_particles() {
    let inspect = inspect(SMALL, 0., 1.);
    let list = [tag(0.), mesh(&inspect)];
    let run = record(&list);
    let light = Light {
        ambient: Vec3::ONE,
        toward_light: Vec3::Y,
        direct: Vec3::ZERO,
    };
    let mut out = [[Vertex::default(); 4]; 1];
    let mut puff = Billboard {
        size: Vec2::splat(0.1),
        center_world: Vec3::Y,
        rgba: [1.; 4],
        ..Default::default()
    };
    for (x, expected) in [(0., Some(2)), (10., None), (0., Some(2))] {
        puff.center_world.x = x;
        let placement = run.finish(&list, &inspect, 0., SMALL).unwrap().unwrap();
        let n = item_billboards::build(
            placement.camera(),
            light,
            Order::Submitted,
            &[puff],
            &mut out,
        )
        .unwrap();
        assert_eq!(placement.after(n).unwrap(), expected);
    }
    // GPU-062 rejects a subpixel viewport. A previous valid placement
    // must not be used for a failed camera.
    let tiny = Inspect::new([0., 0., 0.5, 0.5], 0., 1., true).unwrap();
    let list = [mesh(&tiny)];
    assert_eq!(
        record(&list).finish(&list, &tiny, 0., SMALL).unwrap_err(),
        Error::Camera
    );
}

// Synthetic oblique triangle crossing the edge of the portrait or window.
// Start with authored screen targets. Invert the SDK yaw and pitch in f64,
// independently of Inspect::project, its matrices and the packet decoder.
const PIXEL_LIMIT: f64 = 0.003;
const DEPTH_LIMIT: f64 = 2e-6;

struct Edge {
    extent: [u32; 2],
    square: [f32; 4],
    yaw: f64,
    hand: f64,
    dy: f32,
}

impl Edge {
    fn model(&self, xy: DVec2, w: f64) -> Vec3 {
        let [left, top, side, _] = self.square.map(f64::from);
        let ndc = (xy - DVec2::new(left, top)) * (2. / side) - DVec2::ONE;
        let view = -ndc * w * (std::f64::consts::PI / 8.).tan();
        let (s, c) = 20_f64.to_radians().sin_cos();
        let y = c * view.y - s * (w - 3.5);
        let z = s * view.y + c * (w - 3.5);
        let (s, c) = (self.yaw * std::f64::consts::TAU).sin_cos();
        DVec3::new(
            self.hand * (c * view.x - s * z),
            y + 0.95,
            s * view.x + c * z,
        )
        .as_vec3()
    }

    fn check(&self, errors: &mut Errors) {
        // Pair reflected input with opposite test yaw to hit opposite edges.
        let camera = inspect(self.extent, (self.hand * self.yaw) as f32, 0.95);
        let [left, top, side, _] = self.square;
        // The unreflected edge is clipped by the window on wide displays.
        // Mirroring about the square center instead reaches the right clip edge.
        let edge = if self.hand > 0. { left.max(0.) } else { left };
        let aim = DVec2::new(f64::from(edge) + 0.5, f64::from(top) + 119.5);
        let target = DVec2::new(
            if self.hand > 0. {
                aim.x
            } else {
                f64::from(2. * left + side) - aim.x
            },
            aim.y + f64::from(self.dy),
        );
        let corners = [(-6., 4., 2.5), (6., 4., 3.75), (0., -4., 5.)];
        let mut held = mesh(&camera);
        held[27] = 1 << 31;
        for (i, (dx, dy, w)) in corners.into_iter().enumerate() {
            let v = self.model(aim + DVec2::new(dx, dy), w);
            let clip = camera.wgsl_matrix() * v.extend(1.);
            let start = 12 + 4 * i;
            held[start..start + 3].copy_from_slice(&[clip.x, clip.y, clip.w].map(f32::to_bits));
        }
        // A later equipment triangle must still contribute to the depth buffer.
        let mut list = [tag(0.), mesh(&camera), held, mesh(&camera), tag(-4.)];
        let run = record(&list);
        for p in &mut list {
            shift(p, self.dy);
        }
        let plan = run
            .finish(&list, &camera, self.dy, self.extent)
            .unwrap()
            .unwrap();
        let viewport = plan.viewport();
        assert_eq!(viewport, [left, top + self.dy, side, side]);
        assert_eq!(plan.triangles(), 1..4);
        let vertices = [12, 16, 20].map(|i| {
            let p = &list[2];
            let [x, y, w] = [p[i], p[i + 1], p[i + 2]].map(f32::from_bits);
            // overlay.wgsl reconstructs clip Z from packet W.
            screen(viewport, [x, y, (w - 0.01) * (16. / 15.99), w])
        });
        let [a, b, c] = vertices;
        let expected = 0.25 * a + 0.25 * b + 0.5 * c;
        errors.pixel(expected.truncate(), target);
        // Perspective reciprocal W at the chosen point on the sloping face.
        let face_w = 1. / (0.25 / 2.5 + 0.25 / 3.75 + 0.5 / 5.);
        errors.z(expected.z, depth(face_w));
        let particles = [-0.125, 0., 0.125].map(|offset| Billboard {
            center_world: self.model(aim, face_w + offset),
            size: Vec2::splat(0.1),
            roll_rad: 0.31,
            flip_x: self.hand < 0.,
            rgba: [1.; 4],
        });
        let light = Light {
            ambient: Vec3::ONE,
            toward_light: Vec3::Y,
            direct: Vec3::ZERO,
        };
        let mut out = [[Vertex::default(); 4]; 3];
        let count =
            item_billboards::build(plan.camera(), light, Order::Submitted, &particles, &mut out)
                .unwrap();
        assert_eq!(count, 3);
        assert_eq!(plan.after(count), Ok(Some(4)));
        for (q, offset) in out.iter().zip([-0.125, 0., 0.125]) {
            let points = q.map(|v| screen(viewport, v.clip));
            let center = points.into_iter().sum::<DVec3>() / 4.;
            errors.pixel(center.truncate(), target);
            errors.pixel(center.truncate(), expected.truncate());
            errors.z(center.z, depth(face_w + offset));
            // Window depth interpolates linearly over projected triangle XY.
            let (ab, ac, ap) = (
                (b - a).truncate(),
                (c - a).truncate(),
                (center - a).truncate(),
            );
            let det = ab.perp_dot(ac);
            let (u, v) = (ap.perp_dot(ac) / det, ab.perp_dot(ap) / det);
            assert!(u > 0. && v > 0. && u + v < 1.);
            let surface = a.z + u * (b.z - a.z) + v * (c.z - a.z);
            let delta = center.z - surface;
            if offset == 0. {
                errors.z(center.z, surface);
            } else {
                assert!(delta.abs() > DEPTH_LIMIT);
                assert_eq!(delta < 0., offset < 0.);
                errors.separation = errors.separation.min(delta.abs());
            }
            assert!(points.iter().any(|p| if self.hand > 0. {
                p.x < 0.
            } else {
                p.x >= f64::from(left + side)
            }));
            if self.dy > 0. {
                assert!(points.iter().any(|p| p.y >= f64::from(self.extent[1])));
            }
            errors.samples += 1;
        }
    }
}

fn depth(w: f64) -> f64 {
    (1. - 0.01 / w) / (1. - 0.01 / 16.)
}

// Positive viewport, with the one Y flip performed by Naga.
fn screen(viewport: [f32; 4], clip: [f32; 4]) -> DVec3 {
    let [l, t, w, h] = viewport.map(f64::from);
    let [x, y, z, q] = clip.map(f64::from);
    DVec3::new(
        l + 0.5 * w * (1. + x / q),
        t + 0.5 * h * (1. - y / q),
        z / q,
    )
}

struct Errors {
    pixels: f64,
    depth: f64,
    separation: f64,
    samples: usize,
}

impl Errors {
    fn pixel(&mut self, actual: DVec2, expected: DVec2) {
        let e = (actual - expected).abs().max_element();
        assert!(
            actual.is_finite() && e <= PIXEL_LIMIT,
            "{actual:?} vs {expected:?}"
        );
        self.pixels = self.pixels.max(e);
    }
    fn z(&mut self, actual: f64, expected: f64) {
        let e = (actual - expected).abs();
        assert!(e <= DEPTH_LIMIT, "{actual} vs {expected}");
        self.depth = self.depth.max(e);
    }
}

#[test]
fn particle_prefix_matches_edge_triangle_through_slide_turn_and_reflection() {
    for (extent, square) in [
        (SMALL, [0., 140., 450., 450.]),
        (WIDE, [-185., 270., 820., 820.]),
    ] {
        let mut errors = Errors {
            pixels: 0.,
            depth: 0.,
            separation: 1.,
            samples: 0,
        };
        for yaw in [0., 0.125, 0.5, 0.72] {
            for hand in [-1., 1.] {
                for dy in [0., extent[1] as f32 - square[1] - 120.] {
                    Edge {
                        extent,
                        square,
                        yaw,
                        hand,
                        dy,
                    }
                    .check(&mut errors);
                }
            }
        }
        let Errors {
            pixels,
            depth,
            separation,
            samples,
        } = errors;
        assert_eq!(samples, 48);
        println!(
            "EDGE {} {samples} {pixels:e} {depth:e} {separation:e}",
            extent[0]
        );
    }
    println!(
        "BYTES {} {}",
        size_of::<Run>(),
        size_of::<crate::portrait_particles::Placement>()
    );
}
