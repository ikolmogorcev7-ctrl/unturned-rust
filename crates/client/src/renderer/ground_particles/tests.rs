use super::*;
use crate::{
    item_billboards::{Light, Vertex},
    item_emitters::Emitters,
    item_particles::{Billboard, Bundle, Forces, LIMIT, ParticleBank},
};
use glam::{DVec3, DVec4};
use native_assets::source::sha256;
use serde::Deserialize;
use std::path::PathBuf;

const VISIBLE: Visibility = Visibility {
    model_active: true,
    camera_open: true,
    layer_mask: 1 << 13,
    lod: 0,
};
const LOD: Lod = Lod {
    reference_native: Vec3::new(0.2, 0.3, -0.1),
    group_size: 1.,
    lod0: 0.2,
    lod1: 0.03,
};
const EXTENT: [f32; 2] = [3440., 1440.];

fn fixture() -> (Item<'static>, Effect<'static>) {
    let source = Source {
        id: 21,
        asset_guid: "00112233445566778899aabbccddeeff",
        model_guid: "0102030405060708090a0b0c0d0e0f10",
        anchor: "Item/Child/Vent",
        view: View::Ground,
        node: Node::Item(-37),
    };
    (
        Item {
            id: source.id,
            asset_guid: source.asset_guid,
            model_guid: source.model_guid,
            prefab: "items/test/item.prefab",
            root: 55,
            marker: Some((source.anchor, -37)),
            model_offset: Vec3::new(0.03, 0.04, 0.05),
        },
        Effect {
            source,
            prefab: "Items/Test/Item.prefab",
            root: 55,
            offset_native: Vec3::new(0.3, -0.2, -0.4),
        },
    )
}

fn local(root: [f32; 3]) -> Option<(Quat, [f32; 3])> {
    Some((Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), root))
}

#[test]
fn no_fallback_or_role_substitution() {
    let (i, e) = fixture();
    let no_node = Item { marker: None, ..i };
    assert!(bind(no_node, None, None).unwrap().is_none());
    assert_eq!(bind(i, None, None).unwrap_err(), Error::Mismatch);
    assert_eq!(bind(no_node, Some(e), None).unwrap_err(), Error::Mismatch);
    let s = e.source;
    for source in [
        Source { id: s.id + 1, ..s },
        Source {
            asset_guid: s.model_guid,
            ..s
        },
        Source {
            model_guid: s.asset_guid,
            ..s
        },
        Source {
            anchor: "Item/Other/Vent",
            ..s
        },
        Source {
            node: Node::Item(37),
            ..s
        },
        Source {
            node: Node::Equip { parent: 1, node: 2 },
            ..s
        },
        Source {
            view: View::First,
            ..s
        },
        Source {
            view: View::Third,
            ..s
        },
        Source {
            view: View::Inventory,
            ..s
        },
        Source {
            view: View::Inspect,
            ..s
        },
    ] {
        assert_eq!(
            bind(i, Some(Effect { source, ..e }), local([0.; 3])).unwrap_err(),
            Error::Mismatch
        );
    }
    for bad in [
        Effect { root: -55, ..e },
        Effect {
            prefab: "Items/Other/Item.prefab",
            ..e
        },
    ] {
        assert_eq!(
            bind(i, Some(bad), local([0.; 3])).unwrap_err(),
            Error::Mismatch
        );
    }
    for bad in [
        Item { id: 0, ..i },
        Item {
            model_guid: i.asset_guid,
            ..i
        },
        Item {
            asset_guid: "00000000000000000000000000000000",
            ..i
        },
        Item {
            model_guid: "bogus",
            ..i
        },
        Item { root: 0, ..i },
        Item {
            prefab: "Items/../Item.prefab",
            ..i
        },
        Item {
            prefab: "Items/Test/Equipable.prefab",
            ..i
        },
    ] {
        assert_eq!(bind(bad, Some(e), local([0.; 3])).unwrap_err(), Error::Item);
    }
    for (anchor, id) in [
        ("Equipable/Effect", -37),
        ("Item/../Effect", -37),
        (s.anchor, 0),
        (s.anchor, i.root),
    ] {
        let marker = Some((anchor, id));
        let source = Source {
            anchor,
            node: Node::Item(id),
            ..s
        };
        assert_eq!(
            bind(
                Item { marker, ..i },
                Some(Effect { source, ..e }),
                local([0.; 3])
            )
            .unwrap_err(),
            Error::Mismatch
        );
    }
}

