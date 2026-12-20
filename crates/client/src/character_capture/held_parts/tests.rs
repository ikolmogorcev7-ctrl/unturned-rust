use super::*;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufReader, Read},
};

#[path = "cache/tests.rs"]
mod cache_tests;
#[path = "install/tests.rs"]
mod install_tests;

const LOCAL_HELD_HASH: &str = "0e89c15afd6dad4a0705036fa4970374ff2cf873aea2249e8b802663cb3aa60f";
const MODEL: &str = "11111111111111111111111111111111";
const SHAPE: &str = "22222222222222222222222222222222";
const SURFACE: &str = "33333333333333333333333333333333";
const IMAGE: &str = "44444444444444444444444444444444";
const CLIP: &str = "-9007199254740993";
const LEFT: &str = "Skeleton/Spine/Left_Shoulder/Left_Arm/Left_Hand/Left_Hook";
struct Fixture {
    index: Value,
    model: Value,
    mesh: Value,
    clip: Value,
}
fn channel(values: Value) -> Value {
    json!({"grid":0,"keys":values})
}

fn fixture() -> Fixture {
    let source = "a".repeat(64);
    let id = 77;
    let item = json!({"id":id,"guid":"5".repeat(32),"type":"Synthetic","kind":"Equipable",
        "model":MODEL,"hook":"LeftHook","instance_name":"Toy","inertia":false,
        "animation_source":"6".repeat(32),"animation_path_id":"-121",
        "actions":[{"slot":0,"name":"Use","enabled":true,"duration_ticks":4,"clip":CLIP,"bindings":[0]}]});
    let index = json!({"schema":1,"tick_rate":60,"catalog_sha256":source,"items":[item],
        "models":{},"textures":{},"meshes":{},"clips":{},
        "materials":{(SURFACE):{"texture":IMAGE,"color":[1.,0.5,0.,1.],"scale":[1,1],"offset":[0,0],"mode":0,"cutoff":0.5,"shader":"test","source_sha256":source}}});
    let mesh = json!({"vertices":[[1,0,0],[0,1,0],[0,0,-1]],"indices":[0,2,1],"uv":[[0,0],[1,0],[0,1]],"colors_unorm8":[[1,2,3,4],[1,1,1,1],[9,9,9,9]]});
    let mut node = json!({"name":"A","parent":0,"t":[1.,0.,0.],"r":[0,0,0,1],"s":[1,1,1],"lod":0,
        "mesh":SHAPE,"material":SURFACE,"threshold":0.25,"particle_anchor":false});
    let z90 = std::f64::consts::FRAC_1_SQRT_2;
    let mut nodes = vec![
        json!({"name":"Equipable","parent":null,"t":[0,0,0],"r":[0,0,z90,z90],"s":[1,1,1],"lod":null,
        "mesh":null,"material":null,"threshold":null,"particle_anchor":false}),
        node.clone(),
    ];
    node["name"] = json!("B");
    node["parent"] = json!(1);
    nodes.push(node.clone());
    node["name"] = json!("C");
    node["lod"] = json!(1);
    nodes.push(node);
    let model = json!({"nodes":nodes,"empty_lod_slots":0});
    let z = [0.; 3];
    let q = [0.; 4];
    let track = json!({"path":format!("{LEFT}/Toy"),
        "t":channel(json!([[z,z,[24.,0.,0.]],[[1,0,0],z,z],[[2,0,0],z,z]])),
        "r":channel(json!([[[0,0,0,1],q,q],[[0,0,1,0],q,q],[[0,0,1,0],q,q]])),
        "s":channel(json!([[[0.125,1,1],z,[-30.,0.,0.]],[[0.125,1,1],[30.,0.,0.],z],[[0,1,1],z,z]]))});
    let clip = json!({"name":"Use","duration_ticks":4,"wrap_code":8,"times_s":[[0,1./30.,2./30.]],"tracks":[track]});
    Fixture {
        index,
        model,
        mesh,
        clip,
    }
}

