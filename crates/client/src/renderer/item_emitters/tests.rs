use crate::{
    item_billboards::{self as draw, Camera, Light, Order, Projection, Quad, Vertex},
    item_emitters::{Emitters, Error, Group, Key, MAX_OUTPUT, MAX_SOURCES, Step},
    item_particles::{
        self as particles, Billboard, Bundle, Forces, Instance, LIMIT, Node, ParticleBank, Source,
        View, Visibility,
    },
    measured,
};
use glam::Mat4;
use glam::{Quat, Vec3, Vec4};
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const LIGHT: Light = Light {
    ambient: Vec3::splat(0.35),
    direct: Vec3::splat(0.65),
    toward_light: Vec3::Z,
};
const EMPTY: Quad = [Vertex {
    clip: [0.; 4],
    uv: [0.; 2],
    color: [0.; 4],
}; 4];
const FORCE: Forces = Forces {
    world_rotation: Quat::IDENTITY,
    external_world: Vec3::ZERO,
};
fn source(view: View) -> Source<'static> {
    let held = !matches!(view, View::Ground | View::Inventory);
    Source {
        id: 91,
        asset_guid: "11111111111111111111111111111111",
        view,
        model_guid: if held {
            "22222222222222222222222222222222"
        } else {
            "33333333333333333333333333333333"
        },
        node: if held {
            Node::Equip { parent: 3, node: 4 }
        } else {
            Node::Item(2)
        },
        anchor: if held {
            "Held/Moving/Point"
        } else {
            "World/Point"
        },
    }
}

// A dense synthetic source guarantees exactly ten visible particles after
// prewarm. No real texture bytes, file names or asset identities are needed.
fn fixture() -> Emitters {
    let model = |view| {
        let src = source(view);
        json!({"guid":src.model_guid,"root":"1","anchor":src.anchor,
            "path":if view==View::Ground{"test/World.prefab"}else{"test/Held.prefab"},
            "node":"2","offset_native":[0,0,0],"lod0":0.4,"prewarm":view==View::Ground,
            "moveWithTransform":0,"max_particles":10,"particle":"3","renderer":"4",
            "lod1":0.2,"reference_native":[0,0,0],"group_size":1})
    };
    let src = source(View::Ground);
    let tex = "44444444444444444444444444444444";
    let mat = "55555555555555555555555555555555";
    let bytes = [1, 2, 3, 4];
    let pin = sha256(&bytes);
    let doc = json!({"schema":1,"units":"native metres seconds radians xyzw. angles below are source billboard angles",
        "models":[{"id":src.id,"guid":src.asset_guid,
            "models":{"item":model(View::Ground),"equip":model(View::First)},
            "parent":3,"node":4,"material":mat,"texture":tex,"audio":null,"audio_use":"","warmth":0,
            "dat":"","dat_sha256":"","actions":[],"instance":"example","reward":0,"hook":""}],
        "visibility":{"ground":{"model":"item","layer":2},"inventory":{"model":"item","layer":2,"snapshot":true},
            "first":{"model":"equip","layer":3},"third":{"model":"equip","layer":4},
            "inspect":{"model":"equip","layer":5},"require_lod":0},
        "simulation":{"space":"local","scaling":"hierarchy","culling":"automatic","length":3,"speed":1,
            "loop":true,"play_on_awake":true,"delay":0,"auto_seed":true,"limit":10,"duration":[4,4],
            "per_second":[5,5],"initial_speed":0,"initial_size":0.1,"gravity":0,"angle":[-1,1],
            "angular_speed":[0.5,0.5],"shape":"circle","radius":0.05,"thickness":1,"arc_deg":360,
            "random_arc":true,"force_world_y":[0,0],"force_randomize_per_frame":false,
            "external_multiplier":1,"external_mask":4294967295u32,
            "size_time_value_in_out":[[0,1,0,0],[0.5,1,0,0],[1,1,0,0]],"rgb":[0.5,0.75,1],
            "alpha_time_u16_value":[[0,1],[15000,1],[30000,1],[45000,1],[65535,1]]},
        "render":{"material_id":"5","material":mat,"shader":"Particles/Standard Surface","queue":3000,"lighting":1,
            "z_write":0,"blend":[5,10],"soft_particles":0,"distortion":0,"mode":"view_billboard","allow_roll":true,
            "flip_x":0.5,"min_size":0,"max_size":0.5,
            "texture":{"path_id":"6","asset":"test/swab.png","guid":tex,"sha256":sha256(b"example"),"format":4,
            "color_space":1,"filter":0,"aniso":16,"wrap":[1,1],"mip_bias":0,
            "mips":[{"width":1,"height":1,"sha256":pin,"bytes":4,"offset":0}],
            "file":"steam.rgba","layout":"RGBA8 top to bottom","uv_scale":[1,1],"uv_offset":[0,0]}}});
    let temp = tempfile::tempdir().unwrap();
    let raw = serde_json::to_vec(&doc).unwrap();
    fs::write(temp.path().join("steam.json"), &raw).unwrap();
    fs::write(temp.path().join("steam.rgba"), bytes).unwrap();
    Emitters::new(
        ParticleBank::load(Some(Bundle {
            root: temp.path(),
            json_sha256: &sha256(&raw),
            rgba_sha256: &pin,
        }))
        .unwrap(),
    )
}

