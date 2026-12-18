use super::super::{
    held_material::{HeldMaterial, SAMPLE_WGSL},
    held_parts::HeldBank,
};
use super::*;
use serde_json::json;
use std::{
    fs,
    mem::{align_of, size_of, size_of_val},
    path::Path,
};

fn file(pixels: &[u8]) -> Vec<u8> {
    let mut bytes = b"HMIP054A".to_vec();
    bytes.extend([1, 0, 0, 0, 0, 0, 0, 0]);
    let hash = sha256(pixels);
    bytes.extend(
        (0..64)
            .step_by(2)
            .map(|p| u8::from_str_radix(&hash[p..p + 2], 16).unwrap()),
    );
    bytes.extend([4, 0, 2, 0, 35, 3, 0, 0]);
    bytes.extend([0, 0, 0, 0, 12, 0, 0, 0]);
    bytes.extend([255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 128]);
    bytes
}

#[test]
fn authenticated_bounds_flags_and_chain() {
    let source = file(&[127; 32]);
    let digest = sha256(&source);
    let mut changed = source.clone();
    changed[64] ^= 1;
    assert_eq!(Pack::parse(&changed, &digest).err(), Some(Error::Digest));
    let check = |data: &[u8]| Pack::parse(data, &sha256(data)).err();
    for n in 0..source.len() {
        assert!(check(&source[..n]).is_some());
    }
    for (offset, value, error) in [
        (0, 0, Error::Header),
        (8, 0, Error::Header),
        (9, 5, Error::Header),
        (12, 1, Error::Header),
        (48, 0, Error::Dimensions),
        (48, 3, Error::Dimensions),
        (51, 2, Error::Dimensions),
        (52, 39, Error::Flags),
        (52, 99, Error::Flags),
        (53, 2, Error::Dimensions),
        (53, 4, Error::Dimensions),
        (54, 1, Error::Flags),
        (56, 1, Error::Length),
        (60, 8, Error::Length),
        (63, 255, Error::Length),
    ] {
        let mut bad = source.clone();
        bad[offset] = value;
        assert_eq!(check(&bad), Some(error), "{offset}");
    }
    let mut dup = source[..64].to_vec();
    dup[8] = 2;
    dup.extend(&source[16..]);
    assert_eq!(check(&dup), Some(Error::Order));
    changed.push(0);
    assert_eq!(check(&changed), Some(Error::Length));
    assert_eq!(
        Pack::parse(&vec![0; MAX_PACK_BYTES + 1], "").err(),
        Some(Error::Length)
    );
    assert_eq!(
        HeldMips::empty(MAX, MAX * MAX_TAIL + 1, &[]).err(),
        Some(Error::Capacity)
    );
}

