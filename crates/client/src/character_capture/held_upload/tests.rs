use super::*;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs,
    mem::{align_of, offset_of},
    path::Path,
};

const SPECULAR: &str = "{fileID: 45, guid: 0000000000000000f000000000000000, type: 0}";

fn example() -> (HeldBank, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let guid = |n: u16| format!("{n:032x}");
    let digest = "a".repeat(64);
    let mut doc = json!({"schema":1,"tick_rate":60,"catalog_sha256":digest,"clips":{},
        "models":{},"textures":{},"materials":{},"meshes":{},"items":[]});
    let put = |doc: &mut Value, group: &str, key, data: &[u8]| {
        let ext = if group == "textures" { "rgba" } else { "json" };
        let file = format!("{group}/{}.{ext}", guid(key));
        fs::create_dir_all(dir.path().join(group)).unwrap();
        fs::write(dir.path().join(&file), data).unwrap();
        doc[group][guid(key)] = json!({"file":file,"source_sha256":digest,
            "bytes":data.len(),"sha256":sha256(data)});
    };
    let base = [19; 16];
    put(&mut doc, "textures", 1, &base);
    doc["textures"][guid(1)].as_object_mut().unwrap().extend(
        json!({"width":2,"height":2,"enableMipMap":1,"sRGBTexture":1,"filterMode":0,
            "wrapU":0,"wrapV":0})
        .as_object()
        .unwrap()
        .clone(),
    );
    for (n, tex, shader) in [
        (2, Some(guid(1)), SPECULAR),
        (3, None, SPECULAR),
        (4, None, "unknown"),
    ] {
        doc["materials"][guid(n)] = json!({"texture":tex,"color":[1,1,1,1],"mode":1,"cutoff":0.5,
            "scale":[-2,3],"offset":[0.5,-0.5],"shader":shader,"source_sha256":digest});
    }
    // Preserve the deliberately degenerate second triangle.
    let mesh = json!({"vertices":[[1,0,0],[0,1,0],[0,0,1]],"indices":[0,2,1,1,1,2],
        "uv":[[1.25,0.75],[0,1],[1,0]],"colors_unorm8":[[1,2,3,7],[4,5,6,0],[7,8,9,255]]});
    put(&mut doc, "meshes", 5, &serde_json::to_vec(&mesh).unwrap());
    let q = std::f64::consts::FRAC_1_SQRT_2;
    for (key, mats) in [(6, &[2, 3][..]), (7, &[2, 4]), (8, &[3])] {
        let mut nodes = vec![
            json!({"name":"Item","parent":null,"t":[0,0,0],"r":[0,0,q,q],"s":[1,1,1],
            "mesh":null,"material":null,"lod":null,"threshold":null,"particle_anchor":false}),
        ];
        for &m in mats {
            nodes.push(json!({"name":format!("part{m}"),"parent":0,"t":[0,0,0],"r":[0,0,0,1],
                "s":[1,1,1],"mesh":guid(5),"material":guid(m),"lod":0,"threshold":0.5,"particle_anchor":false}));
        }
        let model = json!({"nodes":nodes,"empty_lod_slots":0});
        put(
            &mut doc,
            "models",
            key,
            &serde_json::to_vec(&model).unwrap(),
        );
        doc["models"][guid(key)]["path_id"] = json!(key.to_string());
    }
    for (id, key) in [(99, 7), (91, 6), (92, 7), (93, 8), (94, 6)] {
        doc["items"].as_array_mut().unwrap().push(
            json!({"id":id,"guid":guid(id),"type":"Synthetic",
            "kind":"Item","model":guid(key),"hook":"RightHook","instance_name":id.to_string(),
            "inertia":false,"animation_source":guid(9),"animation_path_id":"101","actions":[]}),
        );
    }
    let file = dir.path().join("held.json");
    let bytes = serde_json::to_vec(&doc).unwrap();
    fs::write(&file, &bytes).unwrap();
    let bank = HeldBank::load(&file, &sha256(&bytes), None).unwrap();
    let mut pack = b"HMIP054A".to_vec();
    pack.extend([1, 0, 0, 0, 0, 0, 0, 0]);
    let hash = sha256(&base);
    pack.extend(
        (0..64)
            .step_by(2)
            .map(|p| u8::from_str_radix(&hash[p..p + 2], 16).unwrap()),
    );
    pack.extend([2, 0, 2, 0, 35, 2, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]);
    (bank, pack)
}

