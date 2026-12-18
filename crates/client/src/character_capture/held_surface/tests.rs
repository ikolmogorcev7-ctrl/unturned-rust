use super::*;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn synthetic() -> HeldBank {
    let dir = tempfile::tempdir().unwrap();
    let guid = |k: u16| format!("{k:032x}");
    let digest = "a".repeat(64);
    let mut doc = json!({"schema":1,"tick_rate":60,"catalog_sha256":digest,"clips":{},
        "models":{},"textures":{},"materials":{},"meshes":{},"items":[]});
    let put = |doc: &mut Value, group: &str, k, bytes: Vec<u8>| {
        let ext = if group == "textures" { "rgba" } else { "json" };
        let name = format!("{group}/{}.{ext}", guid(k));
        fs::create_dir_all(dir.path().join(group)).unwrap();
        fs::write(dir.path().join(&name), &bytes).unwrap();
        doc[group][guid(k)] =
            json!({"file":name,"bytes":bytes.len(),"source_sha256":digest,"sha256":sha256(&bytes)});
    };
    let pixels = vec![
        255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 255, 255, 255, 255,
    ];
    for (k, image, w, h, mode) in [(1, pixels, 2, 2, 0), (2, vec![128; 12], 3, 1, 1)] {
        put(&mut doc, "textures", k, image);
        doc["textures"][guid(k)].as_object_mut().unwrap().extend(
            json!({
                "width":w,"height":h,"sRGBTexture":mode,"filterMode":mode,
                "enableMipMap":1-mode,"wrapU":mode,"wrapV":mode
            })
            .as_object()
            .unwrap()
            .clone(),
        );
    }
    for (k, tex) in [
        (3, Some(guid(1))),
        (4, Some(guid(2))),
        (5, None),
        (6, Some(guid(1))),
    ] {
        doc["materials"][guid(k)] = json!({"texture":tex,"color":[0.3,0.2,0.9,0.4],"scale":[1,1],
            "offset":[0,0],"mode":1,"cutoff":0.375,"shader":"uninterpreted","source_sha256":digest});
    }
    doc["materials"][guid(6)]["scale"] = json!([-2, 3]);
    doc["materials"][guid(6)]["offset"] = json!([0.5, -0.5]);
    let mesh = json!({"vertices":[[1,0,0],[0,1,0],[0,0,-1]],"indices":[0,2,1],"uv":[[-0.25,1.25],[0.25,0.75],[1.25,0.25]],
        "colors_unorm8":[[100,7,3,240],[255,0,100,8],[255,255,255,255]]});
    put(&mut doc, "meshes", 7, serde_json::to_vec(&mesh).unwrap());
    for (id, key, mats) in [(31, 8, vec![3, 4, 5, 6]), (32, 9, vec![4])] {
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let mut nodes = vec![
            json!({"name":"Item","parent":null,"t":[0,0,0],"r":[0,0,q,q],"s":[1,1,1],"mesh":null,"material":null,"lod":null,"threshold":null,"particle_anchor":false}),
        ];
        for m in mats {
            nodes.push(json!({"name":format!("n{m}"),"parent":0,"t":[m,0,0],"r":[0,0,0,1],"s":[1,1,1],
                "mesh":guid(7),"material":guid(m),"lod":0,"threshold":0.25,"particle_anchor":false}));
        }
        let bytes = serde_json::to_vec(&json!({"nodes":nodes,"empty_lod_slots":0})).unwrap();
        put(&mut doc, "models", key, bytes);
        doc["models"][guid(key)]["path_id"] = json!(id.to_string());
    }
    for (id, key) in [(31, 8), (32, 9), (33, 8)] {
        doc["items"].as_array_mut().unwrap().push(
            json!({"id":id,"guid":guid(id),"type":"Synthetic","kind":"Item",
            "model":guid(key),"hook":"RightHook","instance_name":id.to_string(),"inertia":false,
            "animation_source":guid(50),"animation_path_id":"101","actions":[]}),
        );
    }
    let file = dir.path().join("held.json");
    let bytes = serde_json::to_vec(&doc).unwrap();
    fs::write(&file, &bytes).unwrap();
    HeldBank::load(&file, &sha256(&bytes), None).unwrap()
}