struct Package {
    dir: tempfile::TempDir,
    index: Value,
}
impl Fixture {
    fn write(mut self) -> Package {
        let dir = tempfile::tempdir().unwrap();
        for (group, key, extra, bytes) in [
            (
                "models",
                MODEL,
                json!({"path_id":"13"}),
                serde_json::to_vec(&self.model).unwrap(),
            ),
            (
                "meshes",
                SHAPE,
                json!({}),
                serde_json::to_vec(&self.mesh).unwrap(),
            ),
            (
                "clips",
                CLIP,
                json!({"guid":"7".repeat(32)}),
                serde_json::to_vec(&self.clip).unwrap(),
            ),
            (
                "textures",
                IMAGE,
                json!({"width":1,"height":1,"enableMipMap":0,"sRGBTexture":1,"filterMode":0,"wrapU":1,"wrapV":1}),
                vec![1, 2, 3, 4],
            ),
        ] {
            let suffix = if group == "textures" { "rgba" } else { "json" };
            let file = format!("{group}/{key}.{suffix}");
            fs::create_dir(dir.path().join(group)).unwrap();
            fs::write(dir.path().join(&file), &bytes).unwrap();
            let mut record = json!({"file":file,"source_sha256":"b".repeat(64),"sha256":sha256(&bytes),"bytes":bytes.len()});
            record
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            self.index[group][key] = record;
        }
        Package {
            dir,
            index: self.index,
        }
    }
}
impl Package {
    fn load(&self, ids: Option<&[u16]>) -> Result<HeldBank> {
        let (path, hash) = self.write_index();
        HeldBank::load(&path, &hash, ids)
    }

    fn write_index(&self) -> (std::path::PathBuf, String) {
        let path = self.dir.path().join("held.json");
        let bytes = serde_json::to_vec(&self.index).unwrap();
        fs::write(&path, &bytes).unwrap();
        (path, sha256(&bytes))
    }
}
// Deliberately drop the input directory: the queue failure test must not read.
pub(super) fn warm_cache() -> cache::HeldCache {
    let p = fixture().write();
    let (path, hash) = p.write_index();
    let mut cache = HeldBank::open_cache(&path, &hash, 1 << 20).unwrap();
    drop(cache.request(77).unwrap());
    cache
}

fn close(a: [f32; 3], b: [f32; 3]) {
    for (x, y) in a.into_iter().zip(b) {
        assert!((x - y).abs() < 2e-6, "{a:?}, {b:?}");
    }
}
#[test]
fn signed_scale_root_replacement_clock_and_reset() {
    let bank = fixture().write().load(None).unwrap(); // Files are gone before posing.
    let item = bank.item(77).unwrap();
    assert_eq!(item.hook, Hook::LeftHook);
    assert_eq!(item.vertex_count(), 6);
    let mut xyz = [[0.; 3]; 6];
    item.sample(Action::Rest, 100., &mut xyz).unwrap();
    close(xyz[0], [0., 2., 0.]);
    close(xyz[3], [0., 3., 0.]);
    close(xyz[2], [0., 1., -1.]);
    let rest = xyz;
    item.sample(Action::Use, 1., &mut xyz).unwrap();
    // Translation = 0.5 + 24/30/8. Scale = 1/8 - 60/30/8.
    close(xyz[0], [0.6, -0.25, 0.]);
    close(xyz[3], [0.6, -0.375, 0.]);
    item.sample(Action::Use, 2., &mut xyz).unwrap();
    close(xyz[0], [0.75, 0., 0.]);
    item.sample(Action::Use, 4.125, &mut xyz).unwrap();
    close(xyz[0], [2., 0., 0.]);
    item.sample(Action::Use, -0.5, &mut xyz).unwrap();
    close(xyz[0], [0.25, 0., 0.]);
    item.sample(Action::Rest, 0., &mut xyz).unwrap();
    assert_eq!(xyz, rest);
    for a in [Action::Aid, Action::Equip, Action::Refill] {
        assert!(matches!(
            item.sample(a, 0., &mut xyz),
            Err(Error::Unavailable(_))
        ));
    }
    assert!(item.sample(Action::Use, f64::NAN, &mut xyz).is_err());
    assert!(item.sample(Action::Use, 1., &mut xyz[..5]).is_err());
    assert_eq!(xyz, rest);
}

