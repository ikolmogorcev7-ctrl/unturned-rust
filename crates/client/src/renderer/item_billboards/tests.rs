use super::*;
use crate::item_particles::{Bundle, Forces, LIMIT, Node, ParticleBank, Source, View, Visibility};
use glam::{DVec3, Quat};
use native_assets::source::sha256;
use std::{
    fs,
    mem::{offset_of, size_of},
    path::{Path, PathBuf},
};

const WHITE: Light = Light {
    ambient: Vec3::ONE,
    toward_light: Vec3::Z,
    direct: Vec3::ZERO,
};
const EMPTY: Quad = [Vertex {
    clip: [0.; 4],
    uv: [0.; 2],
    color: [0.; 4],
}; 4];
const WIDE: [f32; 2] = [3440., 1440.];

fn puff(at: Vec3) -> Billboard {
    Billboard {
        center_world: at,
        size: Vec2::splat(0.25),
        rgba: [1., 0.5, 0.25, 0.5],
        ..Billboard::default()
    }
}
fn camera(kind: Projection) -> Camera {
    let matrix = match kind {
        Projection::Perspective => Mat4::perspective_rh(90f32.to_radians(), 1., 1., 9.),
        Projection::Orthographic => Mat4::orthographic_rh(-1., 1., -1., 1., 1., 9.),
    };
    Camera::new(matrix, kind, [256.; 2]).unwrap()
}
fn one(camera: &Camera, p: Billboard) -> Quad {
    let mut dst = [EMPTY];
    assert_eq!(
        build(camera, WHITE, Order::Submitted, &[p], &mut dst),
        Ok(1)
    );
    dst[0]
}
fn pixel(v: Vertex, [width, height]: [f32; 2]) -> [f64; 3] {
    let [x, y, z, w] = v.clip.map(f64::from);
    [
        (1. + x / w) * 0.5 * f64::from(width),
        (1. - y / w) * 0.5 * f64::from(height),
        z / w,
    ]
}
fn center(q: Quad, extent: [f32; 2]) -> [f64; 3] {
    let a = pixel(q[0], extent);
    let b = pixel(q[2], extent);
    std::array::from_fn(|i| (a[i] + b[i]) * 0.5)
}

#[test]
fn format_front_face_uv_and_roll() {
    assert_eq!(size_of::<Vertex>(), 40);
    assert_eq!(
        (
            offset_of!(Vertex, clip),
            offset_of!(Vertex, uv),
            offset_of!(Vertex, color)
        ),
        (0, 16, 24)
    );
    assert_eq!(size_of::<Quad>(), 160);
    for (i, t) in INDICES.as_chunks::<6>().0.iter().enumerate() {
        assert_eq!(*t, [0, 1, 2, 2, 3, 0].map(|x| x + 4 * i as u16));
    }
    let c = camera(Projection::Orthographic);
    let mut p = puff(Vec3::NEG_Z * 3.);
    let base = one(&c, p);
    assert_eq!(base.map(|v| v.uv), [[0., 1.], [1., 1.], [1., 0.], [0., 0.]]);
    assert_eq!(pixel(base[3], [256.; 2]), [112., 112., 0.25]);
    for reflect in [false, true] {
        p.flip_x = reflect;
        let q = one(&c, p);
        for (v, w) in q.iter().zip(base) {
            assert_eq!(v.clip, w.clip);
            assert_eq!(
                v.uv,
                [if reflect { 1. - w.uv[0] } else { w.uv[0] }, w.uv[1]]
            );
        }
        for t in INDICES[..6].as_chunks::<3>().0 {
            let [a, b, d] = t.map(|i| pixel(q[usize::from(i)], [256.; 2]));
            assert!((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1]) < 0.);
        }
    }
    p.roll_rad = std::f32::consts::FRAC_PI_2;
    let q = one(&c, p);
    assert!((pixel(q[0], [256.; 2])[0] - 144.).abs() < 1e-4);
    assert!((pixel(q[0], [256.; 2])[1] - 144.).abs() < 1e-4);
}