fn add(e: &mut Emitters, id: u64, v: View) -> Key {
    let k = Key(id);
    assert!(e.attach(k, source(v), id + 1, FORCE).unwrap());
    k
}
fn camera() -> Camera {
    Camera::new(
        Mat4::perspective_rh(1.2, 2., 0.01, 100.),
        Projection::Perspective,
        [960., 480.],
    )
    .unwrap()
}
fn group(key: Key, depth: f32) -> Group {
    Group {
        key,
        depth,
        world_from_node: Mat4::from_translation(Vec3::NEG_Z * depth),
        visibility: Visibility {
            model_active: true,
            camera_open: true,
            layer_mask: u32::MAX,
            lod: 0,
        },
    }
}
fn advance(seconds: f64) -> Step {
    Step::Advance {
        seconds,
        time_scale: 1.,
        forces: FORCE,
    }
}
fn elapsed(e: &Emitters, k: Key) -> f64 {
    e.get(k).unwrap().elapsed()
}
fn sample(e: &mut Emitters, g: Group) -> Vec<Quad> {
    let mut dst = [EMPTY; LIMIT];
    let n = e.collect(&camera(), LIGHT, &[g], &mut dst).unwrap();
    dst[..n].to_vec()
}

#[test]
fn separate_lifetimes_and_transactional_replacement() {
    let mut e = fixture();
    let src = source(View::First);
    let a = add(&mut e, 20, View::First);
    let b = add(&mut e, 12, View::First);
    assert_eq!(elapsed(&e, a), 0.);
    e.step(a, 9, advance(1.)).unwrap();
    e.step(b, 9, advance(0.4)).unwrap();
    let first = sample(&mut e, group(a, 2.));
    let second = sample(&mut e, group(b, 2.));
    assert_eq!((first.len(), second.len()), (5, 2));
    assert_ne!(first[..2], second);
    assert!(matches!(e.attach(a,src,93,FORCE),Err(Error::Duplicate(k)) if k==a));
    assert!(matches!(e.replace(a,b,src,42,FORCE),Err(Error::Duplicate(k)) if k==b));
    let c = Key(99);
    assert!(matches!(
        e.replace(
            a,
            c,
            Source {
                anchor: "wrong",
                ..src
            },
            1,
            FORCE
        ),
        Err(Error::Particle(_, particles::Error::Binding))
    ));
    assert_eq!(sample(&mut e, group(a, 2.)), first);
    assert!(e.replace(a, c, src, 1, FORCE).unwrap());
    assert!(matches!(e.step(a, 10, Step::Hold), Err(Error::Missing(_))));
    assert_eq!(elapsed(&e, c), 0.);
    assert!(sample(&mut e, group(c, 2.)).is_empty());
    assert_eq!(sample(&mut e, group(b, 2.)), second);
    e.remove(c).unwrap();
    assert!(matches!(e.remove(c), Err(Error::Missing(_))));
    assert!(!e.replace(b, Key(100), ordinary(), 1, FORCE).unwrap());
    assert!(e.get(b).is_none() && e.get(Key(100)).is_none());
    let d = add(&mut e, 71, View::Ground);
    assert_eq!(elapsed(&e, d), 3.);
    e.clear();
    assert!(e.get(d).is_none() && e.bank().is_some());
    assert_eq!(e.slot_bytes(), 0);
}