#[test]
fn shared_resources_but_per_instance_binding_and_lod() {
    let mut f = fixture();
    let mut other = f.index["items"][0].clone();
    other["id"] = json!(80);
    other["guid"] = json!("8".repeat(32));
    other["instance_name"] = json!("Other");
    other["actions"][0]["bindings"][0] = Value::Null;
    f.index["items"].as_array_mut().unwrap().push(other);
    let p = f.write();
    let bank = p.load(None).unwrap();
    let a = bank.item(77).unwrap();
    let b = bank.item(80).unwrap();
    assert_eq!(bank.usage().files, 5);
    assert_eq!(a.parts().len(), 2);
    let [first, next] = a.parts() else { panic!() };
    assert_eq!((first.first_vertex, next.first_vertex), (0, 3));
    assert_eq!(first.mesh.indices, [0, 2, 1]);
    assert_eq!(first.mesh.uv[2], [0., 1.]);
    assert_eq!(first.mesh.colors_unorm8.as_ref().unwrap()[0], [1, 2, 3, 4]);
    assert_eq!(first.material.texture.as_ref().unwrap().rgba, [1, 2, 3, 4]);
    assert!(Arc::ptr_eq(&first.mesh, &next.mesh));
    assert!(Arc::ptr_eq(&first.material, &b.parts()[1].material));
    assert!(Arc::ptr_eq(&a.actions()[0].clip, &b.actions()[0].clip));
    assert_eq!(b.actions()[0].bindings(), [None]);
    assert_eq!(a.actions()[0].clip_path_id, -9007199254740993);
    let mut pos = [[0.; 3]; 6];
    b.sample(Action::Use, 1., &mut pos).unwrap();
    close(pos[0], [0., 2., 0.]);
    let single = p.load(Some(&[80])).unwrap();
    assert!(single.item(77).is_none());
    assert!(matches!(
        single.sample(77, Action::Rest, 0., &mut pos),
        Err(Error::MissingItem(77))
    ));
    single.sample(80, Action::Rest, 0., &mut pos).unwrap();
    close(pos[0], [0., 2., 0.]);
    assert!(p.load(Some(&[77, 77])).is_err());
    assert!(p.load(Some(&[])).is_err());
    assert!(matches!(p.load(Some(&[81])), Err(Error::MissingItem(81))));
}

#[test]
fn physical_slot_does_not_authorize_an_action() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["enabled"] = json!(false);
    let bank = f.write().load(None).unwrap();
    let i = bank.item(77).unwrap();
    assert!(!i.actions()[0].enabled);
    assert!(i.action(Action::Use).is_none());
    assert!(i.sample(Action::Use, 0., &mut [[0.; 3]; 6]).is_err());
}

#[test]
fn wrong_digest_length_escape_and_unselected_dependency() {
    let mut p = fixture().write();
    p.load(None).unwrap();
    let index = p.dir.path().join("held.json");
    assert!(HeldBank::load(&index, &"0".repeat(64), None).is_err());
    for name in [
        "/held.json",
        "../held.json",
        "D:/outside",
        r"models\..\outside",
    ] {
        p.index["models"][MODEL]["file"] = json!(name);
        assert!(p.load(None).is_err());
    }
    let mut p = fixture().write();
    let extra = "9".repeat(32);
    let mut item = p.index["items"][0].clone();
    item["model"] = json!(extra);
    item["id"] = json!(123);
    item["guid"] = json!(extra);
    p.index["items"].as_array_mut().unwrap().push(item);
    p.index["models"][&extra] = p.index["models"][MODEL].clone();
    p.index["models"][&extra]["file"] = json!(format!("models/{extra}.json"));
    p.index["models"][&extra]["path_id"] = json!("16");
    assert!(p.load(None).is_err());
    assert!(p.load(Some(&[77])).is_ok());
    let p = fixture().write();
    let texture = p.dir.path().join(format!("textures/{IMAGE}.rgba"));
    for bytes in [&[0; 4][..], &[0; 3], &[0; 5]] {
        fs::write(&texture, bytes).unwrap();
        assert!(p.load(None).is_err());
    }
}