#[test]
fn reject_invalid_local_and_frame_inputs() {
    let (i, e) = fixture();
    for model in [
        None,
        local([f32::INFINITY; 3]),
        local([2e12; 3]),
        Some((Quat::NAN, [0.; 3])),
    ] {
        assert_eq!(bind(i, Some(e), model).unwrap_err(), Error::LocalPose);
    }
    for bad in [f32::NAN, f32::NEG_INFINITY, 1024.01] {
        let off = Vec3::splat(bad);
        assert_eq!(
            bind(
                i,
                Some(Effect {
                    offset_native: off,
                    ..e
                }),
                local([0.; 3])
            )
            .unwrap_err(),
            Error::LocalPose
        );
    }
    assert_eq!(
        bind(
            Item {
                model_offset: Vec3::splat(4.01),
                ..i
            },
            Some(e),
            local([0.; 3])
        )
        .unwrap_err(),
        Error::LocalPose
    );
    let (_, b) = bind(i, Some(e), local([0.; 3])).unwrap().unwrap();
    assert_eq!(
        b.pose(i.id + 1, [0.; 3], Quat::IDENTITY).unwrap_err(),
        Error::Mismatch
    );
    for (p, q) in [
        ([0.; 3], Quat::NAN),
        ([0.; 3], Quat::from_xyzw(0., 0., 0., 2.)),
        ([f32::NAN; 3], Quat::IDENTITY),
        ([2e12; 3], Quat::IDENTITY),
    ] {
        assert_eq!(b.pose(i.id, p, q).unwrap_err(), Error::WorldPose);
    }
    let pose = b.pose(i.id, [0.; 3], Quat::IDENTITY).unwrap();
    assert!(
        pose.lod_reference(Lod {
            reference_native: Vec3::NAN,
            ..LOD
        })
        .is_err()
    );
    assert!(camera(Mat4::IDENTITY, Projection::Perspective, EXTENT).is_err());
    assert!(camera(Mat4::NAN, Projection::Orthographic, EXTENT).is_err());
    assert!(camera(Mat4::IDENTITY, Projection::Orthographic, [0., 1.]).is_err());
}

fn boundaries(lod: Lod) {
    for h in [lod.lod0, lod.lod1] {
        assert_eq!(
            lod.eligible(f32::from_bits(h.to_bits() - 1)).unwrap(),
            Some(false)
        );
        assert_eq!(lod.eligible(h).unwrap(), None);
        assert_eq!(
            lod.eligible(f32::from_bits(h.to_bits() + 1)).unwrap(),
            Some(h == lod.lod0)
        );
    }
    assert!(lod.eligible(f32::NAN).is_err());
}

#[test]
fn invisible_groups_preserve_the_callers_key_masks_and_pose() {
    let (i, e) = fixture();
    let (_, b) = bind(i, Some(e), local([0.; 3])).unwrap().unwrap();
    let p = b.pose(i.id, [3., 1., 0.], Quat::IDENTITY).unwrap();
    let (_, depth) = camera(Mat4::IDENTITY, Projection::Orthographic, EXTENT).unwrap();
    for (n, v) in gates().into_iter().enumerate() {
        let key = Key(98 + n as u64);
        let g = p.group(key, v, depth).unwrap();
        assert_eq!(g.key, key);
        assert_eq!(g.world_from_node, p.world_from_node);
        assert_eq!(g.visibility.camera_open, v.camera_open);
        assert_eq!(g.visibility.model_active, v.model_active);
        assert_eq!(g.visibility.layer_mask, v.layer_mask);
        assert_eq!(g.visibility.lod, v.lod);
    }
}

fn gates() -> [Visibility; 5] {
    [
        Visibility {
            camera_open: false,
            ..VISIBLE
        },
        Visibility {
            model_active: false,
            ..VISIBLE
        },
        Visibility {
            layer_mask: !(1 << 13),
            ..VISIBLE
        },
        Visibility { lod: 1, ..VISIBLE },
        Visibility { lod: 2, ..VISIBLE },
    ]
}