#[test]
fn layout_and_limits() {
    assert_eq!((size_of::<HeldVertex>(), align_of::<HeldVertex>()), (16, 4));
    assert_eq!(
        [
            offset_of!(HeldVertex, uv_px),
            offset_of!(HeldVertex, color),
            offset_of!(HeldVertex, material)
        ],
        [0, 8, 12]
    );
    assert_eq!(
        (size_of::<HeldMaterial>(), size_of::<MipRecord>()),
        (48, 16)
    );
    assert_eq!(check_limits(1, 1, 1, 3), Ok(()));
    for n in [255, 256, 257, MAX_SLOTS] {
        assert_eq!(check_limits(n, 3, 3, 3), Ok(()));
    }
    assert_eq!(check_limits(256, 50_000, 100_000, 150_000), Ok(()));
    for args in [
        [0, 3, 3, 3],
        [1, 0, 3, 3],
        [MAX_SLOTS + 1, 3, 3, 3],
        [1, 50_001, 50_001, 3],
        [1, 3, 100_001, 3],
        [1, 3, 3, 150_003],
        [1, 3, 3, 4],
        [1, 6, 3, 6],
    ] {
        let [n, a, v, i] = args;
        assert_eq!(check_limits(n, a, v, i), Err(Error::Budget));
    }
    assert_eq!(sum(&[MAX_RETAINED - 1, 1], MAX_RETAINED), Ok(MAX_RETAINED));
    for limit in [MAX_RETAINED, MAX_PREPARE, usize::MAX] {
        assert_eq!(sum(&[limit, 1], limit), Err(Error::Budget));
    }
    assert_eq!(bytes::<HeldVertex>(usize::MAX), Err(Error::Budget));
}

#[test]
fn local_indices_shared_slot_and_unknown_second_part() {
    let (b, p) = example();
    let mut x = HeldUpload::prepare(
        &b,
        None,
        256,
        Levels::Packed {
            bytes: &p,
            sha256: &sha256(&p),
        },
    )
    .unwrap();
    assert_eq!(
        x.vertices()[0],
        HeldVertex {
            uv_px: [-4., 3.5],
            color: [1, 2, 3, 7],
            material: 0
        }
    );
    assert_eq!(x.vertices()[3].uv_px, [-2., 1.75]);
    assert_eq!(x.sizes(), [[6, 12], [6, 12], [3, 6]]);
    assert_eq!(x.vertices().len(), 15);
    assert_eq!(
        x.indices(),
        [0, 2, 1, 1, 1, 2, 3, 5, 4, 4, 4, 5]
            .repeat(2)
            .into_iter()
            .chain([0, 2, 1, 1, 1, 2])
            .collect::<Vec<_>>()
    );
    assert_eq!(x.addresses()[0].0, [3, 1, 0, 0]);
    assert_eq!(x.addresses()[3].0, [0, 2, 1, 1]);
    assert_eq!(&x.rgba()[2048..2052], &[1, 2, 3, 4]);
    assert!(x.supports_srgb_view());
    assert_eq!(x.unknown_ids().collect::<Vec<_>>(), [92, 99]);
    for id in [92, 99] {
        assert_eq!(x.slot(id), Err(Error::UnknownShader { id, material: 2 }));
    }
    let ptr = x.indices().as_ptr();
    let indices = x.take_indices().unwrap();
    assert_eq!(indices.as_ptr(), ptr);
    assert_eq!(indices.len(), 30);
    assert!(x.indices().is_empty());
    assert_eq!(x.take_indices(), Err(Error::IndicesTaken));
    let map = x.into_selection();
    assert_eq!(map.slot(0), Err(Error::Missing(0)));
    for (id, slot) in [(91, 0), (93, 2), (94, 0), (91, 0)] {
        assert_eq!(map.slot(id), Ok(slot));
    }
    assert!(matches!(map.slot(92), Err(Error::UnknownShader { .. })));
}