fn synthetic(pixels: &[u8], wrap: u8) -> HeldBank {
    let dir = tempfile::tempdir().unwrap();
    let guid = |k: u16| format!("{k:032x}");
    let digest = "a".repeat(64);
    let blob = |group: &str, k, ext: &str, data: &[u8]| {
        let file = format!("{group}/{}.{ext}", guid(k));
        fs::create_dir(dir.path().join(group)).unwrap();
        fs::write(dir.path().join(&file), data).unwrap();
        json!({"file":file,"source_sha256":digest,"bytes":data.len(),"sha256":sha256(data)})
    };
    let mut tex = blob("textures", 1, "rgba", pixels);
    tex.as_object_mut().unwrap().extend(
        json!({"width":4,"height":2,"sRGBTexture":1,"filterMode":0,
        "enableMipMap":1,"wrapU":wrap,"wrapV":wrap})
        .as_object()
        .unwrap()
        .clone(),
    );
    let mat = json!({"texture":guid(1),"color":[1,1,1,1],"mode":1,"cutoff":0.5,
        "scale":[1,1],"offset":[0,0],"shader":"fixture","source_sha256":digest});
    let triangle = json!({"vertices":[[1,0,0],[0,1,0],[0,0,-1]],"indices":[0,2,1],
        "uv":[[1,0],[0,1],[0,0]],"colors_unorm8":null});
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let mut nodes = vec![
        json!({"name":"Item","parent":null,"t":[0,0,0],"r":[0,0,q,q],"s":[1,1,1],
        "mesh":null,"material":null,"lod":null,"threshold":null,"particle_anchor":false}),
    ];
    for key in [2, 3] {
        nodes.push(
            json!({"name":format!("part{key}"),"parent":0,"t":[0,0,0],"r":[0,0,0,1],"s":[1,1,1],
            "mesh":guid(4),"material":guid(key),"lod":0,"threshold":0.25,"particle_anchor":false}),
        );
    }
    let mut model = blob(
        "models",
        5,
        "json",
        &serde_json::to_vec(&json!({"nodes":nodes,"empty_lod_slots":0})).unwrap(),
    );
    model["path_id"] = json!("91");
    let mesh = blob("meshes", 4, "json", &serde_json::to_vec(&triangle).unwrap());
    let bytes = serde_json::to_vec(&json!({"schema":1,"tick_rate":60,"catalog_sha256":digest,
        "textures":{(guid(1)):tex},"materials":{(guid(2)):mat,(guid(3)):mat},
        "meshes":{(guid(4)):mesh},"models":{(guid(5)):model},"clips":{},
        "items":[{"id":91,"guid":guid(6),"type":"Synthetic","kind":"Item","model":guid(5),
            "hook":"RightHook","instance_name":"91","inertia":false,"animation_source":guid(7),
            "animation_path_id":"101","actions":[]}]}))
    .unwrap();
    let path = dir.path().join("held.json");
    fs::write(&path, &bytes).unwrap();
    HeldBank::load(&path, &sha256(&bytes), None).unwrap()
}

// CPU mirror of the optional WGSL entry. The level-zero implementation
// stays in GPU-053. The local oracle independently uses f64 log2.
fn address(header: MipRecord, [a, b, c, d]: [f32; 4]) -> usize {
    let [first, n, _, _] = header.0;
    let rho2 = (a * a + b * b).max(c * c + d * d);
    let mut threshold = 2.;
    for i in 0..n {
        if rho2 < threshold {
            return if i == 0 { 0 } else { (first + i - 1) as usize };
        }
        threshold *= 4.;
    }
    if n == 0 { 0 } else { (first + n - 1) as usize }
}

#[test]
fn derivatives_ties_and_capacity() {
    assert_eq!((size_of::<MipRecord>(), align_of::<MipRecord>()), (16, 16));
    assert!(LEVEL_WGSL.contains("held_sample(") && SAMPLE_WGSL.contains("fn held_sample("));
    let header = MipRecord([7, 8, 0, 0]);
    assert_eq!(address(header, [0.; 4]), 0);
    assert_eq!(address(MipRecord::default(), [900.; 4]), 0);
    for i in 0..8 {
        let h = (1 << i) as f32;
        assert_eq!(address(header, [-h, h, 0., 0.]), 7 + i);
        assert_eq!(address(header, [0., 0., h, h * 1.001]), 7 + i);
        assert_eq!(
            address(header, [0., 0., h, h * 0.999]),
            if i == 0 { 0 } else { 6 + i }
        );
    }
    assert_eq!(address(header, [4096.; 4]), 14);
    let mut shelf = Placement {
        side: 256,
        bottom: 128,
        shelves: [[0; 2]; MAX_TAIL],
    };
    assert_eq!(shelf.place([128, 128]).unwrap().0, [0, 128, 128, 128]);
    assert_eq!(shelf.place([128, 128]).unwrap().0, [128, 128, 128, 128]);
    assert_eq!(shelf.place([1, 1]), Err(Error::NoSpace));
}