#[test]
fn signed_axial_order_and_lod_ties() {
    boundaries(LOD);
    let (i, e) = fixture();
    let (_, b) = bind(i, Some(e), local([0.; 3])).unwrap().unwrap();
    let vp = Mat4::perspective_rh(1., 1., 0.1, 100.);
    let (_, depth) = camera(vp, Projection::Perspective, [400.; 2]).unwrap();
    let at = |x, z| {
        b.pose(i.id, [x, 0., z], Quat::IDENTITY)
            .unwrap()
            .group(Key(3), VISIBLE, depth)
            .unwrap()
            .depth
    };
    assert_eq!(at(12., -1.), at(0., -1.));
    assert!(at(12., -1.) < at(0., -3.));
    assert!(at(0., 1.) < 0.);
}

// Independent rotations of coordinate pairs in f64. Apply X, Y, Z in order.
fn turn(mut v: DVec3, angles: [i32; 3]) -> DVec3 {
    for (i, degrees) in angles.into_iter().enumerate() {
        let (s, c) = f64::from(degrees).to_radians().sin_cos();
        let (a, b) = ((i + 1) % 3, (i + 2) % 3);
        (v[a], v[b]) = (c * v[a] - s * v[b], s * v[a] + c * v[b]);
    }
    v
}

fn projections() -> [(Projection, Mat4); 2] {
    let view = Mat4::look_at_rh(Vec3::new(4., 3., 7.), Vec3::new(1., 1., -1.), Vec3::Y);
    let a = EXTENT[0] / EXTENT[1];
    [
        (
            Projection::Perspective,
            Mat4::perspective_rh(60_f32.to_radians(), a, 0.125, 64.) * view,
        ),
        (
            Projection::Orthographic,
            Mat4::orthographic_rh(-3. * a, 3. * a, -3., 3., 0.125, 64.) * view,
        ),
    ]
}

// Derive clip coordinates without the submitted matrix or camera helper.
fn project(point: DVec3, kind: Projection) -> DVec4 {
    let d = point - DVec3::new(4., 3., 7.);
    let f = DVec3::new(-3., -2., -8.).normalize();
    let r = f.cross(DVec3::Y).normalize();
    let u = r.cross(f);
    let z = d.dot(f);
    let (scale, range, w) = match kind {
        Projection::Perspective => (3_f64.sqrt(), 64., z),
        Projection::Orthographic => (1. / 3., 1., 1.),
    };
    DVec4::new(
        d.dot(r) * scale * 18. / 43.,
        d.dot(u) * scale,
        (z - 0.125) * range / (64. - 0.125),
        w,
    )
}

#[derive(Default, serde::Serialize)]
struct Errors {
    spatial: f64,
    axis: f64,
    depth: f64,
    clip: f64,
    pixels: f64,
    views: usize,
    quads: usize,
}

impl Errors {
    fn compare(&mut self, actual: DVec4, expected: DVec4) {
        self.clip = self.clip.max((actual - expected).abs().max_element());
        let delta = actual.truncate() / actual.w - expected.truncate() / expected.w;
        self.pixels = self
            .pixels
            .max((delta.x * 1720.).abs())
            .max((delta.y * 720.).abs());
        assert!(
            actual.is_finite()
                && expected.is_finite()
                && actual.w > 0.
                && expected.w > 0.
                && self.clip <= 1e-5
                && self.pixels <= 0.01
        );
    }
}

const TURNS: [[i32; 3]; 8] = [
    [0; 3],
    [90, 0, 0],
    [-90, 0, 0],
    [0, 90, 0],
    [0, -90, 0],
    [0, 0, 90],
    [0, 0, -90],
    [23, -47, 71],
];

struct Case {
    kind: u16,
    binding: Binding,
    lod: Lod,
    point: DVec3,
    reference: DVec3,
}