#[test]
fn frustum_corners_depth_boundaries_and_screen_limit() {
    for kind in [Projection::Perspective, Projection::Orthographic] {
        let c = camera(kind);
        let mut dst = [EMPTY; 2];
        let count = |p| build(&c, WHITE, Order::Submitted, &[p], &mut [EMPTY]);
        for z in [-2., 0., 0.99, 9.01] {
            assert_eq!(count(puff(Vec3::NEG_Z * z)), Ok(0));
        }
        for z in [1., 9.] {
            assert_eq!(count(puff(Vec3::NEG_Z * z)), Ok(1));
        }
        let span = if kind == Projection::Perspective {
            2.
        } else {
            1.
        };
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
            let p = puff(Vec3::NEG_Z * 2. + dir * (span + 0.0625));
            assert_eq!(count(p), Ok(1)); // center outside but a strip remains
            assert_eq!(count(puff(Vec3::NEG_Z * 2. + dir * (span + 0.125))), Ok(0));
        }
        let mut p = puff(Vec3::new(span + 0.11, span + 0.11, -2.));
        p.roll_rad = std::f32::consts::FRAC_PI_4;
        assert_eq!(count(p), Ok(0)); // bounding box overlaps, quad misses
        p.center_world = Vec3::NEG_Z * 2.;
        p.roll_rad = 0.;
        p.size = Vec2::new(8., 4.);
        let q = one(&c, p);
        assert_eq!(pixel(q[0], [256.; 2])[..2], [64., 160.]);
        assert_eq!(pixel(q[2], [256.; 2])[..2], [192., 96.]);
        p.rgba[3] = 0.;
        assert_eq!(count(p), Ok(0));
        p.rgba[3] = 1.;
        p.size.x = 0.;
        assert_eq!(build(&c, WHITE, Order::Submitted, &[p], &mut dst), Ok(0));
        assert_eq!(dst, [EMPTY; 2]);
    }
}

