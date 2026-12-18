use super::*;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    mem::size_of,
    path::{Path, PathBuf},
};

const JSON_PIN: &str = "e85a14b25e8e75913cade300d2d8c24e43fcc71c2f0e56cc1131c1d1161fd48d";
const RGBA_PIN: &str = "671a399da31e15c34dd16be08e02eec0d0099703116a76cf9a5dfea5979e575b";
const ALL: Visibility = Visibility {
    model_active: true,
    camera_open: true,
    layer_mask: u32::MAX,
    lod: 0,
};
fn raw(path: &Path, hash: &str) -> Value {
    let b = fs::read(path).unwrap();
    assert_eq!(sha256(&b), hash);
    serde_json::from_slice(&b).unwrap()
}
fn local() -> (PathBuf, ParticleBank) {
    let root = PathBuf::from(std::env::var_os("GPU061_SOURCE").expect("GPU061_SOURCE"));
    let bank = ParticleBank::load(Some(Bundle {
        root: &root,
        json_sha256: JSON_PIN,
        rgba_sha256: RGBA_PIN,
    }))
    .unwrap()
    .unwrap();
    (root, bank)
}
fn source(row: &Value, view: View) -> Source<'_> {
    let held = matches!(view, View::First | View::Third | View::Inspect);
    let m = &row["models"][if held { "equip" } else { "item" }];
    Source {
        id: row["id"].as_u64().unwrap() as u16,
        asset_guid: row["guid"].as_str().unwrap(),
        model_guid: m["guid"].as_str().unwrap(),
        anchor: m["anchor"].as_str().unwrap(),
        view,
        node: if held {
            Node::Equip {
                parent: row["parent"].as_u64().unwrap() as u8,
                node: row["node"].as_u64().unwrap() as u8,
            }
        } else {
            Node::Item(m["node"].as_str().unwrap().parse().unwrap())
        },
    }
}
fn view(s: &Value) -> View {
    match s.as_str().unwrap() {
        "ground" => View::Ground,
        "inventory" => View::Inventory,
        "first" => View::First,
        "third" => View::Third,
        "inspect" => View::Inspect,
        _ => panic!(),
    }
}
fn start(bank: &ParticleBank, src: Source<'_>) -> Instance {
    bank.spawn(src, 12345, Forces::default()).unwrap().unwrap()
}
fn number(s: &Value) -> f64 {
    s.as_f64().unwrap()
}

#[test]
#[ignore = "local CONTENT-063 steam and samples"]
fn local_controls() {
    let (root, bank) = local();
    let doc = raw(&root.join("steam.json"), JSON_PIN);
    let sample = raw(
        &root.join("samples.json"),
        "9e7e47c22bc1b1072ce9fc900d35349821ab9d9cb6f391ca3cc79971616bbdb0",
    );
    assert_eq!(doc["models"][0]["id"], 1931);
    assert_eq!(bank.size(), [8, 8]);
    assert_eq!(
        bank.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255)
            .count(),
        42
    );
    let active = start(&bank, source(&doc["models"][0], View::First));
    let rules = &active.rules;
    let cases = sample["particle"].as_array().unwrap();
    assert_eq!(cases.len(), 38);
    let mut peak = 0f64;
    let mut verify = |a: f64, b: f64| {
        let delta = (a - b).abs();
        assert!(delta < 2e-7, "{a} vs {b}");
        peak = peak.max(delta);
    };
    for c in cases {
        let lifetime = number(&c["lifetime_s"]);
        let age = number(&c["age_s"]);
        let (size, a) = rules.appearance(age / lifetime);
        verify(size.into(), number(&c["size_m"]));
        verify(a.into(), number(&c["alpha"]));
        for (i, &up) in rules.acceleration.iter().enumerate() {
            let mut p = Particle {
                lifetime,
                up,
                ..Particle::default()
            };
            assert_eq!(p.alive(age), c["alive"]);
            p.integrate(age, Forces::default(), rules);
            verify(p.position.y, number(&c["zero_wind_rise_m"][i]));
            verify(p.velocity.y, number(&c["zero_wind_speed"][i]));
        }
    }
    let rows = sample["visibility"].as_array().unwrap();
    assert_eq!(rows.len(), 150);
    for v in rows {
        let s = start(&bank, source(&doc["models"][0], view(&v[0])));
        let h = (number(&v[3]) * number(&v[5])) as f32;
        assert_eq!(h, number(&v[4]) as f32);
        assert_eq!(s.lod().eligible(h).unwrap(), v[6].as_bool());
    }

    // Compare identical endpoints after each simulated second on the real
    // profile, including a full scaled pause and two complete loops.
    for view in [View::Ground, View::First] {
        let src = source(&doc["models"][0], view);
        for hz in [30, 60, 144] {
            let mut reference = start(&bank, src);
            let mut frames = start(&bank, src);
            for second in 0..14 {
                let scale = match second {
                    2 => 0.,
                    3 => 0.5,
                    _ => 1.,
                };
                reference.advance(1., scale, Forces::default()).unwrap();
                for _ in 0..hz {
                    frames
                        .advance(1. / f64::from(hz), scale, Forces::default())
                        .unwrap()
                }
                equal(&reference, &frames);
                let mut a = [Billboard::default(); LIMIT];
                let mut b = a;
                let n = reference.collect(Mat4::IDENTITY, ALL, &mut a).unwrap();
                assert_eq!(frames.collect(Mat4::IDENTITY, ALL, &mut b).unwrap(), n);
                assert_eq!(a, b);
            }
        }
    }
    println!(
        "GPU061 bank={} instance={} output={} samples={} peak={peak:e} lod={}",
        bank.retained_bytes(),
        size_of::<Instance>(),
        size_of::<[Billboard; LIMIT]>(),
        cases.len(),
        rows.len()
    );
}