impl Case {
    fn check(
        &self,
        errors: &mut Errors,
        mut visit: impl FnMut(&Camera, Group, Projection, [i32; 3], DVec3, &mut Errors),
    ) {
        for angles in TURNS {
            let [x, y, z] = angles.map(|d| (d as f32).to_radians());
            let q = Quat::from_rotation_z(z) * Quat::from_rotation_y(y) * Quat::from_rotation_x(x);
            let base = DVec3::new(1., 0.25, -1.);
            let pose = self
                .binding
                .pose(self.kind, base.as_vec3().to_array(), q)
                .unwrap();
            let point = base + turn(self.point, angles);
            let reference = base + turn(self.reference, angles);
            let actual = pose.world_from_node.w_axis.truncate().as_dvec3();
            let center = pose.lod_reference(self.lod).unwrap().as_dvec3();
            errors.spatial = errors
                .spatial
                .max(actual.distance(point))
                .max(center.distance(reference));
            assert!(actual.is_finite() && center.is_finite() && errors.spatial <= 2e-6);
            for (axis, expected) in [
                (Vec3::X, DVec3::X),
                (Vec3::Y, DVec3::Z),
                (Vec3::Z, -DVec3::Y),
            ] {
                for value in [
                    pose.world_rotation * axis,
                    pose.world_from_node.transform_vector3(axis),
                ] {
                    errors.axis = errors
                        .axis
                        .max(value.as_dvec3().distance(turn(expected, angles)));
                    assert!(value.is_finite() && errors.axis <= 2e-6);
                }
            }
            for (projection, vp) in projections() {
                let (camera, depth) = camera(vp, projection, EXTENT).unwrap();
                let group = pose
                    .group(Key(u64::from(self.kind)), VISIBLE, depth)
                    .unwrap();
                let expected = project(point, projection);
                let d = match projection {
                    Projection::Perspective => expected.w,
                    Projection::Orthographic => expected.z,
                };
                errors.depth = errors.depth.max((f64::from(group.depth) - d).abs());
                assert!(errors.depth <= 1e-5);
                errors.compare((vp * group.world_from_node.w_axis).as_dvec4(), expected);
                errors.views += 1;
                visit(&camera, group, projection, angles, point, errors);
            }
        }
    }
}

#[test]
fn pivot_correction_offset_and_axes_once() {
    let (i, e) = fixture();
    let (_, binding) = bind(i, Some(e), local([0.1, 0.2, -0.3])).unwrap().unwrap();
    // Root minus rotated model correction = (0.07,0.25,-0.34).
    let case = Case {
        kind: i.id,
        binding,
        lod: LOD,
        point: DVec3::new(0.37, 0.65, -0.54),
        reference: DVec3::new(0.27, 0.35, -0.04),
    };
    let mut errors = Errors::default();
    case.check(&mut errors, |_, _, _, _, _, _| {});
    assert_eq!(errors.views, 16);
}

#[test]
fn follows_published_body_during_drop_and_contact() {
    use native_engine::{
        Aabb,
        ground::{DropWorld, Shape},
    };
    let (item, e) = fixture();
    let model = local([0.1, 0.2, -0.3]);
    let (_, binding) = bind(item, Some(e), model).unwrap().unwrap();
    let shape = Shape {
        half: Vec3::new(0.25, 0.19, 0.12),
        orientation: model.unwrap().0,
        pivot: Vec3::new(0.07, 0.25, -0.34),
        center: Vec3::new(0.07, 0.29, -0.34),
        height: 0.21,
    };
    let floor = [Aabb {
        min: [-4., -1., -4.],
        max: [4., 0., 4.],
    }];
    let world = DropWorld {
        boxes: &floor,
        ..Default::default()
    };
    let anchor = Vec3::new(0.25, 0., 0.75);
    let mut drop = shape.spawn(23, anchor, 0.45, 99);
    let initial = drop.body(23, shape);
    assert!(initial.pivot.abs_diff_eq(anchor + Vec3::Y * 0.75, 2e-6));
    let mut spun = false;
    for _ in 0..120 {
        drop.step(shape, world);
        let body = drop.body(23, shape);
        assert_eq!(body.anchor, anchor);
        spun |= body.rotation.dot(initial.rotation).abs() < 0.99999;
        let pose = binding
            .pose(item.id, body.base.to_array(), body.rotation)
            .unwrap();
        // Shader-style rotation applied to the already corrected emission point.
        let q = Vec4::from_array(body.rotation.to_array()).as_dvec4();
        let p = DVec3::new(0.37, 0.65, -0.54);
        let twice = 2. * q.truncate().cross(p);
        let expected = body.base.as_dvec3() + p + q.w * twice + q.truncate().cross(twice);
        let actual = pose.world_from_node.w_axis.truncate();
        assert!(actual.as_dvec3().distance(expected) <= 2e-6);
        assert!(
            pose.lod_reference(Lod {
                reference_native: Vec3::ZERO,
                ..LOD
            })
            .unwrap()
            .abs_diff_eq(body.pivot, 2e-6)
        );
    }
    assert!(spun && drop.body(23, shape).pivot.y < initial.pivot.y - 0.25);
}