#[test]
fn one_decision_per_frame_and_camera_reads_are_repeatable() {
    let mut e = fixture();
    let k = add(&mut e, 1, View::Inspect);
    let mut g = group(k, 2.);
    e.step(k, 0, advance(1.)).unwrap();
    let initial = sample(&mut e, g);
    assert_eq!(initial.len(), 5);
    for step in [Step::Hold, advance(0.1)] {
        assert!(matches!(e.step(k, 0, step), Err(Error::StaleFrame(_))));
    }
    g.visibility.camera_open = false;
    assert!(sample(&mut e, g).is_empty());
    e.step(k, 1, Step::Hold).unwrap();
    assert!(e.step(k, 1, advance(0.1)).is_err());
    e.step(
        k,
        2,
        Step::Advance {
            seconds: 8.,
            time_scale: 0.,
            forces: FORCE,
        },
    )
    .unwrap();
    assert!(e.step(k, 1, Step::Hold).is_err());
    g.visibility.camera_open = true;
    assert_eq!(sample(&mut e, g), initial);
    let other = Camera::new(
        Mat4::orthographic_rh(-1., 1., -1., 1., 0.1, 10.),
        Projection::Orthographic,
        [320.; 2],
    )
    .unwrap();
    let mut out = [EMPTY; LIMIT];
    assert_eq!(e.collect(&other, LIGHT, &[g], &mut out).unwrap(), 5);
    assert_ne!(out[..5], initial);
    assert_eq!(sample(&mut e, g), initial);
    for step in [
        advance(-1.),
        advance(f64::NAN),
        advance(11.),
        Step::Advance {
            seconds: 1.,
            time_scale: 1.,
            forces: Forces {
                world_rotation: Quat::NAN,
                ..FORCE
            },
        },
    ] {
        assert!(e.step(k, 3, step).is_err());
        assert_eq!(elapsed(&e, k), 1.);
        assert_eq!(sample(&mut e, g), initial);
    }
    g.visibility.camera_open = false;
    e.step(k, 3, advance(0.4)).unwrap();
    assert!(sample(&mut e, g).is_empty());
    g.visibility.camera_open = true;
    assert_eq!(sample(&mut e, g).len(), 7);
    assert_eq!(elapsed(&e, k), 1.4);
}

#[test]
fn item_warmup_and_temporary_snapshot() {
    let mut e = fixture();
    let ground = add(&mut e, 3, View::Ground);
    let icon = add(&mut e, 4, View::Inventory);
    assert_eq!((elapsed(&e, ground), elapsed(&e, icon)), (3., 3.));
    e.step(icon, 12, advance(0.015)).unwrap();
    let texture_input = sample(&mut e, group(icon, 2.));
    assert_eq!(texture_input.len(), LIMIT);
    assert!(matches!(
        e.step(icon, 13, advance(0.1)),
        Err(Error::SnapshotStepped(_))
    ));
    assert_eq!(sample(&mut e, group(icon, 2.)), texture_input);
    e.remove(icon).unwrap();
    assert_eq!(elapsed(&e, ground), 3.);
    for (i, v) in [View::First, View::Third, View::Inspect]
        .into_iter()
        .enumerate()
    {
        let k = add(&mut e, i as u64 + 20, v);
        assert_eq!(elapsed(&e, k), 0.);
        assert!(sample(&mut e, group(k, 2.)).is_empty());
    }
}

#[test]
fn visibility_gates_and_lod_ties_are_explicit() {
    let mut e = fixture();
    let k = add(&mut e, 8, View::Ground);
    let mut g = group(k, 2.);
    let lod = e.get(k).unwrap().lod();
    assert_eq!(lod.eligible(lod.lod0.next_up()).unwrap(), Some(true));
    assert_eq!(lod.eligible(lod.lod0.next_down()).unwrap(), Some(false));
    for tie in [lod.lod0, lod.lod1] {
        assert_eq!(lod.eligible(tie).unwrap(), None)
    }
    assert!(lod.eligible(f32::NAN).is_err());
    let show = g.visibility;
    for hide in [
        Visibility {
            camera_open: false,
            ..show
        },
        Visibility {
            model_active: false,
            ..show
        },
        Visibility { lod: 1, ..show },
        Visibility {
            layer_mask: 1 << 3,
            ..show
        },
    ] {
        g.visibility = hide;
        assert!(sample(&mut e, g).is_empty());
    }
    g.visibility = Visibility {
        layer_mask: 1 << 2,
        ..show
    };
    assert_eq!(sample(&mut e, g).len(), LIMIT);
}