// Check every placed texel against the current sheet, including free space
// before the upload. A zero value in an image is not evidence of free space.
fn upload(surface: &HeldSurface, mips: &HeldMips<'_>) -> Vec<u8> {
    let side = surface.side() as usize;
    let mut used = vec![false; side * side];
    let mut rgba = surface.rgba().to_vec();
    for t in surface.materials().iter().filter_map(|m| m.texture) {
        let [x, y] = t.origin.map(usize::from);
        let [w, h] = t.size.map(usize::from);
        for row in y..y + h {
            used[row * side + x..row * side + x + w].fill(true);
        }
    }
    for u in mips.uploads() {
        let [x, y, w, h] = u.rect.map(|n| n as usize);
        assert!(w > 0 && h > 0 && x + w <= side && y + h <= side);
        for j in 0..h {
            let from = (y + j) * side + x;
            assert!(used[from..from + w].iter().all(|v| !*v));
            used[from..from + w].fill(true);
            rgba[4 * from..4 * (from + w)].copy_from_slice(&u.rgba[j * 4 * w..(j + 1) * 4 * w]);
        }
    }
    rgba
}

fn sample(
    image: &[u8],
    side: usize,
    m: &HeldMaterial,
    selected: MipRecord,
    uv: [f32; 2],
) -> [f32; 4] {
    let [x, y, w, h] = if selected.0[2] == 0 {
        m.rect
    } else {
        selected.0
    };
    let [u, v] = [
        uv[0] * (w as f32 / m.rect[2] as f32),
        uv[1] * (h as f32 / m.rect[3] as f32),
    ];
    let tap = |a: i32, b: i32| {
        let axis = |v: i32, n: u32, mask| {
            if m.flags & mask == 0 {
                v.rem_euclid(n as i32) as u32
            } else {
                v.clamp(0, n as i32 - 1) as u32
            }
        };
        let off = (y + axis(b, h, 16)) as usize * side + (x + axis(a, w, 8)) as usize;
        std::array::from_fn(|i| {
            let q = f32::from(image[4 * off + i]) / 255.;
            if i == 3 {
                q
            } else if q <= 0.04045 {
                q / 12.92
            } else {
                ((q + 0.055) / 1.055).powf(2.4)
            }
        })
    };
    if m.flags & 4 == 0 {
        return tap(u.floor() as i32, v.floor() as i32);
    }
    let [a, b] = [u - 0.5, v - 0.5];
    let [i, j] = [a.floor() as i32, b.floor() as i32];
    let mix =
        |p: [f32; 4], q: [f32; 4], f: f32| std::array::from_fn(|k| p[k] * (1. - f) + q[k] * f);
    let line = |y| mix(tap(i, y), tap(i + 1, y), a - a.floor());
    mix(line(j), line(j + 1), b - b.floor())
}

#[test]
fn shared_chain_old_path_rejection_and_negative_repeat() {
    let base = [19; 32];
    let bytes = file(&base);
    let surface = HeldSurface::prepare(&synthetic(&base, 0), None, 256).unwrap();
    let materials = HeldMaterials::prepare(&surface).unwrap();
    let old = HeldMips::base_only(&materials).unwrap();
    assert_eq!(old.uploads().len(), 0);
    assert_eq!(old.records(), [MipRecord::default(); 2]);
    let mips = HeldMips::prepare(&surface, &materials, &bytes, &sha256(&bytes)).unwrap();
    let records = mips.records();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0], records[1]);
    assert_eq!(records[0].0, [2, 2, 0, 0]);
    assert_eq!(mips.uploads().len(), 2);
    let image = upload(&surface, &mips);
    let m = &materials.records()[0];
    let first = records[address(records[0], [2., 0., 0., 0.])];
    let last = records[address(records[1], [0., 0., 4., 0.])];
    assert_eq!(sample(&image, 256, m, first, [-0.25, 2.]), [0., 0., 1., 0.]);
    assert_eq!(sample(&image, 256, m, first, [4., -1.]), [1., 0., 0., 1.]);
    assert_eq!(sample(&image, 256, m, last, [0., 4.])[3], 128. / 255.);
    assert_eq!(sample(&image, 256, m, records[0], [0., 0.])[3], 19. / 255.);
    let other = file(&[20; 32]);
    assert_eq!(
        HeldMips::prepare(&surface, &materials, &other, &sha256(&other)).err(),
        Some(Error::Missing(0))
    );
    let mut wrong = bytes.clone();
    wrong[48] = 2;
    wrong[50] = 4;
    assert_eq!(
        HeldMips::prepare(&surface, &materials, &wrong, &sha256(&wrong)).err(),
        Some(Error::Surface(0))
    );
    assert_eq!(upload(&surface, &mips), image);
}