#[derive(Deserialize)]
struct Row<'a> {
    id: u16,
    asset_guid: &'a str,
    model_guid: &'a str,
    prefab: &'a str,
    root: i64,
    anchor: Option<&'a str>,
    node: Option<i64>,
    transform: Option<i64>,
    pivot: Option<[f32; 3]>,
    point: Option<[f64; 3]>,
    reference: Option<[f64; 3]>,
}

fn ground(m: &serde_json::Value) -> Effect<'_> {
    let f = &m["models"]["item"];
    Effect {
        source: Source {
            id: u16::try_from(m["id"].as_u64().unwrap()).unwrap(),
            asset_guid: m["guid"].as_str().unwrap(),
            model_guid: f["guid"].as_str().unwrap(),
            node: Node::Item(f["node"].as_str().unwrap().parse().unwrap()),
            anchor: f["anchor"].as_str().unwrap(),
            view: View::Ground,
        },
        prefab: f["path"].as_str().unwrap(),
        root: f["root"].as_str().unwrap().parse().unwrap(),
        offset_native: Vec3::from_array(
            serde_json::from_value(f["offset_native"].clone()).unwrap(),
        ),
    }
}

fn check_quads(emit: &mut Emitters, case: &Case, errors: &mut Errors) {
    let key = Key(u64::from(case.kind));
    let instance = emit.get(key).unwrap();
    let time = instance.elapsed();
    let mut local = [Billboard::default(); LIMIT];
    // Isolate live particle positions from the placement under test.
    let n = instance
        .collect(Mat4::IDENTITY, VISIBLE, &mut local)
        .unwrap();
    assert!(n > 0);
    let light = Light {
        ambient: Vec3::ONE,
        toward_light: Vec3::Y,
        direct: Vec3::ZERO,
    };
    let mut out = [[Vertex::default(); 4]; LIMIT];
    case.check(
        errors,
        |camera, group, projection, angles, point, errors| {
            for visibility in gates() {
                let hidden = Group {
                    visibility,
                    ..group
                };
                assert_eq!(emit.collect(camera, light, &[hidden], &mut out).unwrap(), 0);
            }
            assert_eq!(emit.collect(camera, light, &[group], &mut out).unwrap(), n);
            for (quad, p) in out[..n].iter().zip(&local) {
                let [x, y, z] = p.center_world.as_dvec3().to_array();
                let expected = project(point + turn(DVec3::new(x, -z, y), angles), projection);
                let actual = quad
                    .iter()
                    .map(|v| Vec4::from_array(v.clip).as_dvec4())
                    .sum::<DVec4>()
                    / 4.;
                errors.compare(actual, expected);
                errors.quads += 1;
            }
        },
    );
    assert_eq!(emit.get(key).unwrap().elapsed(), time);
}