fn ordinary() -> Source<'static> {
    Source {
        id: 99,
        asset_guid: "99999999999999999999999999999999",
        ..source(View::Ground)
    }
}

#[test]
fn no_effect_is_free_and_the_meter_observes_allocations() {
    let mut disabled = Emitters::new(None);
    let mut e = fixture();
    assert!(
        measured(|| {
            std::hint::black_box(vec![4u8; 32]);
        }) > 0
    );
    let empty = measured(|| {
        for i in 0..1000 {
            assert!(
                !disabled
                    .attach(Key(i), source(View::First), i, FORCE)
                    .unwrap()
            );
            assert!(!e.attach(Key(i), ordinary(), i, FORCE).unwrap());
        }
    });
    assert_eq!(empty, 0);
    for owner in [&mut disabled, &mut e] {
        assert_eq!(owner.slot_bytes(), 0);
        assert!(owner.get(Key(1)).is_none());
        assert_eq!(owner.collect(&camera(), LIGHT, &[], &mut []).unwrap(), 0);
    }
    assert!(disabled.bank().is_none());
    assert_eq!(e.bank().unwrap().size(), [1, 1]);
}

#[test]
fn groups_keep_inner_order_and_equal_depth_uses_caller_order() {
    let mut e = fixture();
    let x = add(&mut e, 9, View::Ground);
    let a = group(add(&mut e, 90, View::Ground), 3.);
    let b = group(add(&mut e, 1, View::Ground), 3.);
    let c = group(add(&mut e, 5, View::Ground), 5.);
    e.remove(x).unwrap(); // physical order has changed
    let mut out = [EMPTY; 3 * LIMIT];
    let qa = sample(&mut e, a);
    let qb = sample(&mut e, b);
    let qc = sample(&mut e, c);
    assert_ne!(qa, qb);
    assert_eq!(
        e.collect(&camera(), LIGHT, &[a, c, b], &mut out).unwrap(),
        30
    );
    assert_eq!(
        out.as_slice(),
        [qc.as_slice(), qa.as_slice(), qb.as_slice()].concat()
    );
    assert_eq!(
        e.collect(&camera(), LIGHT, &[b, a, c], &mut out).unwrap(),
        30
    );
    assert_eq!(
        out.as_slice(),
        [qc.as_slice(), qb.as_slice(), qa.as_slice()].concat()
    );
    let tied = [Group { depth: -0., ..b }, Group { depth: 0., ..a }];
    assert_eq!(e.collect(&camera(), LIGHT, &tied, &mut out).unwrap(), 20);
    assert_eq!(&out[..20], [qb.as_slice(), qa.as_slice()].concat());
}