#[test]
fn explicit_base_subset_and_rejected_replacement() {
    let (b, mut p) = example();
    let old = HeldUpload::prepare(&b, Some(&[94, 93]), 512, Levels::BaseOnly).unwrap();
    assert_eq!(old.addresses(), [MipRecord::default(); 2]);
    assert_eq!(old.slot(93), Ok(0));
    assert_eq!(old.slot(94), Ok(1));
    assert_eq!(old.slot(91), Err(Error::Missing(91)));
    assert_eq!(old.unknown_ids().count(), 0);
    for ids in [&[][..], &[93, 93], &[91, 1]] {
        assert!(matches!(
            HeldUpload::prepare(&b, Some(ids), 256, Levels::BaseOnly),
            Err(Error::Surface(_))
        ));
    }
    assert!(matches!(
        HeldUpload::prepare(&b, None, 128, Levels::BaseOnly),
        Err(Error::Surface(held_surface::Error::Side))
    ));
    let bad = |bytes: &[u8], sha256: &str| {
        HeldUpload::prepare(&b, None, 512, Levels::Packed { bytes, sha256 }).err()
    };
    let limit = held_mips::MAX_PACK_BYTES;
    assert_eq!(
        bad(&vec![0; limit + 1], ""),
        Some(Error::Levels(held_mips::Error::Length))
    );
    assert_eq!(
        bad(&p[..67], &sha256(&p[..67])),
        Some(Error::Levels(held_mips::Error::Length))
    );
    let pin = sha256(&p);
    p[64] ^= 1;
    assert_eq!(bad(&p, &pin), Some(Error::Levels(held_mips::Error::Digest)));
    p[16] ^= 1;
    assert_eq!(
        bad(&p, &sha256(&p)),
        Some(Error::Levels(held_mips::Error::Missing(0)))
    );
    assert_eq!(old.indices().len(), 18);
    assert_eq!(&old.rgba()[..4], &[19; 4]);
    assert_eq!(old.slot(94), Ok(1));
}

// Rebuild through the public source modules to check exact assembly, including
// untouched sheet space, parts of rejected models and the local index order.
fn compare_sources(x: &HeldUpload, bank: &HeldBank, ids: Option<&[u16]>, levels: Levels<'_>) {
    let surface = HeldSurface::prepare(bank, ids, x.side()).unwrap();
    let mat = HeldMaterials::prepare(&surface).unwrap();
    let mips = match levels {
        Levels::BaseOnly => HeldMips::base_only(&mat),
        Levels::Packed { bytes, sha256 } => HeldMips::prepare(&surface, &mat, bytes, sha256),
    }
    .unwrap();
    assert_eq!(x.materials(), mat.records());
    assert_eq!(x.supports_srgb_view(), mat.supports_srgb_view());
    assert_eq!(x.addresses(), mips.records());
    assert_eq!(x.ranges(), surface.ranges());
    assert_eq!(x.parts(), surface.parts());
    assert_eq!(x.indices(), surface.indices());
    assert_eq!(x.vertices().len(), surface.vertices().len());
    for (a, b) in x.vertices().iter().zip(surface.vertices()) {
        assert_eq!(
            (a.uv_px.map(f32::to_bits), a.color, a.material),
            (b.uv_px.map(f32::to_bits), b.color, b.material)
        );
    }
    let mut image = surface.rgba().to_vec();
    for upload in mips.uploads() {
        let [left, top, w, h] = upload.rect.map(|n| n as usize);
        for j in 0..w * h {
            let pixel = (top + j / w) * usize::from(x.side()) + left + j % w;
            image[pixel * 4..pixel * 4 + 4].copy_from_slice(&upload.rgba[j * 4..j * 4 + 4]);
        }
    }
    assert_eq!(x.rgba(), image);
    let mut first_vertex = 0;
    let mut first_index = 0;
    for (slot, &[nv, ni]) in x.sizes().iter().enumerate() {
        let local = &x.indices()[first_index..first_index + ni];
        assert!(local.iter().all(|i| (*i as usize) < nv));
        let entry = x
            .ranges()
            .iter()
            .find(|r| r.first_vertex as usize == first_vertex)
            .unwrap();
        assert_eq!(entry.first_index as usize, first_index);
        assert_eq!(
            [entry.vertex_count as usize, entry.index_count as usize],
            [nv, ni]
        );
        if let Ok(actual) = x.slot(entry.id) {
            assert_eq!(actual, slot);
        }
        first_vertex += nv;
        first_index += ni;
    }
    assert_eq!(
        (first_vertex, first_index),
        (x.vertices().len(), x.indices().len())
    );
    assert_eq!(x.usage().max_vertices, surface.usage().max_vertices);
}