// Independent local fixture from the existing, authenticated held index.
// Evaluate just the two upstream TRS tracks by De Casteljau. No held
// geometry, clip cache or animation sampler is linked into this module.
fn channel<const N: usize>(clip: &Value, c: &Value, tick: f64) -> [f32; N] {
    let phase = tick * 0.5;
    let j = phase as usize;
    let k = c["keys"].as_array().unwrap();
    let t = &clip["times_s"][c["grid"].as_u64().unwrap() as usize];
    std::array::from_fn(|i| {
        let key = |a: usize, b: usize| f64::from(number(&k[a][b][i]) as f32);
        let x = key(j, 0);
        let u = phase.fract();
        if u == 0. {
            return x as f32;
        }
        let third = (number(&t[j + 1]) - number(&t[j])) / 3.;
        let y = key(j + 1, 0);
        let mix = |a: f64, b: f64| a + (b - a) * u;
        let p = x + key(j, 2) * third;
        let q = y - key(j + 1, 1) * third;
        let mid = mix(p, q);
        mix(mix(mix(x, p), mid), mix(mid, mix(q, y))) as f32
    })
}
fn pose(clip: &Value, track: usize, tick: f64) -> (Mat4, Vec3) {
    let curve = |index: usize| {
        let t = &clip["tracks"][index];
        let s = Vec3::from_array(channel(clip, &t["s"], tick));
        let q = Quat::from_array(channel(clip, &t["r"], tick)).normalize();
        (
            Mat4::from_scale_rotation_translation(
                s,
                q,
                Vec3::from_array(channel(clip, &t["t"], tick)),
            ),
            s,
        )
    };
    let (parent, scale) = curve(track);
    (curve(0).0 * parent, scale)
}
fn vector(v: &Value) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|i| number(&v[i]) as f32))
}
fn from_index(dir: &Path, info: &Value, file: &str) -> Value {
    assert_eq!(info["file"], file);
    raw(&dir.join(file), info["sha256"].as_str().unwrap())
}
#[test]
#[ignore = "local CONTENT-063 and the linked GPU061_HELD index"]
fn local_motion() {
    let (root, bank) = local();
    let doc = raw(&root.join("steam.json"), JSON_PIN);
    let sample = raw(
        &root.join("samples.json"),
        "9e7e47c22bc1b1072ce9fc900d35349821ab9d9cb6f391ca3cc79971616bbdb0",
    );
    let cov = raw(
        &root.join("coverage.json"),
        "bd7203f19599ca7b47f0cae6ebe8f2a8eceb5844ae698c5a8192135cbbaea546",
    );
    let folder = PathBuf::from(std::env::var_os("GPU061_HELD").expect("GPU061_HELD"));
    let held = raw(
        &folder.join("held.json"),
        cov["inputs"]["held"].as_str().unwrap(),
    );
    let mut count = 0;
    let mut peak = 0f32;
    let mut scale_error = 0f32;
    let mut root_error = 0f64;
    let mut crossings = 0;
    let mut out = [Billboard::default(); LIMIT];
    for row in doc["models"].as_array().unwrap() {
        let mut instance = start(&bank, source(row, View::First));
        instance.advance(1.5, 1., Forces::default()).unwrap();
        assert_eq!(instance.alive(), 1);
        // Place one probe at the local origin to expose any double offset.
        instance.particles[0].position = DVec3::ZERO;
        let h = held["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["id"] == row["id"])
            .unwrap();
        let m = &row["models"]["equip"];
        assert_eq!(h["guid"], row["guid"]);
        assert_eq!(h["model"], m["guid"]);
        let name = h["model"].as_str().unwrap();
        let info = &held["models"][name];
        assert_eq!(info["path_id"], m["root"]);
        let model = from_index(&folder, info, &format!("models/{name}.json"));
        let nodes = &model["nodes"];
        let effect = &nodes[row["node"].as_u64().unwrap() as usize];
        let parent = &nodes[row["parent"].as_u64().unwrap() as usize];
        assert_eq!(effect["particle_anchor"], true);
        assert_eq!(effect["parent"], row["parent"]);
        assert_eq!(parent["parent"], 0);
        assert_eq!(
            m["anchor"],
            format!(
                "{}/{}/{}",
                nodes[0]["name"].as_str().unwrap(),
                parent["name"].as_str().unwrap(),
                effect["name"].as_str().unwrap()
            )
        );
        assert_eq!(vector(&effect["t"]), vector(&m["offset_native"]));
        assert_eq!(effect["r"], json!([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(vector(&effect["s"]), Vec3::ONE);
        let local = Mat4::from_translation(vector(&effect["t"]));
        for action in row["actions"].as_array().unwrap() {
            let slot = h["actions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["name"] == action["action"])
                .unwrap();
            let track = action["parent_binding"].as_u64().unwrap() as usize;
            assert_eq!(slot["bindings"][track], row["parent"]);
            assert_eq!(slot["bindings"][0], 0);
            assert_eq!(slot["clip"], action["clip"]);
            let name = slot["clip"].as_str().unwrap();
            let clip = from_index(&folder, &held["clips"][name], &format!("clips/{name}.json"));
            let at = |t| pose(&clip, track, t);
            for c in sample["motion"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["id"] == row["id"] && c["action"] == action["action"])
            {
                let (p, s) = at(number(&c["tick"]));
                scale_error = scale_error.max((s - vector(&c["parent_scale"])).abs().max_element());
                assert_eq!(instance.collect(p * local, ALL, &mut out).unwrap(), 1);
                let error = (out[0].center_world - vector(&c["native_position_in_left_hook"]))
                    .abs()
                    .max_element();
                peak = peak.max(error);
                count += 1;
            }
            if action["action"] != "Use" {
                continue;
            }
            for t in [600., 608., 609., 610.] {
                let (p, s) = at(t);
                assert_eq!(s.x < 0., t == 609.);
                assert_eq!(s.z < 0., t == 609.);
                assert!(s.y > 0.);
                assert_eq!(instance.collect(p * local, ALL, &mut out).unwrap(), 1);
                assert!(out[0].size.is_finite() && out[0].center_world.is_finite());
                if row["id"] == 1931 {
                    println!(
                        "GPU061 tick={t} scale={s:?} center={:?}",
                        out[0].center_world
                    )
                }
            }
            for (i, t) in sample["bone_x_zero_ticks"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                let mut lo = 608. + i as f64;
                let mut hi = lo + 1.;
                for _ in 0..48 {
                    let mid = (lo + hi) * 0.5;
                    if (at(mid).1.x > 0.) == (i == 0) {
                        lo = mid
                    } else {
                        hi = mid
                    }
                }
                let zero = (lo + hi) * 0.5;
                root_error = root_error.max((zero - number(t)).abs());
                let (p, s) = at(zero);
                assert!(s.x.abs() < 1e-10);
                let mut singular = p * local;
                singular.x_axis = glam::Vec4::ZERO;
                assert_eq!(instance.collect(singular, ALL, &mut out).unwrap(), 0);
                assert_eq!(instance.alive(), 1);
                for sign in [-1., 1.] {
                    let (p, s) = at(zero + sign * 1e-3);
                    assert_eq!(s.x > 0., (i == 0) == (sign < 0.));
                    assert_eq!(instance.collect(p * local, ALL, &mut out).unwrap(), 1);
                    assert!(out[0].center_world.is_finite() && out[0].size.min_element() > 0.);
                }
                crossings += 1;
            }
        }
    }
    println!(
        "GPU061 motion={count} peak_m={peak:e} scale_error={scale_error:e} crossings={crossings} root_ticks={root_error:e}"
    );
    assert_eq!((count, crossings), (60, 6));
    assert!(peak < 2e-6 && scale_error < 1e-7 && root_error < 1e-6);
}

// Adapter for the archived scenarios, not a second view or inventory policy.
#[test]
#[ignore = "local CONTENT-063 model and camera states"]
fn local_states() {
    let (root, bank) = local();
    let doc = raw(&root.join("steam.json"), JSON_PIN);
    let cov = raw(
        &root.join("coverage.json"),
        "bd7203f19599ca7b47f0cae6ebe8f2a8eceb5844ae698c5a8192135cbbaea546",
    );
    let states = raw(
        &root.join("states.json"),
        "17a3449e5e5fb82a48d604da0f60039d84b8ab1a21ccae4fcadf6a7c6503589d",
    );
    let items = cov["items"].as_object().unwrap();
    let mut matched = 0;
    for (key, item) in items {
        let id = key.parse().unwrap();
        let asset_guid = item["guid"].as_str().unwrap();
        let role = &item["roles"]["item"];
        let anchor = role["particles"][0].as_str().unwrap_or_default();
        let node = doc["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .map_or(Node::Item(0), |row| source(row, View::Ground).node);
        let src = Source {
            id,
            asset_guid,
            view: View::Ground,
            node,
            anchor,
            model_guid: role["prefab_guid"].as_str().unwrap(),
        };
        let found = bank.spawn(src, 0, Forces::default()).unwrap().is_some();
        assert_eq!(found, item["steam"]);
        matched += usize::from(found);
    }
    assert_eq!((items.len(), matched), (171, 3));
    let rows = states["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 357);
    let mut positive = 0;
    for c in rows {
        let id = &c["id"];
        let v = view(&c["view"]);
        let p = &c["params"];
        let flag = |name: &str, d| p[name].as_bool().unwrap_or(d);
        let found = doc["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == *id);
        let active = found.is_some_and(|row| {
            let model = &items[&id.to_string()]["roles"][match v {
                View::Ground | View::Inventory => "item",
                _ => "hand",
            }];
            let src = Source {
                model_guid: model["prefab_guid"].as_str().unwrap(),
                anchor: model["particles"][0].as_str().unwrap(),
                ..source(row, v)
            };
            let s = start(&bank, src);
            let attached = flag("has_instance", true)
                && (!flag("finished", false) || flag("replacement", false));
            let shown = match v {
                View::First => {
                    flag("alive", true) && flag("first", false) && !flag("cutscene", false)
                }
                View::Third => flag("alive", true) && !flag("first", false),
                _ => true,
            };
            let mask = match v {
                View::First => 2048,
                View::Third => 1024,
                View::Inspect => 9728,
                _ => 8192,
            };
            s.eligible(Visibility {
                model_active: attached && shown,
                camera_open: v != View::Inspect || flag("panel", true),
                layer_mask: if flag("mask", true) { mask } else { 0 },
                lod: p["lod"].as_u64().unwrap_or_default() as u8,
            })
        });
        assert_eq!(active, c["expected"], "{c}");
        positive += usize::from(active);
    }
    println!(
        "GPU061 sources={matched}/{} states={} positive={positive}",
        items.len(),
        rows.len()
    );
}

#[test]
#[ignore = "timing probe on one local source, no GPU"]
fn local_cost() {
    use std::{hint::black_box, time::Instant};
    let (root, bank) = local();
    let doc = raw(&root.join("steam.json"), JSON_PIN);
    let src = source(&doc["models"][0], View::First);
    let mut out = [Billboard::default(); LIMIT];
    for draw in [false, true] {
        let mut ns = [0u128; 9];
        let mut total = 0usize;
        const N: usize = 120_000;
        for elapsed in &mut ns {
            let mut s = start(&bank, src);
            s.advance(5., 1., Forces::default()).unwrap();
            let start = Instant::now();
            let mut count = 0;
            for _ in 0..N {
                s.advance(black_box(1. / 60.), 1., black_box(Forces::default()))
                    .unwrap();
                count += black_box(s.alive());
                if draw {
                    let n = s.collect(black_box(Mat4::IDENTITY), ALL, &mut out).unwrap();
                    black_box(&out[..n]);
                }
                black_box(&s);
            }
            *elapsed = start.elapsed().as_nanos();
            assert!(count > 0);
            total += count;
        }
        ns.sort_unstable();
        println!(
            "GPU061 collect={draw} frames={N} mean_live={:.3} median_ns={:.2} min_ns={:.2} max_ns={:.2}",
            total as f64 / (N * ns.len()) as f64,
            ns[4] as f64 / N as f64,
            ns[0] as f64 / N as f64,
            ns[8] as f64 / N as f64
        );
    }
}

// Small authored source with different IDs, anchors, optics and timing.
const ASSET: &str = "1234567890abcdef1234567890abcdef";
const HELD: &str = "22222222222222222222222222222222";
const ITEM: &str = "33333333333333333333333333333333";
fn synthetic(view: View) -> Source<'static> {
    let held = !matches!(view, View::Ground | View::Inventory);
    Source {
        id: 7,
        asset_guid: ASSET,
        view,
        model_guid: if held { HELD } else { ITEM },
        anchor: if held {
            "Attached/Root/Puff"
        } else {
            "Loose/Puff"
        },
        node: if held {
            Node::Equip { parent: 1, node: 2 }
        } else {
            Node::Item(2)
        },
    }
}
fn document() -> Value {
    let tex = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    let mat = "dddddddddddddddddddddddddddddddd";
    let model = |view| {
        let src = synthetic(view);
        json!({"guid":src.model_guid,"root":"1","anchor":src.anchor,"path":if view==View::Ground{"demo/Loose.prefab"}else{"demo/Attached.prefab"},
           "node":"2","offset_native":[0,0,0.5],"lod0":0.3,"prewarm":view==View::Ground,"moveWithTransform":0,
           "max_particles":10,"particle":"3","renderer":"4","lod1":0.1,"reference_native":[0,0,0],"group_size":1})
    };
    json!({"schema":1,"units":"native metres seconds radians xyzw. angles below are source billboard angles",
      "models":[{"id":7,"guid":ASSET,"models":{"item":model(View::Ground),"equip":model(View::First)},
        "parent":1,"node":2,"material":mat,"texture":tex,"audio":null,"audio_use":"","warmth":0,
        "dat":"","dat_sha256":"","actions":[],"instance":"test","reward":0,"hook":""}],
      "visibility":{"ground":{"model":"item","layer":2},"inventory":{"model":"item","layer":2,"snapshot":true},
        "first":{"model":"equip","layer":3},"third":{"model":"equip","layer":4},
        "inspect":{"model":"equip","layer":5},"require_lod":0},
      "simulation":{"space":"local","scaling":"hierarchy","culling":"automatic","length":4,"speed":1,
        "loop":true,"play_on_awake":true,"delay":0,"auto_seed":true,"limit":10,"duration":[2,2],"per_second":[2,2],
        "initial_speed":0,"initial_size":0.4,"gravity":0,"angle":[0.5,0.5],"angular_speed":[-0.25,-0.25],
        "shape":"circle","radius":0.25,"thickness":1,"arc_deg":360,"random_arc":true,"force_world_y":[2,2],
        "force_randomize_per_frame":false,"external_multiplier":0.5,"external_mask":4294967295u32,
        "size_time_value_in_out":[[0,0,0,0],[0.5,1,0,0],[1,0,0,0]],"rgb":[1,0.5,0.25],
        "alpha_time_u16_value":[[0,0],[16384,1],[32768,0.5],[49152,0],[65535,0]]},
      "render":{"material_id":"5","material":mat,"shader":"Particles/Standard Surface","queue":3000,"lighting":1,
        "z_write":0,"blend":[5,10],"soft_particles":0,"distortion":0,"mode":"view_billboard","allow_roll":true,
        "flip_x":0.5,"min_size":0,"max_size":0.5,
        "texture":{"path_id":"6","asset":"demo/texture.png","guid":tex,"sha256":sha256(b"source"),"format":4,"color_space":1,
        "filter":0,"aniso":16,"wrap":[1,1],"mip_bias":0,
        "mips":[{"width":2,"height":1,"sha256":sha256(&[9;8]),"bytes":8,"offset":0}],
        "file":"steam.rgba","layout":"RGBA8 top to bottom","uv_scale":[1,1],"uv_offset":[0,0]}}})
}
fn write(dir: &Path, doc: &Value) -> String {
    let bytes = serde_json::to_vec(doc).unwrap();
    fs::write(dir.join("steam.json"), &bytes).unwrap();
    fs::write(dir.join("steam.rgba"), [9; 8]).unwrap();
    sha256(&bytes)
}
fn load(dir: &Path, pin: &str) -> Result<ParticleBank> {
    ParticleBank::load(Some(Bundle {
        root: dir,
        json_sha256: pin,
        rgba_sha256: &sha256(&[9; 8]),
    }))
    .map(Option::unwrap)
}
fn fixture() -> ParticleBank {
    let d = tempfile::tempdir().unwrap();
    load(d.path(), &write(d.path(), &document())).unwrap()
}
fn equal(a: &Instance, b: &Instance) {
    assert_eq!((a.rng.0, a.next, a.alive()), (b.rng.0, b.next, b.alive()));
    assert!((a.elapsed() - b.elapsed()).abs() < 1e-12);
    for (p, q) in a.particles[..a.count].iter().zip(&b.particles) {
        assert_eq!(
            (p.birth, p.angle, p.lifetime, p.flip, p.spin, p.up),
            (q.birth, q.angle, q.lifetime, q.flip, q.spin, q.up)
        );
        assert!(
            p.position.abs_diff_eq(q.position, 1e-11) && p.velocity.abs_diff_eq(q.velocity, 1e-11)
        );
    }
}

#[test]
fn no_profile_missing_source_and_mismatched_identity() {
    assert!(ParticleBank::load(None).unwrap().is_none());
    let bank = fixture();
    let src = synthetic(View::First);
    let spawn = |s| bank.spawn(s, 0, Forces::default());
    assert!(
        spawn(Source {
            id: 8,
            asset_guid: ITEM,
            ..src
        })
        .unwrap()
        .is_none()
    );
    for bad in [
        Source { id: 8, ..src },
        Source {
            model_guid: ITEM,
            ..src
        },
        Source {
            view: View::Ground,
            ..src
        },
        Source {
            node: Node::Equip { parent: 0, node: 2 },
            ..src
        },
        Source {
            asset_guid: HELD,
            ..src
        },
        Source {
            anchor: "Attached/Sibling/Puff",
            ..src
        },
    ] {
        assert!(matches!(spawn(bad), Err(Error::Binding)));
    }
    let reinstalled = fixture();
    assert_eq!(bank.retained_bytes(), reinstalled.retained_bytes());
    assert_eq!(bank.rgba(), reinstalled.rgba());
    equal(
        &start(&bank, synthetic(View::Ground)),
        &start(&reinstalled, synthetic(View::Ground)),
    );
}

#[test]
fn clocks_prewarm_pause_and_reset() {
    let bank = fixture();
    let idle = Forces::default();
    let warm = start(&bank, synthetic(View::Ground));
    assert_eq!((warm.alive(), warm.elapsed()), (4, 4.));
    equal(&warm, &start(&bank, synthetic(View::Inventory)));
    let mut held = start(&bank, synthetic(View::First));
    assert_eq!((held.alive(), held.elapsed()), (0, 0.));
    held.advance(4., 1., idle).unwrap();
    equal(&warm, &held);
    for hz in [30, 60, 144] {
        let mut s = start(&bank, synthetic(View::Third));
        for _ in 0..8 * hz {
            s.advance(1. / f64::from(hz), 0.5, idle).unwrap()
        }
        equal(&s, &warm);
        s.advance(100., 0., idle).unwrap();
        equal(&s, &warm);
    }
    held.advance(0.5, 1., idle).unwrap();
    assert_eq!(held.alive(), 4);
    assert_eq!(held.particles[0].birth, 3.);
    assert_eq!(start(&bank, synthetic(View::First)).alive(), 0);
}

#[test]
fn analytic_motion_force_rotation_flip_and_alpha() {
    let bank = fixture();
    let src = synthetic(View::Inspect);
    let mut s = start(&bank, src);
    let mut out = [Billboard::default(); LIMIT];
    let rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let f = Forces {
        world_rotation: rotation,
        external_world: Vec3::Z * 4.,
    };
    s.advance(0.5, 1., f).unwrap();
    let origin = s.particles[0].position;
    assert!(origin.length() <= 0.25 && origin.z == 0.);
    assert_eq!(s.collect(Mat4::IDENTITY, ALL, &mut out).unwrap(), 0);
    s.advance(0.5, 1., f).unwrap();
    let offset = s.particles[0].position - origin;
    assert!(offset.abs_diff_eq(DVec3::new(0.25, 0., 0.25), 1e-7));
    assert_eq!(s.collect(Mat4::IDENTITY, ALL, &mut out).unwrap(), 1);
    assert_eq!(out[0].size, Vec2::splat(0.2));
    assert_eq!(out[0].roll_rad, 0.375);
    assert_eq!(out[0].rgba, [1., 0.5, 0.25, 16383.75 / 16384.]);
    let first = out[0];
    s.advance(0.5, 1., Forces::default()).unwrap();
    assert!(
        s.particles[0]
            .position
            .abs_diff_eq(origin + DVec3::new(0.75, 0.25, 0.75), 2e-7)
    );
    assert_eq!(s.collect(Mat4::IDENTITY, ALL, &mut out).unwrap(), 2);
    assert_eq!(out[0].size, Vec2::splat(0.4));
    assert_eq!(first.flip_x, out[0].flip_x);
    s.advance(0.6, 1., f).unwrap();
    assert_eq!(s.alive(), 4);
    assert_eq!(s.collect(Mat4::IDENTITY, ALL, &mut out).unwrap(), 3);
    let mut flips = [false; 2];
    for seed in 0..64 {
        let mut p = bank.spawn(src, seed, f).unwrap().unwrap();
        p.advance(1., 1., f).unwrap();
        flips[usize::from(p.particles[0].flip)] = true;
    }
    assert_eq!(flips, [true, true]);
}

#[test]
fn direct_signed_pose_camera_gate_and_no_double_offset() {
    let bank = fixture();
    let mut s = start(&bank, synthetic(View::Inspect));
    s.advance(1., 1., Forces::default()).unwrap();
    let mut out = [Billboard::default(); LIMIT];
    let world = Mat4::from_translation(Vec3::new(4., 5., 6.));
    let local = s.particles[0].position.as_vec3();
    for x in [1., 0.5, 0., -0.01, -1., 1.] {
        let scale = Vec3::new(x, 2., x);
        let m = world * Mat4::from_scale(scale) * Mat4::from_translation(Vec3::Z * 0.5);
        let n = s.collect(m, ALL, &mut out).unwrap();
        if x == 0. {
            assert_eq!(n, 0);
            continue;
        }
        assert_eq!(n, 1);
        assert!(out[0].center_world.abs_diff_eq(
            Vec3::new(4., 5., 6.) + (local + Vec3::Z * 0.5) * scale,
            1e-6
        ));
        assert_eq!(out[0].size, Vec2::new(0.2 * x.abs(), 0.4));
    }
    let before = out[0];
    for v in [
        Visibility {
            camera_open: false,
            ..ALL
        },
        Visibility { lod: 1, ..ALL },
        Visibility {
            layer_mask: 8,
            ..ALL
        },
        Visibility {
            model_active: false,
            ..ALL
        },
    ] {
        assert_eq!(s.collect(world, v, &mut out).unwrap(), 0);
    }
    assert_eq!(
        s.collect(
            world * Mat4::from_scale(Vec3::new(1., 2., 1.)) * Mat4::from_translation(Vec3::Z * 0.5),
            ALL,
            &mut out
        )
        .unwrap(),
        1
    );
    assert_eq!(out[0], before);
    assert_eq!(s.elapsed(), 1.);
    assert!(s.lod().eligible(f32::NAN).is_err());
    assert_eq!(s.lod().eligible(0.3).unwrap(), None);
    assert_eq!(s.lod().eligible(0.3f32.next_up()).unwrap(), Some(true));
}

#[test]
fn invalid_updates_leave_state_and_output_intact() {
    let bank = fixture();
    let mut s = start(&bank, synthetic(View::Ground));
    let ok = Forces::default();
    for (dt, scale, f) in [
        (f64::NAN, 1., ok),
        (1., -1., ok),
        (f64::MAX, 2., ok),
        (1., f64::INFINITY, ok),
        (10.01, 1., ok),
        (-1., 1., ok),
        (
            1.,
            1.,
            Forces {
                external_world: Vec3::NAN,
                ..ok
            },
        ),
        (
            1.,
            1.,
            Forces {
                world_rotation: Quat::from_xyzw(0., 0., 0., 0.),
                ..ok
            },
        ),
    ] {
        assert!(s.advance(dt, scale, f).is_err());
    }
    equal(&s, &start(&bank, synthetic(View::Ground)));
    let mut out = [Billboard::default(); LIMIT];
    for m in [
        Mat4::NAN,
        Mat4::ZERO,
        Mat4::from_translation(Vec3::splat(1e20)),
    ] {
        assert!(s.collect(m, ALL, &mut out).is_err());
    }
    assert_eq!(out, [Billboard::default(); LIMIT]);
    let mut rules = s.rules;
    rules.rate = [10.; 2];
    rules.lifetime = [10.; 2];
    let mut full = Instance::new(rules, s.lod(), 0, false, 1, ok).unwrap();
    full.advance(10., 1., ok).unwrap();
    assert_eq!(full.alive(), LIMIT);
    full.advance(0.1, 1., ok).unwrap();
    assert_eq!(full.alive(), LIMIT);
    assert_eq!(full.particles[0].birth, 0.2);
}

#[test]
fn reject_tampering_and_bad_profiles() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut doc = document();
    let pin = write(dir, &doc);
    let bank = load(dir, &pin).unwrap();
    assert!(matches!(load(dir, &"0".repeat(64)), Err(Error::Digest)));
    fs::write(dir.join("steam.rgba"), [8; 8]).unwrap();
    assert!(matches!(load(dir, &pin), Err(Error::Digest)));
    fs::write(dir.join("steam.rgba"), [9; 9]).unwrap();
    assert!(matches!(load(dir, &pin), Err(Error::Limit)));
    fs::write(dir.join("steam.rgba"), [9; 7]).unwrap();
    assert!(matches!(load(dir, &pin), Err(Error::Limit)));
    fs::File::create(dir.join("steam.json"))
        .unwrap()
        .set_len(131073)
        .unwrap();
    assert!(matches!(load(dir, &pin), Err(Error::Limit)));
    let changes = [
        ("/schema", json!(2)),
        ("/simulation/limit", json!(11)),
        ("/simulation/space", json!("world")),
        ("/simulation/duration/0", json!(0)),
        ("/simulation/per_second/1", json!(20)),
        ("/simulation/size_time_value_in_out/1/0", json!(1)),
        ("/simulation/alpha_time_u16_value/2/0", json!(16384)),
        ("/simulation/external_mask", json!(0)),
        ("/simulation/force_randomize_per_frame", json!(true)),
        ("/simulation/shape", json!("line")),
        ("/models/0/node", json!(1)),
        ("/models/0/models/item/anchor", json!("Loose/../Puff")),
        ("/models/0/models/equip/guid", json!(ITEM)),
        ("/models/0/models/item/max_particles", json!(9)),
        ("/visibility/first/layer", json!(32)),
        ("/visibility/ground/model", json!("equip")),
        ("/render/texture/file", json!("../steam.rgba")),
        ("/render/texture/mips/0/width", json!(usize::MAX)),
        ("/render/texture/mips/0/offset", json!(4)),
        ("/render/texture/mips/0/sha256", json!(sha256(b"bad"))),
        ("/render/texture/color_space", json!(0)),
        ("/render/flip_x", json!(1.1)),
        ("/render/blend/1", json!(1)),
        ("/render/texture/filter", json!(1)),
        ("/render/z_write", json!(1)),
    ];
    for (path, bad) in changes {
        let old = std::mem::replace(doc.pointer_mut(path).unwrap(), bad);
        assert!(load(dir, &write(dir, &doc)).is_err(), "accepted {path}");
        *doc.pointer_mut(path).unwrap() = old;
    }
    let row = doc["models"][0].clone();
    for n in [0, 2, 65] {
        doc["models"] = json!(vec![row.clone(); n]);
        assert!(load(dir, &write(dir, &doc)).is_err());
    }
    assert_eq!(bank.rgba(), &[9; 8]);
}