#[test]
fn late_failure_keeps_last_camera_output_and_count() {
    let mut e = fixture();
    let a = group(add(&mut e, 1, View::Ground), 2.);
    let mut b = group(add(&mut e, 2, View::Ground), 5.);
    let mut out = [EMPTY; 2 * LIMIT];
    let cam = camera();
    let previous = e.collect(&cam, LIGHT, &[a], &mut out).unwrap();
    let saved = out;
    assert_eq!(previous, 10);
    assert!(matches!(
        e.collect(&cam, LIGHT, &[b, a], &mut out[..19]),
        Err(Error::Capacity { needed: 20 })
    ));
    assert!(matches!(
        e.collect(&cam, LIGHT, &[b, b], &mut out),
        Err(Error::Duplicate(_))
    ));
    assert!(matches!(
        e.collect(&cam, LIGHT, &[b, group(Key(9), 1.)], &mut out),
        Err(Error::Missing(_))
    ));
    let mut perspective_as_model = Mat4::IDENTITY;
    perspective_as_model.w_axis.w = 0.99;
    for m in [
        Mat4::NAN,
        perspective_as_model,
        Mat4::from_scale(Vec3::splat(1e13)),
    ] {
        let mut bad = a;
        bad.world_from_node = m;
        bad.visibility.camera_open = false;
        assert!(matches!(
            e.collect(&cam, LIGHT, &[b, bad], &mut out),
            Err(Error::InvalidGroup(_))
        ));
    }
    let huge = Group {
        world_from_node: Mat4::from_scale(Vec3::splat(1e9)),
        ..a
    };
    assert!(
        matches!(e.collect(&cam,LIGHT,&[b,huge],&mut out),Err(Error::Geometry{key:Some(k),error:draw::Error::Particle(_)}) if k==a.key)
    );
    assert!(matches!(
        e.collect(
            &cam,
            Light {
                ambient: Vec3::NAN,
                ..LIGHT
            },
            &[b],
            &mut out
        ),
        Err(Error::Geometry {
            key: Some(_),
            error: draw::Error::Light
        })
    ));
    assert!(matches!(
        e.collect(
            &cam,
            Light {
                ambient: Vec3::NAN,
                ..LIGHT
            },
            &[],
            &mut out
        ),
        Err(Error::Geometry {
            key: None,
            error: draw::Error::Light
        })
    ));
    b.depth = f32::NAN;
    assert!(matches!(
        e.collect(&cam, LIGHT, &[a, b], &mut out),
        Err(Error::InvalidGroup(_))
    ));
    assert_eq!(saved, out);
    assert_eq!(e.collect(&cam, LIGHT, &[a], &mut out).unwrap(), previous);
    assert_eq!(saved, out);
    assert_eq!(e.collect(&cam, LIGHT, &[], &mut out).unwrap(), 0);
    assert_eq!(saved, out);
}

#[test]
fn bounded_batches_and_no_allocation_on_steady_frames() {
    let mut e = fixture();
    let cam = camera();
    let mut groups: [Group; MAX_SOURCES] = std::array::from_fn(|i| {
        group(
            add(&mut e, i as u64, View::Ground),
            2. + ((i * 37) % MAX_SOURCES) as f32 / 32.,
        )
    });
    let bytes = e.slot_bytes();
    let slot_bytes = bytes / MAX_SOURCES;
    assert_eq!(bytes, MAX_SOURCES * slot_bytes);
    assert!(bytes <= 192 * 1024);
    let extra = Key(1000);
    assert!(matches!(
        e.attach(extra, source(View::Ground), 100, FORCE),
        Err(Error::TooManySources)
    ));
    assert!(!e.attach(extra, ordinary(), 100, FORCE).unwrap());
    assert!(
        e.replace(groups[0].key, extra, source(View::Ground), 123, FORCE)
            .unwrap()
    );
    groups[0].key = extra;
    let mut dst = vec![EMPTY; MAX_OUTPUT];
    assert!(matches!(
        e.collect(&cam, LIGHT, &[groups[0]; MAX_SOURCES + 1], &mut dst),
        Err(Error::TooManySources)
    ));
    let allocs = measured(|| {
        for frame in 0..64 {
            for g in groups {
                e.step(g.key, frame, advance(1. / 120.)).unwrap();
            }
            assert_eq!(e.collect(&cam, LIGHT, &groups, &mut dst).unwrap(), 640);
            assert!(dst.windows(2).all(|p| p[0][0].clip[3] >= p[1][0].clip[3]));
            assert_eq!(
                e.collect(&cam, LIGHT, &groups[..13], &mut dst).unwrap(),
                130
            );
            assert_eq!(e.collect(&cam, LIGHT, &groups, &mut dst).unwrap(), 640);
        }
    });
    assert_eq!(allocs, 0);
    assert_eq!(e.slot_bytes(), bytes);
    assert_eq!(dst.chunks(draw::MAX_QUADS).count(), 5);
    assert_eq!(
        dst[..130]
            .chunks(draw::MAX_QUADS)
            .map(<[Quad]>::len)
            .collect::<Vec<_>>(),
        [128, 2]
    );
    assert!(dst.iter().all(|q| *q != EMPTY));
    let saved = dst.clone();
    assert!(matches!(
        e.collect(&cam, LIGHT, &groups, &mut dst[..639]),
        Err(Error::Capacity { needed: 640 })
    ));
    assert_eq!(dst, saved);
    println!(
        "GPU063 slot={} slots={bytes} owner={} group={} output={} stable={allocs} frames=64",
        slot_bytes,
        size_of::<Emitters>(),
        size_of::<Group>(),
        size_of::<[Quad; MAX_OUTPUT]>()
    );
}