#[test]
fn point_clamp_preserves_edge_texels_and_requires_a_complete_chain() {
    let base: Vec<u8> = (0..32).collect();
    let surface = HeldSurface::prepare(&synthetic(&base, 1), None, 256).unwrap();
    let materials = HeldMaterials::prepare(&surface).unwrap();
    let mut bytes = file(&base);
    // Same pixels with a different addressing mode are not interchangeable.
    let prepare = |data: &[u8]| HeldMips::prepare(&surface, &materials, data, &sha256(data)).err();
    assert_eq!(prepare(&bytes), Some(Error::Surface(0)));
    for flags in [43, 51, 63] {
        bytes[52] = flags;
        assert_eq!(prepare(&bytes), Some(Error::Flags));
    }
    bytes[52] = 59;
    bytes[53] = 2;
    assert_eq!(prepare(&bytes), Some(Error::Dimensions));
    bytes[53] = 3;
    let mips = HeldMips::prepare(&surface, &materials, &bytes, &sha256(&bytes)).unwrap();
    let records = mips.records();
    let m = &materials.records()[0];
    assert_eq!(m.flags, 59);
    let image = upload(&surface, &mips);
    let at = |i, p| sample(&image, 256, m, records[i], p);
    // Check both axes at level zero, then the 2x1 and 1x1 levels.
    assert_eq!(at(0, [-0.25, -0.5])[3], 3. / 255.);
    assert_eq!(at(0, [4., 2.])[3], 31. / 255.);
    assert_eq!(at(2, [-0.25, 2.]), [1., 0., 0., 1.]);
    assert_eq!(at(2, [4., -1.]), [0., 0., 1., 0.]);
    assert_eq!(at(3, [4., -1.])[3], 128. / 255.);
    let mut single = bytes[..64].to_vec();
    single[48..54].copy_from_slice(&[1, 0, 1, 0, 59, 1]);
    single[60] = 0;
    assert_eq!(
        Pack::parse(&single, &sha256(&single)).err(),
        Some(Error::Dimensions)
    );
}

// Prefix every level with its dimensions and every occurrence with ID,
// node and chain length. Compare all bytes including unselected texels.
fn walk(
    surface: &HeldSurface,
    materials: &HeldMaterials,
    mips: &HeldMips<'_>,
    image: &[u8],
) -> Vec<u8> {
    let mut trace = Vec::new();
    let side = surface.side() as usize;
    for r in surface.ranges() {
        for p in surface.item(r.id).unwrap().parts {
            let i = p.material as usize;
            let [first, n, _, _] = mips.records()[i].0;
            let base = materials.records()[i].rect;
            trace.extend(r.id.to_le_bytes());
            trace.push(p.node);
            if base[2] == 0 {
                assert_eq!(n, 0);
                trace.push(0);
                continue;
            }
            trace.push((1 + n) as u8);
            for j in 0..=n {
                let [x, y, w, h] = if j == 0 {
                    base
                } else {
                    mips.records()[(first + j - 1) as usize].0
                };
                trace.extend((w as u16).to_le_bytes());
                trace.extend((h as u16).to_le_bytes());
                for row in y..y + h {
                    let a = (side * row as usize + x as usize) * 4;
                    trace.extend_from_slice(&image[a..a + w as usize * 4]);
                }
            }
        }
    }
    trace
}

fn gradients() -> Vec<[f32; 4]> {
    let mut values = vec![[0.; 4], [0., 0., 0., -512.]];
    for n in [1, 2, 4, 8, 16] {
        let v = n as f32;
        for q in [v - v / 1024., v, v + v / 1024.] {
            values.push(if n == 2 || n == 8 {
                [0., 0., -v, q]
            } else {
                [v, -q, 0., 0.]
            });
        }
    }
    values
}