// Reference consumer of sheet pixel coordinates. Decode RGB per texel
// before interpolation. Neither vertex tint nor a shader is evaluated.
fn sample(sheet: &HeldSurface, r: Region, at: [f64; 2]) -> [f64; 4] {
    let fetch = |x: i64, y: i64| {
        let axis = |v: i64, k: usize, wrap: u8| {
            let n = i64::from(r.size[k]);
            let i = if wrap == 0 {
                v.rem_euclid(n)
            } else {
                v.clamp(0, n - 1)
            };
            usize::from(r.origin[k]) + i as usize
        };
        let i = axis(y, 1, r.wrap_v) * usize::from(sheet.side()) + axis(x, 0, r.wrap_u);
        std::array::from_fn(|j| {
            let v = f64::from(sheet.rgba()[i * 4 + j]) / 255.;
            if !r.srgb || j == 3 {
                v
            } else if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    };
    if r.filter_mode == 0 {
        return fetch(at[0].floor() as i64, at[1].floor() as i64);
    }
    let [u, v] = at.map(|x| x - 0.5);
    let (x, y) = (u.floor() as i64, v.floor() as i64);
    let lerp = |a: [f64; 4], b: [f64; 4], w: f64| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * w);
    let row = |j| lerp(fetch(x, j), fetch(x + 1, j), u - u.floor());
    lerp(row(y), row(y + 1), v - v.floor())
}

#[test]
fn raw_color_orientation_repeat_and_clamp() {
    let sheet = HeldSurface::prepare(&synthetic(), None, 256).unwrap();
    let a = sheet.materials()[0].texture.unwrap();
    let b = sheet.materials()[1].texture.unwrap();
    assert_eq!(a.size, [2, 2]);
    assert_eq!(b.size, [3, 1]);
    assert!(a.mipmaps && !b.mipmaps);
    assert_eq!(sample(&sheet, a, [0.5, 0.5]), [1., 0., 0., 1.]);
    assert_eq!(sample(&sheet, a, [0.5, 1.5]), [0., 0., 1., 0.]);
    assert_eq!(sample(&sheet, a, [-0.5, 2.5]), [0., 1., 0., 128. / 255.]);
    assert_eq!(sample(&sheet, a, [2., 2.]), [1., 0., 0., 1.]);
    let c = sample(&sheet, b, [-0.25, 0.]);
    assert!((c[0] - 0.21586050011389926).abs() < 1e-12 && c[3] == 128. / 255.);
    assert_eq!(c, sample(&sheet, b, [3.25, 10.]));
    let bilinear = Region {
        filter_mode: 1,
        ..a
    };
    assert_eq!(
        sample(&sheet, bilinear, [0., 0.5]),
        [0.5, 0.5, 0., (1. + 128. / 255.) * 0.5]
    );
    let mat = &sheet.materials()[2];
    assert_eq!(mat.texture, None);
    assert_eq!(mat.color, [0.3, 0.2, 0.9, 0.4]);
    assert_eq!(mat.cutoff, 0.375);
    assert_eq!(mat.shader, "uninterpreted");
    let vertices = sheet.item(31).unwrap().vertices;
    assert_eq!(vertices[0].uv, [-0.25, 1.25]);
    assert_eq!(vertices[0].uv_px, [-0.5, 2.5]);
    assert_eq!(vertices[0].color, [100, 7, 3, 240]);
    assert_eq!(vertices[9].uv_px, [2., 6.5]);
    assert_eq!(sheet.materials()[3].texture, Some(a));
}

#[test]
fn shared_models_per_item_indices_and_stable_selection() {
    let bank = synthetic();
    let sheet = HeldSurface::prepare(&bank, None, 256).unwrap();
    let v = sheet.item(31).unwrap();
    assert_eq!(sheet.usage().textures, 2);
    assert_eq!(sheet.usage().models, 2);
    assert_eq!(sheet.vertices().len(), 15);
    assert_eq!(v.indices, [0, 2, 1, 3, 5, 4, 6, 8, 7, 9, 11, 10]);
    assert_eq!(v.parts[1].first_vertex, 3);
    assert_eq!(sheet.item(32).unwrap().indices, [0, 2, 1]);
    assert_eq!(sheet.item(32).unwrap().range.first_vertex, 12);
    assert!(ptr::eq(v.vertices, sheet.item(33).unwrap().vertices));
    assert!(sheet.item(100).is_none());
    let a = HeldSurface::prepare(&bank, Some(&[32, 31]), 256).unwrap();
    let b = HeldSurface::prepare(&bank, Some(&[31, 32]), 256).unwrap();
    assert!(a.item(33).is_none());
    assert_eq!(a.ranges(), b.ranges());
    assert_eq!(a.materials(), b.materials());
    assert_eq!(a.rgba(), b.rgba());
    assert_eq!(a.vertices(), b.vertices());
    assert_eq!(a.indices(), b.indices());
    assert_eq!(a.parts(), b.parts());
    let short = HeldSurface::prepare(&bank, Some(&[32]), 256).unwrap();
    assert_eq!(short.usage().textures, 1);
    assert_eq!(short.usage().texels, 3);
    assert_eq!(short.vertices().len(), 3);
}

#[test]
fn reject_invalid_selections_limits_and_dimensions() {
    let bank = synthetic();
    let prepare = |ids, side| HeldSurface::prepare(&bank, ids, side).err();
    assert_eq!(prepare(None, 0), Some(Error::Side));
    assert_eq!(prepare(None, 1024), Some(Error::Side));
    assert_eq!(prepare(Some(&[]), 256), Some(Error::Selection));
    assert_eq!(prepare(Some(&[31, 31]), 256), Some(Error::Selection));
    assert_eq!(prepare(Some(&[31, 55]), 256), Some(Error::Missing(55)));
    assert_eq!(charge::<SurfaceVertex>(0, usize::MAX), Err(Error::Limit));
    assert_eq!(charge::<u8>(MAX_BYTES, 1), Err(Error::Limit));
    assert_eq!(add(usize::MAX, 1, MAX_VERTICES), Err(Error::Limit));
    // Each count is legal on its own. Together the streams exceed the budget.
    let mut over = Plan::new(&bank, None, 512).unwrap();
    over.layout.place().unwrap();
    over.vertices = MAX_VERTICES;
    over.indices = MAX_INDICES;
    assert_eq!(over.build().err(), Some(Error::Limit));
    let image = |w, h| Texture {
        width: w,
        height: h,
        srgb: false,
        mipmaps: false,
        wrap_u: 0,
        wrap_v: 0,
        filter_mode: 0,
        rgba: vec![0; w * h * 4],
    };
    let mut bad = image(2, 2);
    bad.rgba.pop();
    let large = image(256, 256);
    let tiny = image(1, 1);
    let mut layout = Layout::new(256).unwrap();
    assert_eq!(layout.add(&bad), Err(Error::Texture));
    layout.add(&large).unwrap();
    layout.add(&large).unwrap();
    assert_eq!(layout.add(&tiny), Err(Error::DoesNotFit));
    let a = image(129, 129);
    let b = image(129, 129);
    let mut layout = Layout::new(256).unwrap();
    layout.add(&a).unwrap();
    layout.add(&b).unwrap();
    assert_eq!(layout.place(), Err(Error::DoesNotFit));
}

const BANK_HASH: &str = "f17ac8456f938e6ca10358fcc1a65a5e0179a2e8f7dd0d0ef9c517ac5b677b3b";
const SOURCE_HASH: &str = "deb7ecbdb991b6cf878f4a5d9a545b94d9fa5eb786a8287504c9491becb88633";
const CONTROL_HASH: &str = "be168f966363d6f9c67f563f0539fe14a7ed7a78ad4a95ba744df2598795820b";

fn append_part(out: &mut Vec<u8>, s: &HeldSurface, item: &ItemView<'_>, p: &PartRange) {
    out.push(p.node);
    for value in [
        p.first_vertex,
        p.vertex_count,
        p.first_index,
        p.index_count,
        p.material,
    ] {
        out.extend(value.to_le_bytes());
    }
    out.push(u8::from(p.has_vertex_color));
    for &i in &item.indices[p.first_index as usize..][..p.index_count as usize] {
        assert!((p.first_vertex..p.first_vertex + p.vertex_count).contains(&i));
        out.extend(i.to_le_bytes());
    }
    let a = &s.materials()[p.material as usize];
    for x in a.color.iter().chain(&a.scale).chain(&a.offset) {
        out.extend(x.to_le_bytes());
    }
    out.push(a.mode);
    out.extend(a.cutoff.to_le_bytes());
    out.extend(a.shader.as_bytes());
    out.push(0);
    out.push(u8::from(a.texture.is_some()));
    if let Some(t) = a.texture {
        for n in t.size {
            out.extend(n.to_le_bytes());
        }
        out.extend([
            u8::from(t.srgb),
            u8::from(t.mipmaps),
            t.filter_mode,
            t.wrap_u,
            t.wrap_v,
        ]);
        let [x, y] = t.origin.map(usize::from);
        let [w, h] = t.size.map(usize::from);
        for j in y..y + h {
            let start = (j * usize::from(s.side()) + x) * 4;
            out.extend(&s.rgba()[start..start + 4 * w]);
        }
    }
    let vertices = &item.vertices[p.first_vertex as usize..][..p.vertex_count as usize];
    for v in vertices {
        assert_eq!(v.material, p.material);
        for x in v.uv {
            out.extend(x.to_le_bytes());
        }
    }
    for v in vertices {
        for x in v.uv_px {
            out.extend(x.to_le_bytes());
        }
    }
    for v in vertices {
        out.extend(v.color);
    }
}

fn validate_sheet(s: &HeldSurface, control: &[u8]) {
    let side = usize::from(s.side());
    let mut occupied = vec![false; side * side];
    let mut rects = Vec::new();
    for r in s.materials().iter().filter_map(|m| m.texture) {
        if rects.contains(&r) {
            continue;
        }
        rects.push(r);
        let [w, h] = r.size.map(usize::from);
        let [x, y] = r.origin.map(usize::from);
        assert!(x + w <= side && y + h <= side);
        for row in y..y + h {
            for col in x..x + w {
                assert!(!std::mem::replace(&mut occupied[row * side + col], true));
            }
        }
    }
    assert_eq!(rects.len(), 115);
    assert_eq!(occupied.iter().filter(|&&t| t).count(), 23794);
    let mut stream = Vec::new();
    let (blocks, trailing) = control.as_chunks::<32>();
    assert!(trailing.is_empty());
    let mut samples = blocks.iter();
    let mut worst = (0., 0, 0, 0, 0);
    let mut count = 0;
    for range in s.ranges() {
        let item = s.item(range.id).unwrap();
        stream.extend(range.id.to_le_bytes());
        for p in item.parts {
            append_part(&mut stream, s, &item, p);
            let Some(t) = s.materials()[p.material as usize].texture else {
                continue;
            };
            let mut probe = |at| {
                let raw = samples.next().unwrap();
                for (j, actual) in sample(s, t, at).into_iter().enumerate() {
                    let expected = f64::from_le_bytes(raw[j * 8..j * 8 + 8].try_into().unwrap());
                    let error = (expected - actual).abs();
                    assert!(
                        error <= 2e-6,
                        "id={} part={} at={at:?} error={error}",
                        range.id,
                        p.node
                    );
                    if error > worst.0 {
                        worst = (error, range.id, p.node, count, j);
                    }
                }
                count += 1;
            };
            for v in &item.vertices[p.first_vertex as usize..][..p.vertex_count as usize] {
                probe(v.uv_px.map(f64::from));
            }
            let (triangles, trailing) =
                item.indices[p.first_index as usize..][..p.index_count as usize].as_chunks::<3>();
            assert!(trailing.is_empty());
            for tri in triangles {
                for weights in [[0.5, 0.25, 0.25], [0.125, 0.375, 0.5]] {
                    probe(std::array::from_fn(|j| {
                        tri.iter()
                            .zip(weights)
                            .map(|(&i, w)| f64::from(item.vertices[i as usize].uv_px[j]) * w)
                            .sum()
                    }));
                }
            }
        }
    }
    assert!(samples.next().is_none());
    assert_eq!(count, 113131);
    assert_eq!(stream.len(), 3_372_342);
    assert_eq!(sha256(&stream), SOURCE_HASH);
    let expected = match side {
        256 => "da546021147485b8520f96659dbb7989baebf655635bc7c47094430972dd0fca",
        512 => "f93d8fb00f72365c585f1214de56a639a85a89c9cfed0e24c843c8a921f5b0d1",
        _ => panic!(),
    };
    assert_eq!(sha256(s.rgba()), expected);
    println!(
        "side={side} taps={count} worst={worst:?} sheet={expected} {:?}",
        s.usage()
    );
}

#[test]
#[ignore = "local GPU-050 bank and independent source samples"]
fn local_surface_reference() {
    let index = std::env::var_os("GPU052_INDEX").expect("GPU052_INDEX");
    let oracle = std::env::var_os("GPU052_REFERENCE").expect("GPU052_REFERENCE");
    assert_eq!(fs::metadata(&oracle).unwrap().len(), 3_620_200);
    let control = fs::read(oracle).unwrap();
    assert_eq!(sha256(&control), CONTROL_HASH);
    assert_eq!(&control[..8], b"HELD052A");
    let bank = HeldBank::load(Path::new(&index), BANK_HASH, None).unwrap();
    let reversed: Vec<_> = bank.items().iter().rev().map(|x| x.id).collect();
    for side in [256, 512] {
        let start = std::time::Instant::now();
        let sheet = HeldSurface::prepare(&bank, None, side).unwrap();
        println!(
            "prepare={:?}, vertex={} part={} item={} material={}",
            start.elapsed(),
            size_of::<SurfaceVertex>(),
            size_of::<PartRange>(),
            size_of::<ItemRange>(),
            size_of::<SurfaceMaterial>()
        );
        assert_eq!(
            (
                sheet.ranges().len(),
                sheet.parts().len(),
                sheet.vertices().len(),
                sheet.indices().len(),
                sheet.materials().len()
            ),
            (169, 475, 45316, 99834, 136)
        );
        assert_eq!(sheet.usage().models, 168);
        assert_eq!(
            (sheet.usage().max_vertices, sheet.usage().max_indices),
            (2136, 5460)
        );
        assert_eq!(
            sheet.ranges().iter().map(ItemRange::xyz_bytes).max(),
            Some(25_632)
        );
        assert_eq!(
            sheet
                .ranges()
                .iter()
                .filter(|r| r.xyz_bytes() == 25_632)
                .map(|r| r.id)
                .collect::<Vec<_>>(),
            [471, 1431]
        );
        assert_eq!(
            sheet
                .item(338)
                .unwrap()
                .parts
                .iter()
                .filter(|p| p.has_vertex_color)
                .map(|p| p.vertex_count)
                .sum::<u32>(),
            72
        );
        assert!(sheet.item(1708).unwrap().parts.iter().any(|p| {
            sheet.materials()[p.material as usize]
                .shader
                .contains("4800000")
        }));
        for i in bank.items() {
            let v = sheet.item(i.id).unwrap();
            assert_eq!(v.vertices.len(), i.vertex_count());
            assert_eq!(v.parts.len(), i.parts().len());
            for (p, g) in v.parts.iter().zip(i.parts()) {
                assert_eq!((p.node, p.first_vertex as usize), (g.node, g.first_vertex));
            }
        }
        validate_sheet(&sheet, &control[8..]);
        let again = HeldSurface::prepare(&bank, Some(&reversed), side).unwrap();
        assert_eq!(sheet.rgba(), again.rgba());
        assert_eq!(sheet.materials(), again.materials());
        assert_eq!(sheet.ranges(), again.ranges());
        assert_eq!(sheet.vertices(), again.vertices());
        assert_eq!(sheet.parts(), again.parts());
        assert_eq!(sheet.indices(), again.indices());
    }
}