fn receipt() -> Value {
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/agents/agent-3/gpu061/checks.json");
    let json = fs::read_to_string(file).unwrap().replace("\r\n", "\n");
    assert_eq!(
        sha256(json.as_bytes()),
        "4e9e21bde86b0c09434055b2d10f9c1a4e5ded1ca0035e287a7a14d46dee061e"
    );
    serde_json::from_str(&json).unwrap()
}

fn local_bank(checks: &Value) -> (Value, Emitters) {
    let root = PathBuf::from(std::env::var_os("GPU061_SOURCE").expect("GPU061_SOURCE"));
    let pin = |name: &str| checks["inputs"][name]["sha256"].as_str().unwrap();
    let raw = fs::read(root.join("steam.json")).unwrap();
    assert_eq!(sha256(&raw), pin("steam.json"));
    let bank = ParticleBank::load(Some(Bundle {
        root: &root,
        json_sha256: pin("steam.json"),
        rgba_sha256: pin("steam.rgba"),
    }))
    .unwrap();
    (serde_json::from_slice(&raw).unwrap(), Emitters::new(bank))
}

fn binding(row: &Value, view: View) -> Source<'_> {
    let held = !matches!(view, View::Ground | View::Inventory);
    let model = &row["models"][if held { "equip" } else { "item" }];
    Source {
        id: row["id"].as_u64().unwrap() as u16,
        asset_guid: row["guid"].as_str().unwrap(),
        model_guid: model["guid"].as_str().unwrap(),
        anchor: model["anchor"].as_str().unwrap(),
        view,
        node: if held {
            Node::Equip {
                parent: row["parent"].as_u64().unwrap() as u8,
                node: row["node"].as_u64().unwrap() as u8,
            }
        } else {
            Node::Item(model["node"].as_str().unwrap().parse().unwrap())
        },
    }
}

// Baseline deliberately bypasses the emitter registry, group ordering,
// camera staging and frame guard. Compare every field of every vertex.
fn compare(e: &mut Emitters, direct: &Instance, camera: &Camera, g: Group) -> usize {
    let actual = e.get(g.key).unwrap();
    assert_eq!(
        (actual.alive(), actual.elapsed()),
        (direct.alive(), direct.elapsed())
    );
    let mut live = [Billboard::default(); LIMIT];
    let n = direct
        .collect(g.world_from_node, g.visibility, &mut live)
        .unwrap();
    let mut expected = [EMPTY; LIMIT];
    let count = draw::build(camera, LIGHT, Order::Submitted, &live[..n], &mut expected).unwrap();
    let mut got = [EMPTY; LIMIT];
    for _ in 0..2 {
        assert_eq!(e.collect(camera, LIGHT, &[g], &mut got).unwrap(), count);
        assert_eq!(got, expected);
    }
    assert_eq!(elapsed(e, g.key), direct.elapsed());
    count
}

#[test]
#[ignore = "local CONTENT-063 model lifetimes"]
fn local_all_views() {
    let (doc, mut e) = local_bank(&receipt());
    let icon = Camera::new(
        Mat4::orthographic_rh(-2., 2., -2., 2., 0.01, 16.),
        Projection::Orthographic,
        [128.; 2],
    )
    .unwrap();
    let mut cases = 0;
    let mut vertices = 0;
    for row in doc["models"].as_array().unwrap() {
        for (view, layer) in [
            (View::Ground, 13),
            (View::Inventory, 13),
            (View::First, 11),
            (View::Third, 10),
            (View::Inspect, 13),
        ] {
            let src = binding(row, view);
            let seed = 12345;
            let mut reference = e.bank().unwrap().spawn(src, seed, FORCE).unwrap().unwrap();
            let k = Key(cases + 1);
            let mut g = group(k, 4.);
            g.visibility.layer_mask = 1 << layer;
            assert!(e.attach(k, src, seed, FORCE).unwrap());
            let warm = matches!(view, View::Ground | View::Inventory);
            assert_eq!(elapsed(&e, k), if warm { 5. } else { 0. });
            let camera = if view == View::Inventory {
                icon
            } else {
                camera()
            };
            let initial = compare(&mut e, &reference, &camera, g);
            assert_eq!(initial > 0, warm);
            vertices += 4 * initial;
            let dt = if view == View::Inventory {
                1. / 60.
            } else {
                1.5
            };
            let forces = Forces {
                world_rotation: Quat::from_rotation_x(0.24),
                external_world: Vec3::new(0.03, 0., 0.1),
            };
            reference.advance(dt, 1., forces).unwrap();
            e.step(
                k,
                8,
                Step::Advance {
                    seconds: dt,
                    time_scale: 1.,
                    forces,
                },
            )
            .unwrap();
            let count = compare(&mut e, &reference, &camera, g);
            assert!(count > 0);
            vertices += 4 * count;
            g.visibility.camera_open = false;
            assert_eq!(compare(&mut e, &reference, &camera, g), 0);
            g.visibility.camera_open = true;
            g.visibility.lod = 1;
            assert_eq!(compare(&mut e, &reference, &camera, g), 0);
            let lod = reference.lod();
            assert_eq!(lod.eligible(lod.lod0).unwrap(), None);
            assert_eq!(lod.eligible(lod.lod1).unwrap(), None);
            e.remove(k).unwrap();
            cases += 1;
        }
    }
    assert_eq!(cases, 15);
    println!(
        "GPU063 views={cases} selections={} vertices={vertices} repeat=2",
        cases * 4
    );
}