fn compare(
    surface: &HeldSurface,
    materials: &HeldMaterials,
    mips: &HeldMips<'_>,
    image: &[u8],
    mut oracle: &[u8],
) {
    let side = surface.side() as usize;
    let mut seen = vec![false; materials.records().len()];
    let (mut samples, mut cuts, mut choices, mut reduced) = (0, 0, 0, 0);
    let mut peak = 0.;
    let mut worst = (0, 0, 0, 0, 0);
    let gradients = gradients();
    for r in surface.ranges() {
        for p in surface.item(r.id).unwrap().parts {
            let i = p.material as usize;
            let m = &materials.records()[i];
            if seen[i] || m.rect[2] == 0 {
                continue;
            }
            seen[i] = true;
            assert_eq!(m.color, [1.; 4]);
            let header = mips.records()[i];
            for (step, &g) in gradients.iter().enumerate() {
                let index = address(header, g);
                let level = if index == 0 {
                    0
                } else {
                    index + 1 - header.0[0] as usize
                };
                let selected = mips.records()[index];
                assert_eq!(u16::from_le_bytes([oracle[0], oracle[1]]), r.id);
                assert_eq!((oracle[2], usize::from(oracle[3])), (p.node, level));
                choices += 1;
                reduced += usize::from(level > 0);
                let (block, next) = oracle[4..].split_at(49 * 33);
                oracle = next;
                let (rgba, clip) = block.split_at(49 * 32);
                let axis = |n: u32| {
                    let w = n as f32;
                    [-0.125, 0., 0.125, 0.375 * w, w - 0.125, w, w + 0.125]
                };
                for (j, &expected) in clip.iter().enumerate() {
                    let uv = [axis(m.rect[2])[j % 7], axis(m.rect[3])[j / 7]];
                    let result = sample(image, side, m, selected, uv);
                    let discard = m.family != 0 && m.mode == 1 && result[3] < m.cutoff;
                    assert_eq!(u8::from(discard), expected);
                    cuts += usize::from(discard);
                    samples += 1;
                    for (k, c) in result.into_iter().enumerate() {
                        let start = (j * 4 + k) * 8;
                        let want = f64::from_le_bytes(rgba[start..start + 8].try_into().unwrap());
                        let delta = (f64::from(c) - want).abs();
                        assert!(
                            delta <= 2e-6,
                            "{} {} {step} {uv:?} {k} {want} vs {c}",
                            r.id,
                            p.node
                        );
                        if delta > peak {
                            peak = delta;
                            worst = (r.id, p.node, step, j, k);
                        }
                    }
                }
            }
        }
    }
    assert!(oracle.is_empty());
    assert_eq!((choices, reduced, samples, cuts), (1972, 1335, 96628, 8024));
    println!(
        "side={side} choices={choices} reduced={reduced} samples={samples} cuts={cuts} peak={peak:e} worst={worst:?}"
    );
}