#[test]
fn identical_on_reorder_and_repeated_selection() {
    let (b, p) = example();
    let pin = sha256(&p);
    for side in [256, 512] {
        for mode in [
            Levels::BaseOnly,
            Levels::Packed {
                bytes: &p,
                sha256: &pin,
            },
        ] {
            let x = HeldUpload::prepare(&b, Some(&[94, 93, 92, 91, 99]), side, mode).unwrap();
            compare_sources(&x, &b, None, mode);
            let start = x.vertices().as_ptr();
            for id in [91, 93, 91, 94, 91] {
                assert_eq!(x.slot(id), Ok(if id == 93 { 2 } else { 0 }));
                assert_eq!(x.vertices().as_ptr(), start);
            }
        }
    }
}

// Compare with independently generated little-endian controls. Never read
// Rust padding. Metadata has its own explicit diagnostic encoding.
fn compare_files(x: &HeldUpload, dir: &Path, info: &Value) {
    let check = |name: &str, data: &[u8]| {
        let control = fs::read(dir.join(format!("{name}.bin"))).unwrap();
        assert_eq!(sha256(&control), info["sha256"][name].as_str().unwrap());
        assert_eq!(control.len(), data.len(), "{name}");
        if let Some(i) = data.iter().zip(&control).position(|(a, b)| a != b) {
            panic!("{name} byte {i}: got {}, wanted {}", data[i], control[i]);
        }
    };
    let mut buf = Vec::new();
    for v in x.vertices() {
        buf.extend(v.uv_px.into_iter().flat_map(f32::to_le_bytes));
        buf.extend(v.color);
        buf.extend(v.material.to_le_bytes());
    }
    check("vertices", &buf);
    buf.clear();
    buf.extend(x.indices().iter().flat_map(|i| i.to_le_bytes()));
    check("indices", &buf);
    buf.clear();
    for m in x.materials() {
        buf.extend(m.rect.into_iter().flat_map(u32::to_le_bytes));
        buf.extend(m.color.into_iter().flat_map(f32::to_le_bytes));
        buf.extend(
            [m.flags, m.mode, m.cutoff.to_bits(), m.family]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
    }
    check("materials", &buf);
    buf.clear();
    for r in x.addresses() {
        buf.extend(r.0.into_iter().flat_map(u32::to_le_bytes));
    }
    check("addresses", &buf);
    check("rgba", x.rgba());
    buf.clear();
    for r in x.ranges() {
        buf.extend(r.id.to_le_bytes());
        buf.extend(
            [
                r.first_vertex,
                r.vertex_count,
                r.first_index,
                r.index_count,
                r.first_part,
                r.part_count,
            ]
            .into_iter()
            .flat_map(u32::to_le_bytes),
        );
        let (slot, unknown) = match x.slot(r.id) {
            Ok(slot) => (slot as u16, u32::MAX),
            Err(Error::UnknownShader { id, material }) => {
                assert_eq!(id, r.id);
                (u16::MAX, material)
            }
            Err(e) => panic!("{e}"),
        };
        buf.extend(slot.to_le_bytes());
        buf.extend(unknown.to_le_bytes());
    }
    check("ranges", &buf);
    buf.clear();
    for p in x.parts() {
        buf.extend(
            [
                p.first_vertex,
                p.vertex_count,
                p.first_index,
                p.index_count,
                p.material,
            ]
            .into_iter()
            .flat_map(u32::to_le_bytes),
        );
        buf.extend([p.node, u8::from(p.has_vertex_color)]);
    }
    check("parts", &buf);
    buf.clear();
    for pair in x.sizes() {
        buf.extend(pair.iter().flat_map(|&n| (n as u32).to_le_bytes()));
    }
    check("sizes", &buf);
    let expected = ["vertices", "indices", "materials", "addresses", "rgba"]
        .map(|s| info["bytes"][s].as_u64().unwrap() as usize);
    let u = x.usage();
    assert_eq!(
        [
            u.vertex_bytes,
            u.index_bytes,
            u.material_bytes,
            u.address_bytes,
            u.rgba_bytes
        ],
        expected
    );
    assert_eq!(u.payload_bytes, expected.iter().sum::<usize>());
    assert!(u.retained_bound >= u.payload_bytes && u.retained_bound <= MAX_RETAINED);
    assert!(u.prepare_bound >= u.retained_bound && u.prepare_bound <= MAX_PREPARE);
    assert_eq!(json!(x.unknown_ids().collect::<Vec<_>>()), info["unknown"]);
}

#[test]
#[ignore = "requires local GPU055_INDEX, GPU055_PACK and GPU055_REFERENCE"]
fn local_upload_reference() {
    let index = std::env::var_os("GPU055_INDEX").unwrap();
    let bank = HeldBank::load(
        Path::new(&index),
        "f17ac8456f938e6ca10358fcc1a65a5e0179a2e8f7dd0d0ef9c517ac5b677b3b",
        None,
    )
    .unwrap();
    let pack = fs::read(std::env::var_os("GPU055_PACK").unwrap()).unwrap();
    let packed = Levels::Packed {
        bytes: &pack,
        sha256: "153951210145c93f9b53b2594a9d56b7926cd01bb4bcca2a13dfc2eae9a45576",
    };
    let path = std::env::var_os("GPU055_REFERENCE").unwrap();
    let reference = fs::read(&path).unwrap();
    assert_eq!(
        sha256(&reference),
        "baeca5ca5c676c32da03161074effff2bb2d0d13789c779c728c6b33aed4925c"
    );
    let cases: Value = serde_json::from_slice(&reference).unwrap();
    let cases = cases.as_object().unwrap();
    assert_eq!(cases.len(), 8);
    for (name, info) in cases {
        let dir = Path::new(&path).parent().unwrap().join(name);
        let side = info["side"].as_u64().unwrap() as u16;
        let ids: Option<Vec<u16>> = serde_json::from_value(info["ids"].clone()).unwrap();
        let levels = if info["packed"] == true {
            packed
        } else {
            Levels::BaseOnly
        };
        let x = HeldUpload::prepare(&bank, ids.as_deref(), side, levels).unwrap();
        compare_sources(&x, &bank, ids.as_deref(), levels);
        compare_files(&x, &dir, info);
        let mut reversed: Vec<_> = x.ranges().iter().map(|r| r.id).rev().collect();
        if ids.is_some() {
            reversed.reverse();
        }
        let other = HeldUpload::prepare(&bank, Some(&reversed), side, levels).unwrap();
        compare_files(&other, &dir, info);
        let u = x.usage();
        assert_eq!(
            u.with_inputs_bound,
            u.prepare_bound
                + bank.usage().retained_bytes
                + if matches!(levels, Levels::Packed { .. }) {
                    pack.len()
                } else {
                    0
                }
        );
        println!(
            "{name}: {} IDs, {} slots, {u:?}",
            x.ranges().len(),
            x.sizes().len()
        );
        let selection = x.into_selection();
        let can = selection.slot(13).unwrap();
        assert_eq!(other.sizes()[can], [234, 618]);
        if reversed.len() > 1 {
            assert_ne!(can, selection.slot(95).unwrap());
            assert_eq!(selection.slot(471).unwrap(), selection.slot(1431).unwrap());
            assert!(matches!(
                selection.slot(1708),
                Err(Error::UnknownShader { id: 1708, .. })
            ));
        }
        assert_eq!(selection.slot(13), Ok(can));
    }
}