#[test]
#[ignore = "local CONTENT-063 and GPU-061 signed Use controls"]
fn local_use_and_first_person_replacement() {
    let checks = receipt();
    let (doc, mut e) = local_bank(&checks);
    let row = doc["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == 1931)
        .unwrap();
    let src = binding(row, View::First);
    let mut direct = e.bank().unwrap().spawn(src, 12345, FORCE).unwrap().unwrap();
    let k = Key(100);
    assert!(e.attach(k, src, 12345, FORCE).unwrap());
    // Use the previous task's measured translations and signed axis lengths.
    // The test caller supplies a controlled scale-free rotation and hook pose.
    // This is a transform transport check, not an animation sampler.
    let rotation = Quat::from_rotation_z(0.17);
    let forces = Forces {
        world_rotation: rotation,
        external_world: Vec3::new(0.15, 0., 0.),
    };
    let cam = Camera::new(
        Mat4::perspective_rh(60f32.to_radians(), 3440. / 1440., 0.01, 256.),
        Projection::Perspective,
        [3440., 1440.],
    )
    .unwrap();
    let vector =
        |v: &Value| Vec3::from_array(std::array::from_fn(|i| v[i].as_f64().unwrap() as f32));
    let mut g = group(k, 1.4);
    g.visibility.layer_mask = 2048;
    let mut vertices = 0;
    for tick in [608, 609, 610] {
        let dt = if tick == 608 { 1.5 } else { 1. / 60. };
        e.step(
            k,
            tick,
            Step::Advance {
                seconds: dt,
                time_scale: 1.,
                forces,
            },
        )
        .unwrap();
        direct.advance(dt, 1., forces).unwrap();
        let data = &checks["pose"]["measurements_1931"][tick.to_string()];
        let scale = vector(&data["scale"]);
        assert_eq!((scale.x < 0., scale.z < 0.), (tick == 609, tick == 609));
        let center = vector(&data["center_hook_m"]) + Vec3::new(0.2, 0.12, -1.4);
        for side in [1., -1.] {
            g.world_from_node = Mat4::from_scale(Vec3::new(side, 1., 1.))
                * Mat4::from_scale_rotation_translation(scale, rotation, center);
            let n = compare(&mut e, &direct, &cam, g);
            assert!(n > 0);
            vertices += n * 4;
        }
        if tick < 610 {
            let root = checks["pose"]["x_zero_ticks"][(tick - 608) as usize]
                .as_f64()
                .unwrap();
            assert!(root > tick as f64 && root < (tick + 1) as f64);
            g.world_from_node.x_axis = Vec4::ZERO;
            assert_eq!(compare(&mut e, &direct, &cam, g), 0);
            assert!(e.get(k).unwrap().alive() > 0);
        }
    }
    assert!(e.replace(k, Key(101), src, 12345, FORCE).unwrap());
    assert_eq!(elapsed(&e, Key(101)), 0.);
    assert!(matches!(
        e.collect(&cam, LIGHT, &[g], &mut [EMPTY; LIMIT]),
        Err(Error::Missing(_))
    ));
    println!("GPU063 Use ticks=3 sides=2 zero=2 vertices={vertices} reset=1");
}