#[test]
#[ignore = "requires local GPU054_INDEX, GPU054_PACK and GPU054_REFERENCE"]
fn local_mip_reference() {
    let index = std::env::var_os("GPU054_INDEX").expect("GPU054_INDEX");
    let bank = HeldBank::load(
        Path::new(&index),
        "f17ac8456f938e6ca10358fcc1a65a5e0179a2e8f7dd0d0ef9c517ac5b677b3b",
        None,
    )
    .unwrap();
    let pack = fs::read(std::env::var_os("GPU054_PACK").expect("GPU054_PACK")).unwrap();
    let pin = "153951210145c93f9b53b2594a9d56b7926cd01bb4bcca2a13dfc2eae9a45576";
    let oracle = fs::read(std::env::var_os("GPU054_REFERENCE").expect("GPU054_REFERENCE")).unwrap();
    assert_eq!(
        sha256(&oracle),
        "d4f98f1ec608dfec6ce1407101f35f93ea8322d6ad7bd86caf20144e1e3884bc"
    );
    assert_eq!(&oracle[..8], b"HELD054A");
    for side in [256, 512] {
        let surface = HeldSurface::prepare(&bank, None, side).unwrap();
        let table = HeldMaterials::prepare(&surface).unwrap();
        let mips = HeldMips::prepare(&surface, &table, &pack, pin).unwrap();
        assert_eq!((surface.ranges().len(), table.records().len()), (169, 136));
        assert_eq!(mips.uploads().len(), 115);
        assert_eq!(mips.uploads().map(|u| u.rgba.len()).sum::<usize>(), 6652);
        assert_eq!(size_of_val(mips.records()), 4016);
        let bottom = mips.uploads().map(|u| u.rect[1] + u.rect[3]).max().unwrap();
        let retained =
            size_of_val(&mips) + mips.records.capacity() * 16 + mips.offsets.capacity() * 4;
        println!("rows={bottom} retained={retained} bytes excluding borrowed pack");
        let image = upload(&surface, &mips);
        let raw = walk(&surface, &table, &mips, &image);
        assert_eq!(raw.len(), 1963840);
        assert_eq!(
            sha256(&raw),
            "7fb90719b42e87c6a573b1a71736b41f06544dbc868b2274df65cca66338c81c"
        );
        compare(&surface, &table, &mips, &image, &oracle[8..]);
        let can = HeldSurface::prepare(&bank, Some(&[13]), side).unwrap();
        let small = HeldMaterials::prepare(&can).unwrap();
        let subset = HeldMips::prepare(&can, &small, &pack, pin).unwrap();
        assert_eq!(subset.uploads().len(), 5);
        assert_eq!(subset.uploads().map(|u| u.rgba.len()).sum::<usize>(), 1364);
        assert_eq!(subset.records()[0].0[1], 5);
        assert_eq!(subset.records()[1], MipRecord::default());
        assert_eq!(
            HeldMips::prepare(&can, &table, &pack, pin).err(),
            Some(Error::Header)
        );
    }
}

#[test]
#[ignore = "requires NATIVE_PLATE_BUNDLE pointing to the local CONTENT-060 bundle"]
fn local_plate_mip_reference() {
    let dir = std::path::PathBuf::from(std::env::var_os("NATIVE_PLATE_BUNDLE").unwrap());
    let bank = HeldBank::load(
        &dir.join("held.json"),
        "998d54cb5b6c5a81461bae572cfbeac2ff840993525b2f487ca09c0ff3be00e5",
        None,
    )
    .unwrap();
    let pack = fs::read(dir.join("levels.bin")).unwrap();
    let surface = HeldSurface::prepare(&bank, None, 512).unwrap();
    let materials = HeldMaterials::prepare(&surface).unwrap();
    let mips = HeldMips::prepare(
        &surface,
        &materials,
        &pack,
        "3871f9f9cac68b1b675b5f204e8c6564d9266f31eb4beb514fc91d375ecf12e8",
    )
    .unwrap();
    let image = upload(&surface, &mips);
    let [m] = materials.records() else {
        panic!("expected the held plate material")
    };
    assert_eq!((m.flags, m.family, m.mode, m.cutoff), (59, 46, 1, 0.5));
    assert_eq!(mips.records()[0].0, [1, 6, 0, 0]);
    let mut at = 64;
    for (i, &record) in mips.records().iter().enumerate() {
        let [x, y, w, h] = if i == 0 { m.rect } else { record.0 };
        assert_eq!((w, h), (64 >> i, 64 >> i));
        let mut bytes = Vec::new();
        for row in y..y + h {
            let from = 4 * (row * 512 + x) as usize;
            bytes.extend_from_slice(&image[from..from + 4 * w as usize]);
        }
        if i == 0 {
            assert_eq!(
                sha256(&bytes),
                "a8adff4cd882842f1f3be5b2e41541cb83f5b638a68452494018fadc1511f142"
            );
        } else {
            assert_eq!(bytes, pack[at..at + bytes.len()]);
            at += bytes.len();
        }
        let edge = |uv| sample(&image, 512, m, record, uv);
        assert_eq!(edge([-0.25, 64.]), edge([0., 63.99]));
        assert_eq!(edge([64., -0.25]), edge([63.99, 0.]));
    }
    assert_eq!(at, pack.len());
}