#[test]
fn reject_invalid_indices_hierarchy_tracks_and_ranges() {
    for change in [
        |f: &mut Fixture| f.model["nodes"][1]["parent"] = json!(1),
        |f: &mut Fixture| f.model["nodes"][1]["parent"] = json!(2),
        |f: &mut Fixture| f.model["nodes"][0]["r"] = json!([0, 0, 0, 1]),
        |f: &mut Fixture| f.model["nodes"][2]["mesh"] = json!("f".repeat(32)),
        |f: &mut Fixture| f.model["nodes"][1]["material"] = Value::Null,
        |f: &mut Fixture| f.mesh["uv"] = json!([]),
        |f: &mut Fixture| f.mesh["indices"][2] = json!(3),
        |f: &mut Fixture| f.mesh["vertices"][0][1] = json!(1e80),
        |f: &mut Fixture| f.mesh["vertices"] = json!(vec![[0, 0, 0]; 8193]),
        |f: &mut Fixture| f.clip["tracks"][0]["s"]["grid"] = json!(1),
        |f: &mut Fixture| f.clip["tracks"][0]["r"]["keys"][0][0] = json!([0, 0, 0, 0]),
        |f: &mut Fixture| f.clip["tracks"][0]["s"]["keys"][0][1][0] = json!(1000),
        |f: &mut Fixture| f.clip["times_s"][0][1] = json!(0.01),
        |f: &mut Fixture| f.clip["duration_ticks"] = json!(3),
        |f: &mut Fixture| f.index["items"][0]["actions"][0]["bindings"][0] = Value::Null,
        |f: &mut Fixture| f.index["items"][0]["actions"][0]["bindings"][0] = json!(1),
        |f: &mut Fixture| f.index["items"][0]["actions"][0]["duration_ticks"] = json!(6),
        |f: &mut Fixture| f.index["items"][0]["hook"] = json!("RightHook"),
        |f: &mut Fixture| f.index["schema"] = json!(2),
        |f: &mut Fixture| f.index["items"][0]["actions"][0]["clip"] = json!("1"),
        |f: &mut Fixture| f.index["materials"][SURFACE]["texture"] = json!("0".repeat(32)),
    ] {
        let mut f = fixture();
        change(&mut f);
        let p = f.write();
        assert!(p.load(None).is_err());
        let (path, hash) = p.write_index();
        assert!(HeldBank::for_install(&path, &hash, &[77]).is_err());
    }
    let mut p = fixture().write();
    p.index["textures"][IMAGE]["width"] = json!(u64::MAX);
    assert!(p.load(None).is_err());
    assert!(serde_json::from_str::<manifest::Table<u8>>(r#"{"a":1,"a":2}"#).is_err());
}

#[test]
fn empty_tracks_keep_the_installation_and_color_without_a_texture() {
    let mut f = fixture();
    f.index["items"][0]["actions"][0]["bindings"] = json!([]);
    f.clip["tracks"] = json!([]);
    f.clip["times_s"] = json!([]);
    f.index["materials"][SURFACE]["texture"] = Value::Null;
    let mut p = f.write();
    p.index["textures"] = json!({});
    let bank = p.load(None).unwrap();
    let i = bank.item(77).unwrap();
    assert!(i.parts()[0].material.texture.is_none());
    assert_eq!(i.parts()[0].material.color, [1., 0.5, 0., 1.]);
    let mut xyz = [[0.; 3]; 6];
    i.sample(Action::Use, 1.25, &mut xyz).unwrap();
    close(xyz[0], [0., 2., 0.]);
}

#[test]
fn curve_with_a_singular_interior_cannot_partially_publish() {
    let mut f = fixture();
    // With zero derivatives these two valid unit keys cancel at their midpoint.
    f.clip["tracks"][0]["r"]["keys"][1][0] = json!([0, 0, 0, -1]);
    let bank = f.write().load(None).unwrap();
    let i = bank.item(77).unwrap();
    let mut xyz = [[8.; 3]; 6];
    assert!(i.sample(Action::Use, 1., &mut xyz).is_err());
    assert_eq!(xyz, [[8.; 3]; 6]);
    i.sample(Action::Use, 2., &mut xyz).unwrap();
    close(xyz[0], [1.25, 0., 0.]);
}

#[test]
fn depth_and_byte_limits() {
    let build = |depth| {
        let mut f = fixture();
        f.model["nodes"].as_array_mut().unwrap().truncate(2);
        for id in 2..depth {
            let mut n = f.model["nodes"][1].clone();
            n["parent"] = json!(id - 1);
            f.model["nodes"].as_array_mut().unwrap().push(n);
        }
        f.write()
    };
    assert!(build(16).load(None).is_ok());
    assert!(build(17).load(None).is_err());
    let mut p = fixture().write();
    p.index["models"][MODEL]["bytes"] = json!(1048577);
    assert!(matches!(
        p.load(None),
        Err(Error::Invalid("held file budget"))
    ));
    p.index["models"][MODEL]["bytes"] = json!(1);
    for id in 1..=64 {
        let mut m = p.index["meshes"][SHAPE].clone();
        m["file"] = json!(format!("meshes/{id:032x}.json"));
        m["bytes"] = json!(1048576);
        p.index["meshes"][format!("{id:032x}")] = m;
    }
    assert!(matches!(
        p.load(None),
        Err(Error::Invalid("held file budget"))
    ));
    let path = p.dir.path().join("held.json");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(1048577)
        .unwrap();
    assert!(matches!(
        HeldBank::load(&path, &"a".repeat(64), None),
        Err(Error::Invalid("held read budget or hash"))
    ));
}

#[cfg(unix)]
#[test]
fn refuse_a_dependency_link_even_if_the_bytes_match() {
    let p = fixture().write();
    let file = p.dir.path().join(format!("textures/{IMAGE}.rgba"));
    let original = p.dir.path().join("original");
    fs::rename(&file, &original).unwrap();
    std::os::unix::fs::symlink(original, file).unwrap();
    assert!(p.load(None).is_err());
}

const HELD_SHA256: &str = "f17ac8456f938e6ca10358fcc1a65a5e0179a2e8f7dd0d0ef9c517ac5b677b3b";

#[test]
#[ignore = "requires the local GPU-050 bundle and independent CPU reference"]
fn local_reference() {
    let index = std::env::var_os("GPU051_INDEX").expect("GPU051_INDEX");
    let oracle = std::env::var_os("GPU051_REFERENCE").expect("GPU051_REFERENCE");
    let start = std::time::Instant::now();
    let bank = HeldBank::load(Path::new(&index), HELD_SHA256, None).unwrap();
    println!("full {:?} {:?}", start.elapsed(), bank.usage());
    assert_eq!(bank.items().len(), 169);
    check_geometry(&bank);
    let meta = bank.usage();
    assert_eq!(
        (
            meta.files,
            meta.bytes_read,
            meta.models,
            meta.meshes,
            meta.materials,
            meta.textures,
            meta.clips
        ),
        (657, 13_332_272, 168, 291, 140, 119, 78)
    );
    let slots = bank.items().iter().flat_map(|i| i.actions());
    assert_eq!(slots.clone().count(), 358);
    assert_eq!(slots.clone().filter(|s| s.enabled).count(), 357);
    let refs = slots.flat_map(|a| a.bindings());
    assert_eq!(refs.clone().flatten().count(), 908);
    assert_eq!(refs.filter(|n| n.is_none()).count(), 60);
    assert_eq!(
        bank.items()
            .iter()
            .filter(|i| i.hook == Hook::LeftHook)
            .count(),
        16
    );
    for a in [Action::Equip, Action::Use] {
        let tracks = |id| bank.item(id).unwrap().action(a).unwrap().bindings();
        assert_eq!(tracks(573), [None; 7]);
        assert_eq!(tracks(1076).iter().flatten().count(), 7);
    }
    assert!(bank.item(1129).unwrap().action(Action::Aid).is_none());
    let (bytes, hash, _) = native_assets::source::fingerprint(Path::new(&oracle)).unwrap();
    assert_eq!(bytes, 556_225_171);
    assert_eq!(
        hash,
        "ff6918ebe844266c340bd3cf02c90512b54f89331ca697662cc0f91c4c0f3abf"
    );
    let mut f = BufReader::new(std::fs::File::open(oracle).unwrap());
    fn read<const N: usize>(r: &mut impl Read) -> [u8; N] {
        let mut b = [0; N];
        r.read_exact(&mut b).unwrap();
        b
    }
    assert_eq!(&read::<8>(&mut f), b"HELD051A");
    let mut coverage = std::collections::BTreeSet::new();
    let mut frames = 0;
    let mut points = 0;
    let mut worst = (0., 0, Action::Rest, 0., 0, 0);
    let mut can_error = 0_f64;
    let mut left_error = 0_f64;
    let mut positions = Vec::new();
    loop {
        let id = u16::from_le_bytes(read(&mut f));
        if id == 0 {
            break;
        }
        let code = read::<1>(&mut f)[0];
        let a = [
            Action::Rest,
            Action::Equip,
            Action::Use,
            Action::Aid,
            Action::Refill,
        ][usize::from(code)];
        let ticks = f64::from_le_bytes(read(&mut f));
        let n = u32::from_le_bytes(read(&mut f)) as usize;
        let item = bank.item(id).unwrap();
        assert_eq!(item.vertex_count(), n);
        coverage.insert((id, code));
        positions.resize(n, [0.; 3]);
        item.sample(a, ticks, &mut positions).unwrap();
        frames += 1;
        points += n;
        for (v, xyz) in positions.iter().enumerate() {
            for (j, &actual) in xyz.iter().enumerate() {
                let diff = (f64::from(actual) - f64::from_le_bytes(read(&mut f))).abs();
                assert!(
                    diff <= 2e-5,
                    "id={id} action={a:?} tick={ticks} vertex={v} component={j} delta={diff}"
                );
                if id == 13 {
                    can_error = can_error.max(diff);
                }
                if item.hook == Hook::LeftHook {
                    left_error = left_error.max(diff);
                }
                if diff > worst.0 {
                    worst = (diff, id, a, ticks, v, j);
                }
            }
        }
    }
    assert_eq!(f.read(&mut [0]).unwrap(), 0);
    assert_eq!(
        (coverage.len(), frames, points),
        (169 + 357, 65431, 23135154)
    );
    println!("frames={frames} points={points} worst={worst:?} can={can_error} left={left_error}");
    let mut largest = (0, 0);
    for original in bank.items() {
        let one = HeldBank::load(Path::new(&index), HELD_SHA256, Some(&[original.id])).unwrap();
        assert_eq!(one.items().len(), 1);
        let item = one.item(original.id).unwrap();
        largest = largest.max((one.usage().retained_bytes, item.id));
        positions.resize(item.vertex_count(), [0.; 3]);
        let mut other = positions.clone();
        for a in item.actions().iter().filter(|s| s.enabled) {
            let t = f64::from(a.duration_ticks) * 0.427;
            item.sample(a.action, t, &mut positions).unwrap();
            original.sample(a.action, t, &mut other).unwrap();
            assert_eq!(positions, other);
        }
    }
    println!("largest selective charged bytes and id={largest:?}");
}

// Compare the public, flattened LOD0 view against the independent source-order
// stream. This also catches a changed base vertex, UV orientation or material.
fn check_geometry(bank: &HeldBank) {
    let mut bytes = Vec::new();
    for item in bank.items() {
        bytes.extend(item.id.to_le_bytes());
        bytes.extend([
            u8::from(item.hook == Hook::LeftHook),
            u8::from(item.inertia),
        ]);
        for p in item.parts() {
            let m = &p.mesh;
            bytes.push(p.node);
            for count in [p.first_vertex, m.vertices.len(), m.indices.len()] {
                bytes.extend((count as u32).to_le_bytes());
            }
            for x in m.vertices.iter().flatten().chain(m.uv.iter().flatten()) {
                bytes.extend(x.to_le_bytes());
            }
            for i in &m.indices {
                bytes.extend(i.to_le_bytes());
            }
            bytes.push(u8::from(m.colors_unorm8.is_some()));
            if let Some(colors) = &m.colors_unorm8 {
                bytes.extend(colors.iter().flatten());
            }
            let a = &p.material;
            for x in a.color.iter().chain(&a.scale).chain(&a.offset) {
                bytes.extend(x.to_le_bytes());
            }
            bytes.push(a.mode);
            bytes.extend(a.cutoff.to_le_bytes());
            bytes.extend(a.shader.as_bytes());
            bytes.push(0);
            bytes.push(u8::from(a.texture.is_some()));
            if let Some(t) = &a.texture {
                bytes.extend((t.width as u32).to_le_bytes());
                bytes.extend((t.height as u32).to_le_bytes());
                bytes.extend([
                    u8::from(t.srgb),
                    u8::from(t.mipmaps),
                    t.filter_mode,
                    t.wrap_u,
                    t.wrap_v,
                ]);
                bytes.extend(&t.rgba);
            }
        }
    }
    assert_eq!(bytes.len(), 3_370_932);
    assert_eq!(
        sha256(&bytes),
        "b56090fcedda148eed61b79a48c765c3b5e0c6c474a44f5c1a60135f259db85a"
    );
}

#[test]
fn forward_pass_requires_matching_program_source_and_keyword() {
    let mut pkg = fixture().write();
    let m = &mut pkg.index["materials"][SURFACE];
    m["shader"] = json!("{fileID: 4800000, guid: eac0bacdd4b6eae4aadd007a332fc67f, type: 3}");
    m["mode"] = json!(1);
    let enabled = |p: &Package| {
        let bank = p.load(None).unwrap();
        bank.item(77).unwrap().parts()[0].material.decal_cutout
    };
    assert!(!enabled(&pkg));
    pkg.index["materials"][SURFACE]["forward"] = json!({
        "shader_id":"2648795551334219967",
        "shader_sha256":"9a4ab7bb4d73cf790077bdf6f4ec500bd0b27ff231e48503f32ea0ec8b865487",
        "keywords":["_ALPHATEST_ON"], "source_sha256":"a".repeat(64)
    });
    assert!(enabled(&pkg));
    for (field, bad) in [
        ("/forward/shader_id", json!("1")),
        ("/forward/shader_sha256", json!("1".repeat(64))),
        ("/forward/source_sha256", json!("b".repeat(64))),
        ("/forward/keywords", json!(["_EMISSION"])),
        ("/forward/keywords", json!(["_ALPHATEST_ON", "_EMISSION"])),
        ("/shader", json!("unrecognized")),
        ("/texture", Value::Null),
        ("/mode", json!(0)),
    ] {
        let path = format!("/materials/{SURFACE}{field}");
        let good = std::mem::replace(pkg.index.pointer_mut(&path).unwrap(), bad);
        assert!(pkg.load(None).is_err(), "{field}");
        *pkg.index.pointer_mut(&path).unwrap() = good;
    }
    assert!(enabled(&pkg));
}

fn with_particle() -> Fixture {
    let mut f = fixture();
    let z = std::f64::consts::FRAC_1_SQRT_2;
    f.model["nodes"].as_array_mut().unwrap().push(json!({
        "name":"Steam","parent":1,"t":[1.,0.,0.],"r":[z,0.,0.,z],"s":[1,1,1],
        "mesh":null,"material":null,"lod":null,"threshold":null,"particle_anchor":true
    }));
    f
}

#[test]
fn emitter_follows_geometry_through_negative_and_zero_scale_without_flipping_forces() {
    use glam::Vec3;
    let bank = with_particle().write().load(None).unwrap();
    let item = bank.item(77).unwrap();
    let a = item.particle_anchor().unwrap();
    assert_eq!((a.model_guid.as_str(), a.parent, a.node), (MODEL, 1, 4));
    assert_eq!(a.prefab_path, "Equipable/A/Steam");
    let mut xyz = [[0.; 3]; 6];
    for (action, tick, x, turn_z) in [
        (Action::Use, 1., [0., -0.125, 0.], Vec3::X),
        (Action::Use, 4., [0.; 3], Vec3::Y),
        (Action::Rest, 0., [0., 1., 0.], Vec3::X),
    ] {
        let pose = item.sample_pose(action, tick, &mut xyz).unwrap();
        let steam = pose.particle.unwrap();
        close(steam.hook_from_node.w_axis.truncate().to_array(), xyz[0]);
        close(steam.hook_from_node.x_axis.truncate().to_array(), x);
        close(pose.root.x_axis.truncate().to_array(), x);
        assert!(steam.rotation.is_normalized());
        close((steam.rotation * Vec3::Z).to_array(), turn_z.to_array());
    }
    let plain = fixture().write().load(None).unwrap();
    assert!(
        plain
            .item(77)
            .unwrap()
            .sample_pose(Action::Rest, 0., &mut xyz)
            .unwrap()
            .particle
            .is_none()
    );
}

#[test]
fn reject_ambiguous_mesh_or_root_as_particle_anchor() {
    for index in [0, 1] {
        let mut f = fixture();
        f.model["nodes"][index]["particle_anchor"] = json!(true);
        assert!(f.write().load(None).is_err());
    }
    let mut f = with_particle();
    let mut extra = f.model["nodes"][4].clone();
    extra["name"] = json!("Second");
    f.model["nodes"].as_array_mut().unwrap().push(extra);
    assert!(f.write().load(None).is_err());
}

#[test]
#[ignore = "local 170-item held catalog and independent CONTENT-063 positions"]
fn local_particle_anchor_positions() {
    let path = |k| std::path::PathBuf::from(std::env::var_os(k).unwrap());
    let bank = HeldBank::load(
        &path("GPU061_HELD").join("held.json"),
        LOCAL_HELD_HASH,
        None,
    )
    .unwrap();
    let samples = fs::read(path("GPU061_SOURCE").join("samples.json")).unwrap();
    assert_eq!(
        sha256(&samples),
        "9e7e47c22bc1b1072ce9fc900d35349821ab9d9cb6f391ca3cc79971616bbdb0"
    );
    let samples: Value = serde_json::from_slice(&samples).unwrap();
    assert_eq!(bank.items().len(), 170);
    let mut poses = 0;
    for item in bank.items() {
        let active = matches!(item.id, 1931 | 1938 | 1978);
        assert_eq!(item.particle_anchor().is_some(), active);
        if !active {
            continue;
        }
        let anchor = item.particle_anchor().unwrap();
        assert_eq!((anchor.parent, anchor.node), (5, 6));
        assert_eq!(anchor.prefab_path, "Equipable/Bone_1/Effect");
        assert_eq!(item.node_name(0), Some("1931"));
        assert_eq!(item.node_name(6), Some("Effect"));
        let mut xyz = vec![[0.; 3]; item.vertex_count()];
        for row in samples["motion"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["id"] == item.id)
        {
            let action = serde_json::from_value(row["action"].clone()).unwrap();
            let t = row["tick"].as_f64().unwrap();
            let pose = item
                .sample_pose(action, t, &mut xyz)
                .unwrap()
                .particle
                .unwrap();
            let expected =
                serde_json::from_value(row["native_position_in_left_hook"].clone()).unwrap();
            close(pose.hook_from_node.w_axis.truncate().to_array(), expected);
            assert!(pose.rotation.is_normalized());
            if t == 609. {
                assert!(
                    pose.hook_from_node
                        .x_axis
                        .truncate()
                        .dot(pose.rotation * glam::Vec3::X)
                        < 0.
                );
            }
            poses += 1;
        }
        for tick in samples["bone_x_zero_ticks"].as_array().unwrap() {
            let pose = item
                .sample_pose(Action::Use, tick.as_f64().unwrap(), &mut xyz)
                .unwrap()
                .particle
                .unwrap();
            assert!(pose.hook_from_node.x_axis.truncate().length() < 1e-6);
            assert!(pose.rotation.is_normalized());
        }
    }
    assert_eq!(poses, 60);
    println!("held with emitter anchors {:?}", bank.usage());
}