// Independent camera oracle. Project physical offsets in the camera basis
// with focal length in pixels. No multiplication by the tested VP matrix.
struct Lens {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    extent: [f32; 2],
    perspective: bool,
}
impl Lens {
    fn corner(&self, p: Billboard, index: usize) -> [f64; 3] {
        let [w, h] = self.extent.map(f64::from);
        let rel = p.center_world.as_dvec3() - self.eye.as_dvec3();
        let d = rel.dot(self.forward.as_dvec3());
        let px = if self.perspective {
            0.5 * h / (30f64.to_radians().tan() * d)
        } else {
            h / 4.
        };
        let [sx, sy] = p.size.to_array().map(f64::from);
        let zoom = px.min(0.5 * h / sx.max(sy));
        let (s, c) = f64::from(p.roll_rad).sin_cos();
        let u = if matches!(index, 0 | 3) {
            -sx / 2.
        } else {
            sx / 2.
        };
        let v = if index < 2 { -sy / 2. } else { sy / 2. };
        let z = if self.perspective {
            (1. - 0.01 / d) / (1. - 0.01 / 256.)
        } else {
            (d - 0.01) / (256. - 0.01)
        };
        [
            w * 0.5 + px * rel.dot(self.right.as_dvec3()) + zoom * (c * u - s * v),
            h * 0.5 - px * rel.dot(self.up.as_dvec3()) - zoom * (s * u + c * v),
            z,
        ]
    }
}
#[test]
fn independent_camera_oracle() {
    let mut peak = [0f64; 3];
    let mut cases = 0;
    for extent in [WIDE, [1920., 1080.], [384., 384.]] {
        for q in [
            Quat::IDENTITY,
            Quat::from_rotation_y(0.8) * Quat::from_rotation_x(-0.2) * Quat::from_rotation_z(0.42),
        ] {
            let (right, up, forward) = (q * Vec3::X, q * Vec3::Y, q * Vec3::NEG_Z);
            let eye = Vec3::new(1., -2., 4.);
            let view = Mat4::look_to_rh(eye, forward, up);
            let aspect = extent[0] / extent[1];
            for kind in [Projection::Perspective, Projection::Orthographic] {
                let perspective = kind == Projection::Perspective;
                let proj = if perspective {
                    Mat4::perspective_rh(60f32.to_radians(), aspect, 0.01, 256.)
                } else {
                    Mat4::orthographic_rh(-2. * aspect, 2. * aspect, -2., 2., 0.01, 256.)
                };
                let cam = Camera::new(proj * view, kind, extent).unwrap();
                let lens = Lens {
                    eye,
                    right,
                    up,
                    forward,
                    extent,
                    perspective,
                };
                for side in [-1., 1.] {
                    for depth in [1., 4.] {
                        for scale in [0.2, 12.] {
                            let mut p =
                                puff(eye + forward * depth + right * (side * 0.23) - up * 0.1);
                            p.roll_rad = side * 0.32;
                            p.size = Vec2::new(0.75, 1.) * scale;
                            for (i, v) in one(&cam, p).into_iter().enumerate() {
                                let want = lens.corner(p, i);
                                let got = pixel(v, extent);
                                for k in 0..3 {
                                    let error = (want[k] - got[k]).abs();
                                    assert!(
                                        error < if k == 2 { 2e-6 } else { 0.003 },
                                        "{want:?} {got:?}"
                                    );
                                    peak[k] = peak[k].max(error);
                                }
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 384);
    println!("GPU062 corners={cases} peak_xyz={peak:?}");
}

#[test]
fn order_and_source_alpha_over_opaque_depth() {
    for kind in [Projection::Perspective, Projection::Orthographic] {
        let c = camera(kind);
        let mut items = [
            puff(Vec3::NEG_Z * 2.),
            puff(Vec3::NEG_Z * 4.),
            puff(Vec3::NEG_Z * 4.),
            puff(Vec3::NEG_Z * 7.),
        ];
        for (p, color) in items.iter_mut().zip([
            [1., 0., 0., 0.5],
            [0., 1., 0., 0.5],
            [0., 0., 1., 0.5],
            [1., 1., 1., 0.5],
        ]) {
            p.rgba = color;
        }
        let mut dst = [EMPTY; 4];
        let mut render = |order| {
            assert_eq!(build(&c, WHITE, order, &items, &mut dst), Ok(4));
            let depth = center(one(&c, puff(Vec3::NEG_Z * 5.)), [256.; 2])[2];
            let mut rgb = Vec3::ZERO;
            for q in dst {
                if center(q, [256.; 2])[2] <= depth {
                    let [r, g, b, a] = q[0].color;
                    rgb = Vec3::new(r, g, b) * a + rgb * (1. - a);
                }
            }
            rgb
        };
        assert_eq!(render(Order::Submitted), Vec3::new(0.125, 0.25, 0.5));
        assert_eq!(render(Order::BackToFront), Vec3::new(0.5, 0.125, 0.25));
        assert_eq!(dst.map(|q| q[0].color), [3, 1, 2, 0].map(|i| items[i].rgba));
    }
}

// Software transcription of the sampler and attachment input. The shader
// itself is validated offline; these checks never access a device.
fn shade(raw: &[u8], size: [u32; 2], uv: [f32; 2], tint: [f32; 4]) -> [f32; 4] {
    let [x, y] = std::array::from_fn(|i| {
        ((uv[i].clamp(0., 1.) * size[i] as f32).floor() as u32).min(size[i] - 1)
    });
    let offset = (4 * (y * size[0] + x)) as usize;
    std::array::from_fn(|i| {
        let v = f32::from(raw[offset + i]) / 255.;
        let linear = if i == 3 {
            v
        } else if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
        linear * tint[i]
    })
}

#[test]
fn material_linear_light_and_straight_alpha() {
    let mut dst = [EMPTY];
    let mut p = puff(Vec3::NEG_Z * 3.);
    let c = camera(Projection::Perspective);
    let mut l = Light {
        toward_light: Vec3::Z,
        ambient: Vec3::splat(0.25),
        direct: Vec3::new(0.25, 0.5, 0.75),
    };
    build(&c, l, Order::Submitted, &[p], &mut dst).unwrap();
    let v = dst[0][0];
    assert_eq!(v.color, [0.5, 0.375, 0.25, 0.5]);
    let raw = [
        128, 10, 11, 128, 255, 255, 0, 0, 0, 0, 255, 255, 0, 255, 0, 255,
    ];
    let at = |uv| shade(&raw, [2, 2], uv, v.color);
    let [r, g, b, a] = at([-1., 0.]);
    assert!((r - 0.10793025).abs() < 2e-7 && (g - 0.0011382262).abs() < 2e-7);
    assert!((b - 0.000836634).abs() < 2e-7);
    assert_eq!(a, 64. / 255.);
    assert_eq!(at([0.5, 0.]), [0.5, 0.375, 0., 0.]);
    assert_eq!(at([1., 2.]), [0., 0.375, 0., 0.5]);
    assert_eq!(at([0.5f32.next_down(), 1.]), [0., 0., 0.25, 0.5]);
    let turn = Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let rotated = Camera::new(c.matrix * turn, Projection::Perspective, [256.; 2]).unwrap();
    p.center_world = 3. * Vec3::X;
    l.toward_light = Vec3::X;
    build(&rotated, l, Order::Submitted, &[p], &mut dst).unwrap();
    assert_eq!(dst[0][0].color, [0.25, 0.125, 0.0625, 0.5]);
}

#[test]
fn atomic_limits_and_invalid_inputs() {
    let c = camera(Projection::Perspective);
    let p = puff(Vec3::NEG_Z * 3.);
    let mut dst = [EMPTY; MAX_QUADS];
    let input = [p; MAX_QUADS];
    assert_eq!(
        build(&c, WHITE, Order::BackToFront, &input, &mut dst),
        Ok(MAX_QUADS)
    );
    let before = dst;
    assert_eq!(
        build(&c, WHITE, Order::Submitted, &[p; MAX_QUADS + 1], &mut dst),
        Err(Error::TooMany)
    );
    let mut different = p;
    different.flip_x = true;
    assert_eq!(
        build(&c, WHITE, Order::Submitted, &[different; 2], &mut dst[..1]),
        Err(Error::Capacity { needed: 2 })
    );
    for bad in [
        Billboard {
            size: Vec2::NAN,
            ..p
        },
        Billboard {
            center_world: Vec3::INFINITY,
            ..p
        },
        Billboard {
            roll_rad: f32::NAN,
            ..p
        },
        Billboard {
            size: Vec2::NEG_X,
            ..p
        },
        Billboard {
            rgba: [1., 1., 1., 1.1],
            ..p
        },
    ] {
        assert_eq!(
            build(&c, WHITE, Order::Submitted, &[different, bad], &mut dst),
            Err(Error::Particle(1))
        );
    }
    for bad in [
        Light {
            toward_light: Vec3::ZERO,
            ..WHITE
        },
        Light {
            ambient: Vec3::NAN,
            ..WHITE
        },
        Light {
            direct: Vec3::NEG_Z,
            ..WHITE
        },
        Light {
            ambient: Vec3::splat(65505.),
            ..WHITE
        },
    ] {
        assert_eq!(
            build(&c, bad, Order::Submitted, &[different], &mut dst),
            Err(Error::Light)
        );
    }
    let mut skew = c.matrix;
    skew.x_axis.y = 0.1;
    for m in [
        Mat4::ZERO,
        Mat4::NAN,
        skew,
        Mat4::IDENTITY,
        Mat4::perspective_rh(1., 1., 9., 1.),
    ] {
        assert!(Camera::new(m, Projection::Perspective, WIDE).is_err());
    }
    assert!(Camera::new(c.matrix, Projection::Orthographic, WIDE).is_err());
    assert!(Camera::new(c.matrix, Projection::Perspective, [0., 1.]).is_err());
    assert_eq!(build(&c, WHITE, Order::BackToFront, &[], &mut []), Ok(0));
    assert_eq!(dst, before);
    let hidden = puff(Vec3::Z);
    assert_eq!(
        build(
            &c,
            WHITE,
            Order::Submitted,
            &[hidden, different],
            &mut dst[..1]
        ),
        Ok(1)
    );
    assert_eq!(dst[1..], before[1..]);
}

#[test]
fn mirror_center_once_and_keep_particle_uv_independent() {
    let c = camera(Projection::Perspective);
    let reflected = Camera::new(
        c.matrix * Mat4::from_scale(Vec3::new(-1., 1., 1.)),
        Projection::Perspective,
        [256.; 2],
    )
    .unwrap();
    let p = puff(Vec3::new(0.5, 0., -2.));
    let left = Billboard {
        center_world: Vec3::new(-0.5, 0., -2.),
        ..p
    };
    let original = one(&c, p);
    let other = one(&c, left);
    assert_eq!(
        center(original, [256.; 2])[0] + center(other, [256.; 2])[0],
        256.
    );
    assert_eq!(original.map(|v| v.uv), other.map(|v| v.uv));
    assert_eq!(one(&reflected, p), other);
    assert_eq!(one(&reflected, left), original);
}

#[test]
fn inspect_fitted_square_before_scissor() {
    for turn in [0., 0.25, 0.72] {
        let inspect =
            crate::inspect_projection::Camera::new([230., 40., 320., 840.], turn, 1., true)
                .unwrap();
        let [left, top, w, h] = inspect.square();
        assert_eq!([w, h], [640.; 2]);
        let c = Camera::new(inspect.wgsl_matrix(), Projection::Perspective, [w, h]).unwrap();
        for p in [Vec3::new(0.25, 1.3, -0.4), Vec3::new(-0.15, 0.6, 0.33)] {
            let at = inspect.project(p).unwrap();
            let [x, y, z] = center(one(&c, puff(p)), [w, h]);
            assert!((x + f64::from(left) - f64::from(at.pixel.x)).abs() < 0.003);
            assert!((y + f64::from(top) - f64::from(at.pixel.y)).abs() < 0.003);
            assert!((z - f64::from(at.depth)).abs() < 2e-6);
        }
    }
}

fn pinned(file: &Path, expected: &str) -> serde_json::Value {
    let b = fs::read(file).unwrap();
    assert_eq!(sha256(&b), expected);
    serde_json::from_slice(&b).unwrap()
}

// Read only the two animated ancestors in the authenticated Use fixture.
// Hermite basis in f64, independent of GPU-061's De Casteljau fixture.
fn transform(clip: &serde_json::Value, track: usize, tick: f64) -> (glam::DMat4, DVec3) {
    let curve = |name: &str, index: usize| {
        let c = &clip["tracks"][track][name];
        let t = &clip["times_s"][c["grid"].as_u64().unwrap() as usize];
        let j = (tick / 2.) as usize;
        let dt = t[j + 1].as_f64().unwrap() - t[j].as_f64().unwrap();
        let u = tick / 2. - j as f64;
        let key = |i: usize, k: usize| f64::from(c["keys"][i][k][index].as_f64().unwrap() as f32);
        (1. + (2. * u - 3.) * u * u) * key(j, 0)
            + (3. - 2. * u) * u * u * key(j + 1, 0)
            + dt * u * (1. - u) * ((1. - u) * key(j, 2) - u * key(j + 1, 1))
    };
    let xyz = |n| DVec3::from_array(std::array::from_fn(|i| curve(n, i)));
    let q = glam::DQuat::from_array(std::array::from_fn(|i| curve("r", i))).normalize();
    let s = xyz("s");
    (
        glam::DMat4::from_scale_rotation_translation(s, q, xyz("t")),
        s,
    )
}

#[test]
#[ignore = "local CONTENT-063 and matched GPU061_HELD inputs"]
fn local_use() {
    let root = PathBuf::from(std::env::var_os("GPU061_SOURCE").expect("GPU061_SOURCE"));
    let held = PathBuf::from(std::env::var_os("GPU061_HELD").expect("GPU061_HELD"));
    let receipt =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/agents/agent-3/gpu061/checks.json");
    let bytes = fs::read_to_string(receipt).unwrap().replace("\r\n", "\n");
    assert_eq!(
        sha256(bytes.as_bytes()),
        "4e9e21bde86b0c09434055b2d10f9c1a4e5ded1ca0035e287a7a14d46dee061e"
    );
    let checks: serde_json::Value = serde_json::from_str(&bytes).unwrap();
    let hash = |name: &str| checks["inputs"][name]["sha256"].as_str().unwrap();
    let doc = pinned(&root.join("steam.json"), hash("steam.json"));
    let bank = ParticleBank::load(Some(Bundle {
        root: &root,
        json_sha256: hash("steam.json"),
        rgba_sha256: hash("steam.rgba"),
    }))
    .unwrap()
    .unwrap();
    let index = pinned(
        &held.join("held.json"),
        checks["held_sha256"].as_str().unwrap(),
    );
    let row = doc["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == 1931)
        .unwrap();
    let link = index["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["guid"] == row["guid"])
        .unwrap();
    let m = &row["models"]["equip"];
    assert_eq!(link["model"], m["guid"]);
    let action = link["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Use")
        .unwrap();
    let info = &index["clips"][action["clip"].as_str().unwrap()];
    assert_eq!(
        info["sha256"],
        "2d43cb6ffe6b20a870bc7101ffdb6219e827357d816241b849c996b8e3eb6c13"
    );
    assert_eq!(action["bindings"][2], row["parent"]);
    let clip = pinned(
        &held.join(info["file"].as_str().unwrap()),
        info["sha256"].as_str().unwrap(),
    );
    let source = Source {
        id: row["id"].as_u64().unwrap() as u16,
        asset_guid: row["guid"].as_str().unwrap(),
        model_guid: m["guid"].as_str().unwrap(),
        anchor: m["anchor"].as_str().unwrap(),
        view: View::First,
        node: Node::Equip {
            parent: row["parent"].as_u64().unwrap() as u8,
            node: row["node"].as_u64().unwrap() as u8,
        },
    };
    let mut steam = bank
        .spawn(source, 12345, Forces::default())
        .unwrap()
        .unwrap();
    steam.advance(1.5, 1., Forces::default()).unwrap();
    let mut live = [Billboard::default(); LIMIT];
    let show = Visibility {
        model_active: true,
        camera_open: true,
        layer_mask: 2048,
        lod: 0,
    };
    assert_eq!(steam.collect(Mat4::IDENTITY, show, &mut live).unwrap(), 1);
    let local = live[0];
    let camera = Camera::new(
        Mat4::perspective_rh(60f32.to_radians(), WIDE[0] / WIDE[1], 0.01, 256.),
        Projection::Perspective,
        WIDE,
    )
    .unwrap();
    let vector =
        |v: &serde_json::Value| DVec3::from_array(std::array::from_fn(|i| v[i].as_f64().unwrap()));
    let lens = Lens {
        eye: Vec3::ZERO,
        right: Vec3::X,
        up: Vec3::Y,
        forward: Vec3::NEG_Z,
        extent: WIDE,
        perspective: true,
    };
    let mut peak = 0f64;
    let mut peak_m = 0f64;
    let mut corners = 0;
    for tick in [600, 608, 609, 610] {
        let at = f64::from(tick);
        let (parent, scale) = transform(&clip, 2, at);
        let model = transform(&clip, 0, at).0
            * parent
            * glam::DMat4::from_translation(vector(&m["offset_native"]));
        let sample = &checks["pose"]["measurements_1931"][tick.to_string()];
        assert!((vector(&sample["scale"]) - scale).abs().max_element() < 1e-7);
        assert_eq!((scale.x < 0., scale.z < 0.), (tick == 609, tick == 609));
        peak_m = peak_m.max(
            (model.w_axis.truncate() - vector(&sample["center_hook_m"]))
                .abs()
                .max_element(),
        );
        assert!(peak_m < 2e-6);
        for side in [-1., 1.] {
            let mirror = DVec3::new(side, 1., 1.);
            let offset = DVec3::new(0.23, 0.12, -1.4);
            let world =
                glam::DMat4::from_scale(mirror) * glam::DMat4::from_translation(offset) * model;
            assert_eq!(steam.collect(world.as_mat4(), show, &mut live).unwrap(), 1);
            let expected = Billboard {
                center_world: ((model.transform_point3(local.center_world.as_dvec3()) + offset)
                    * mirror)
                    .as_vec3(),
                size: local.size * scale.truncate().abs().as_vec2(),
                ..local
            };
            assert_eq!(live[0].flip_x, local.flip_x);
            assert!(live[0].size.abs_diff_eq(expected.size, 1e-7));
            for (i, v) in one(&camera, live[0]).into_iter().enumerate() {
                let got = pixel(v, WIDE);
                let want = lens.corner(expected, i);
                peak = peak
                    .max((got[0] - want[0]).abs())
                    .max((got[1] - want[1]).abs());
                assert!(peak < 0.003 && (got[2] - want[2]).abs() < 2e-6);
                corners += 1;
            }
        }
    }
    let zeros = checks["pose"]["x_zero_ticks"].as_array().unwrap();
    assert_eq!(zeros.len(), 2);
    for root in zeros {
        let t = root.as_f64().unwrap();
        let (parent, s) = transform(&clip, 2, t);
        assert!(s.x.abs() < 1e-10);
        let mut singular = (transform(&clip, 0, t).0 * parent).as_mat4();
        singular.x_axis = Vec4::ZERO; // exact collapse, not an epsilon cutoff
        let n = steam.collect(singular, show, &mut live).unwrap();
        assert_eq!(n, 0);
        let mut dst = [EMPTY];
        assert_eq!(
            build(&camera, WHITE, Order::Submitted, &live[..n], &mut dst),
            Ok(0)
        );
        assert_eq!(dst, [EMPTY]);
        assert_eq!(steam.alive(), 1);
    }
    let mut opaque = 0;
    let tint = one(
        &camera,
        Billboard {
            center_world: Vec3::NEG_Z,
            ..local
        },
    )[0]
    .color;
    assert_eq!(bank.size(), [8, 8]);
    for (i, p) in bank.rgba().as_chunks::<4>().0.iter().enumerate() {
        let uv = [(i % 8) as f32, (i / 8) as f32].map(|v| (v + 0.5) / 8.);
        let texel = shade(bank.rgba(), bank.size(), uv, tint);
        assert_eq!(&texel[..3], &tint[..3]);
        assert!(matches!(p[3], 0 | 255));
        assert_eq!(
            texel[3],
            if p[3] == 0 {
                0.
            } else {
                opaque += 1;
                tint[3]
            }
        );
    }
    assert_eq!((corners, opaque), (32, 42));
    println!(
        "GPU062 Use corners={corners} peak_px={peak:e} peak_m={peak_m:e} collapse=2 texels=64 opaque={opaque}"
    );
}

#[test]
#[ignore = "local CPU timing, run separately in release"]
fn local_cost() {
    use std::{hint::black_box, time::Instant};
    let c = camera(Projection::Perspective);
    let list: [Billboard; MAX_QUADS] =
        std::array::from_fn(|i| puff(Vec3::NEG_Z * (2. + (i * 37 % 127) as f32 / 24.)));
    let mut dst = [EMPTY; MAX_QUADS];
    println!(
        "GPU062 scratch={} indices={}",
        size_of::<[Projected; MAX_QUADS]>(),
        size_of_val(&INDICES)
    );
    for n in [1, LIMIT, MAX_QUADS] {
        for mode in [Order::Submitted, Order::BackToFront] {
            let mut run = || {
                let got = build(
                    black_box(&c),
                    black_box(WHITE),
                    black_box(mode),
                    black_box(&list[..n]),
                    &mut dst,
                )
                .unwrap();
                assert_eq!(got, n);
                black_box(&dst[..got]);
            };
            for _ in 0..1000 {
                run()
            }
            const COUNT: u32 = 20000;
            let mut samples: [u128; 9] = std::array::from_fn(|_| {
                let start = Instant::now();
                for _ in 0..COUNT {
                    run()
                }
                start.elapsed().as_nanos() / u128::from(COUNT)
            });
            samples.sort_unstable();
            println!("GPU062 count={n} order={mode:?} ns={samples:?}");
        }
    }
}