#[test]
#[ignore = "local authenticated CONTENT-063 files and independent ground controls"]
fn local_controls() {
    let root = PathBuf::from(std::env::var_os("GPU066_ROOT").expect("GPU066_ROOT"));
    let bundle = Bundle {
        root: &root,
        json_sha256: "e85a14b25e8e75913cade300d2d8c24e43fcc71c2f0e56cc1131c1d1161fd48d",
        rgba_sha256: "671a399da31e15c34dd16be08e02eec0d0099703116a76cf9a5dfea5979e575b",
    };
    let mut emit = Emitters::new(ParticleBank::load(Some(bundle)).unwrap());
    let bytes = std::fs::read(root.join("controls.json")).unwrap();
    assert_eq!(
        sha256(&bytes),
        "b4f1ff224db15f06d6a1f18675bd0ebf896689a3819082267de429fbf8489d66"
    );
    let rows: Vec<Row<'_>> = serde_json::from_slice(&bytes).unwrap();
    let profile = std::fs::read(root.join("steam.json")).unwrap();
    assert_eq!(sha256(&profile), bundle.json_sha256);
    let json: serde_json::Value = serde_json::from_slice(&profile).unwrap();
    let models = json["models"].as_array().unwrap();
    assert_eq!((rows.len(), models.len()), (171, 3));
    let mut errors = Errors::default();
    let mut found = Vec::new();
    for row in rows {
        let item = Item {
            id: row.id,
            asset_guid: row.asset_guid,
            model_guid: row.model_guid,
            prefab: row.prefab,
            root: row.root,
            marker: row.anchor.zip(row.node),
            model_offset: Vec3::ZERO,
        };
        let effect = models.iter().find(|m| m["id"] == item.id).map(ground);
        let model = row.pivot.and_then(local);
        let Some((source, binding)) = bind(item, effect, model).unwrap() else {
            assert!(item.marker.is_none() && effect.is_none());
            continue;
        };
        found.push(item.id);
        for m in models {
            assert_eq!(m["instance"], "1931");
            if m["id"] != item.id {
                assert_eq!(
                    bind(item, Some(ground(m)), model).unwrap_err(),
                    Error::Mismatch
                );
            }
        }
        let wrong = Node::Item(row.transform.unwrap());
        let invalid = Source {
            node: wrong,
            ..source
        };
        assert_eq!(
            bind(
                item,
                Some(Effect {
                    source: invalid,
                    ..effect.unwrap()
                }),
                model
            )
            .unwrap_err(),
            Error::Mismatch
        );
        let key = Key(u64::from(item.id));
        let forces = Forces {
            world_rotation: binding
                .pose(item.id, [0.; 3], Quat::IDENTITY)
                .unwrap()
                .world_rotation,
            external_world: Vec3::ZERO,
        };
        assert!(emit.attach(key, invalid, 7, forces).is_err());
        assert!(emit.get(key).is_none());
        assert!(emit.attach(key, source, key.0, forces).unwrap());
        let lod = emit.get(key).unwrap().lod();
        assert_eq!((lod.lod0, lod.lod1), (0.2, 0.03));
        boundaries(lod);
        let case = Case {
            kind: item.id,
            binding,
            lod,
            point: DVec3::from_array(row.point.unwrap()),
            reference: DVec3::from_array(row.reference.unwrap()),
        };
        check_quads(&mut emit, &case, &mut errors);
    }
    let mut declared: Vec<_> = emit.bank().unwrap().definitions().collect();
    declared.sort_unstable();
    assert_eq!(found, declared);
    assert_eq!(found, [1931, 1938, 1978]);
    assert_eq!(errors.views, 48);
    println!(
        "CONTROL {}",
        serde_json::json!({"kinds":found,"max_and_counts":errors,
        "binding_bytes":size_of::<Binding>(),"pose_bytes":size_of::<Pose>(),"depth_bytes":size_of::<Depth>()})
    );
}

#[test]
fn same_definition_keeps_each_drops_pose_when_reordered_or_hidden() {
    use std::f32::consts::FRAC_PI_2;
    let (item, e) = fixture();
    let (_, binding) = bind(item, Some(e), local([0.1, 0.2, -0.3]))
        .unwrap()
        .unwrap();
    let vp = Mat4::perspective_rh(1., 2., 0.125, 64.);
    let (_, depth) = camera(vp, Projection::Perspective, [800., 400.]).unwrap();

    // Two lifetimes of one definition. Even the low 32 bits of the keys agree.
    let keys = [Key(7), Key(7 + (1 << 32))];
    let a = binding
        .pose(item.id, [-1., 0., -3.], Quat::from_rotation_y(FRAC_PI_2))
        .unwrap();
    let b = binding
        .pose(item.id, [1., 0.25, -5.], Quat::from_rotation_z(FRAC_PI_2))
        .unwrap();
    // Rotate (0.37, 0.65, -0.54) and the pre-rotated axes (X, Z, -Y) by hand.
    let expected = [
        Mat4::from_cols(
            -Vec4::Z,
            Vec4::X,
            -Vec4::Y,
            Vec4::new(-1.54, 0.65, -3.37, 1.),
        ),
        Mat4::from_cols(Vec4::Y, Vec4::Z, Vec4::X, Vec4::new(0.35, 0.62, -5.54, 1.)),
    ];
    for order in [[0, 1], [1, 0]] {
        for hidden in [None, Some(0), Some(1), None] {
            let groups = order.map(|i| {
                let v = Visibility {
                    model_active: hidden != Some(i),
                    ..VISIBLE
                };
                [a, b][i].group(keys[i], v, depth).unwrap()
            });
            let mut shown = groups.iter().filter(|g| g.visibility.model_active);
            for i in order.into_iter().filter(|i| Some(*i) != hidden) {
                let g = shown.next().unwrap();
                assert_eq!(g.key, keys[i]);
                assert!(g.world_from_node.abs_diff_eq(expected[i], 2e-6));
                assert!((g.depth + expected[i].w_axis.z).abs() <= 2e-6);
            }
            assert!(shown.next().is_none());
        }
    }
}
