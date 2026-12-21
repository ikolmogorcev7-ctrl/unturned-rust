use super::super::held_upload::Levels;
use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;

#[test]
fn layout_and_bounds() {
    assert_eq!((size_of::<Address>(), align_of::<Address>()), (16, 16));
    assert_eq!(size_of::<MipRecord>(), 16);
    assert_eq!(
        HeldChannels::default().retained_bytes(),
        size_of::<HeldChannels>()
    );
    assert!(serde_json::from_str::<List<u8, 4>>("[1,2,3,4]").is_ok());
    assert!(serde_json::from_str::<List<u8, 4>>("[1,2,3,4,5]").is_err());
    assert!(serde_json::from_str::<Table<u8, 1>>(r#"{"a":1,"b":2}"#).is_err());
    assert!(serde_json::from_str::<Table<u8, 2>>(r#"{"a":1,"a":2}"#).is_err());
}

fn terms(metal: Channel<'_>, glow: Channel<'_>, uv: [f32; 2], rho: f32, e: [f32; 3]) -> [f32; 7] {
    let Sample::MetallicGloss {
        metallic: m,
        smoothness: a,
    } = metal.sample_squared(uv, rho, e).unwrap()
    else {
        panic!()
    };
    let Sample::Emission([r, g, b]) = glow.sample_squared(uv, rho, e).unwrap() else {
        panic!()
    };
    [m, a, 0.96 * (1. - m), 0.04 * (1. - m), r, g, b]
}

#[test]
#[ignore = "local GPU-059 receipt, controls and matching GPU060_HELD directory"]
fn local_controls() {
    let root = PathBuf::from(std::env::var_os("GPU060_BUNDLE").expect("GPU060_BUNDLE"));
    let held = PathBuf::from(std::env::var_os("GPU060_HELD").expect("GPU060_HELD"));
    let pin = "19cb9769fde4781eef20760152c62440482bf57924e6c8a618d3265ef5206167";
    let levels = fs::read(held.join("levels.bin")).unwrap();
    let gen_id = Generation {
        held_sha256: "0e89c15afd6dad4a0705036fa4970374ff2cf873aea2249e8b802663cb3aa60f",
        levels_sha256: "ccfd2392bac073ad9428da557d360cd9e55e4c039e2b9cab00cc6252618a9fb4",
        levels: &levels,
    };
    let bank = HeldBank::load(&held.join("held.json"), gen_id.held_sha256, None).unwrap();
    let prepare = |ids: Option<&[u16]>| {
        HeldUpload::prepare(
            &bank,
            ids,
            512,
            Levels::Packed {
                bytes: &levels,
                sha256: gen_id.levels_sha256,
            },
        )
        .unwrap()
    };
    let up = prepare(None);
    let r = read(&root.join("receipt.json"), None, RECEIPT_BYTES, pin).unwrap();
    let receipt: Receipt = serde_json::from_slice(&r).unwrap();
    let raw = receipt
        .index
        .read(&root, "index.json", INDEX_BYTES)
        .unwrap();
    let index: Index = serde_json::from_slice(&raw).unwrap();
    // Capacity totals at validation, excluding the existing inputs, stack,
    // small transient strings, allocator overhead and this oracle.
    let rows = receipt
        .coverage
        .read(&root, "coverage.json", COVERAGE_BYTES)
        .unwrap();
    let cov: Coverage = serde_json::from_slice(&rows).unwrap();
    fn heap<T, const N: usize>(v: &List<T, N>) -> usize {
        v.0.capacity() * size_of::<T>()
    }
    let input_caps = r.capacity() + raw.capacity() + rows.capacity() + receipt.maps.bytes;
    let index_caps = heap(&index.maps)
        + heap(&index.bindings)
        + index
            .maps
            .iter()
            .map(|m| heap(m.levels.as_ref().unwrap()))
            .sum::<usize>()
        + index
            .bindings
            .iter()
            .map(|b| heap(&b.actions) + heap(&b.read_in))
            .sum::<usize>();
    let cov_caps = heap(&cov.items.0)
        + heap(&cov.materials.0)
        + cov
            .items
            .0
            .iter()
            .map(|(_, i)| heap(&i.links) + heap(&i.actions))
            .sum::<usize>()
        + cov
            .materials
            .0
            .iter()
            .map(|(_, m)| heap(&m.extra.0) + heap(&m.keys))
            .sum::<usize>();
    println!(
        "GPU060 input_caps={input_caps} index_caps={index_caps} coverage_caps={cov_caps} chain={}",
        index.main_reference.bytes
    );
    let target = index.bindings[1].placed(index.main_reference.level0.unwrap());
    let load = |upload: &HeldUpload, targets: &[Placed<'_>]| {
        HeldChannels::load(Some((&root, pin)), gen_id, &bank, upload, targets).unwrap()
    };
    let page = load(&up, &[target]);
    assert_eq!(page.size(), [96, 128]);
    assert_eq!((page.rgba().len(), page.rects().len()), (49152, 14));
    let active: Vec<_> = up
        .ranges()
        .iter()
        .filter_map(|r| {
            let first = r.first_part as usize;
            let part = up.parts()[first..first + r.part_count as usize]
                .iter()
                .find(|p| page.held(p.material).is_some())?;
            Some((r.id, part.material))
        })
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].0, 1928);
    let metal = page.held(active[0].1).unwrap();
    let glow = page.placed(0).unwrap();
    assert_eq!(metal.words(), [0, 6, 63, 1]);
    assert_eq!(glow.words(), [7, 6, 59, 2]);
    for _ in 0..2 {
        let copy = load(&up, &[target]);
        assert_eq!(copy.rgba(), page.rgba());
        assert_eq!(copy.rects(), page.rects());
        assert_eq!(copy.held, page.held);
        assert_eq!(copy.placed, page.placed);
        assert_eq!(copy.retained_bytes(), page.retained_bytes());
    }
    let small = prepare(Some(&[13, 115, 1708]));
    let empty = load(&small, &[]);
    assert_eq!(empty.retained_bytes(), size_of::<HeldChannels>());
    let placed = load(&small, &[target]);
    assert_eq!(placed.size(), [96, 64]);
    assert_eq!(placed.placed(0).unwrap().words(), [0, 6, 59, 2]);
    let single = load(&prepare(Some(&[1928])), &[]);
    assert_eq!(single.held(0).unwrap().words(), metal.words());
    assert_eq!(single.rgba(), &page.rgba()[..24576]);

    // The local oracle supplies its own emission hypothesis. No baked gain.
    #[derive(Deserialize)]
    struct Controls {
        checks: Vec<Case>,
        summary: Summary,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Summary {
        emission_uniform_linear_hypothesis: [f32; 3],
        mip_thresholds: Vec<(f32, usize)>,
    }
    #[derive(Deserialize)]
    struct Case {
        level: usize,
        uv: [f32; 2],
        terms: [f64; 7],
    }
    let expected = receipt
        .controls
        .read(&root, "controls.json", COVERAGE_BYTES)
        .unwrap();
    let Controls { checks, summary } = serde_json::from_slice(&expected).unwrap();
    let e = summary.emission_uniform_linear_hypothesis;
    let rho = |n: usize| {
        if n == 0 {
            0.
        } else {
            (2 << ((n - 1) * 2)) as f32
        }
    };
    let mut peak = 0f64;
    let mut worst = (0, 0);
    let mut cases = 0;
    let mut compare = |got: [f32; 7], want: [f64; 7]| {
        for (i, (a, b)) in got.into_iter().zip(want).enumerate() {
            let err = (f64::from(a) - b).abs();
            if err > peak {
                peak = err;
                worst = (cases, i)
            }
            assert!(err <= 2e-6, "case={cases} lane={i} actual={a} expected={b}");
        }
        cases += 1;
    };
    assert_eq!(checks.len(), 669);
    for c in &checks {
        compare(
            terms(metal, glow, c.uv.map(|v| v * 64.), rho(c.level), e),
            c.terms,
        );
    }
    // GPU-059 omits the 5461 center rows from its JSON. Independently
    // reconstruct them from authenticated source bytes without atlas offsets.
    let payload = receipt.maps.read(&root, "maps.bin", MAP_BYTES).unwrap();
    let decode = |i: usize| {
        let v = f64::from(payload[i]) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let mut px = 0;
    for l in 0..7 {
        let side = 64 >> l;
        for y in 0..side {
            for x in 0..side {
                let uv = [x, y].map(|v| (v as f32 + 0.5) * (1 << l) as f32);
                let m = decode(4 * px);
                let a = f64::from(payload[4 * px + 3]) / 255.;
                let [r, g, b] =
                    std::array::from_fn(|i| decode(21844 + px * 3 + i) * f64::from(e[i]));
                compare(
                    terms(metal, glow, uv, rho(l), e),
                    [m, a, 0.96 * (1. - m), 0.04 * (1. - m), r, g, b],
                );
                px += 1;
            }
        }
    }
    assert_eq!(cases, 6130);
    assert_eq!(summary.mip_thresholds.len(), 18);
    for (v, level) in summary.mip_thresholds {
        for uv in [[59.5, 62.5], [21., 24.75]] {
            assert_eq!(
                terms(metal, glow, uv, v, e),
                terms(metal, glow, uv, rho(level), e)
            );
        }
    }
    println!(
        "GPU060 slots={} retained={} empty={} held={} placed={} active={active:?} cases={cases} peak={peak:e} worst={worst:?} rgba_sha256={}",
        up.materials().len(),
        page.retained_bytes(),
        empty.retained_bytes(),
        single.retained_bytes(),
        placed.retained_bytes(),
        sha256(page.rgba())
    );
}
// An authored two-level scene. The model uses a different asset, ID, path,
// dimensions and colors from the offline kit. No original files are needed.
fn id(n: u32) -> String {
    format!("{n:032x}")
}
fn encoded(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}
fn bank(root: &Path) -> (HeldBank, Vec<u8>, String) {
    let top = [10; 16];
    let hash = sha256(&top);
    let mut doc = json!({"schema":1,"tick_rate":60,"catalog_sha256":hash,"clips":{},"textures":{},"materials":{},"models":{},"meshes":{},
    "items":[{"id":42,"kind":"Item","type":"Synthetic","model":id(2),"hook":"RightHook","guid":id(1),
    "inertia":false,"instance_name":"42","animation_source":id(9),"animation_path_id":"101","actions":[]}]});
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let mesh = json!({"vertices":[[1,0,0],[0,1,0],[0,0,1]],"indices":[0,1,2],"uv":[[0,0],[1,0],[0,1]],"colors_unorm8":null});
    let model = json!({"nodes":[
        {"name":"Item","parent":null,"t":[0,0,0],"r":[0,0,q,q],"s":[1,1,1],"mesh":null,"material":null,"lod":null,"threshold":null,"particle_anchor":false},
        {"name":"Ring","parent":0,"t":[0,0,0],"r":[0,0,0,1],"s":[1,1,1],"mesh":id(3),"material":id(4),"lod":0,"threshold":0.5,"particle_anchor":false}],
        "empty_lod_slots":0});
    for (group, key, ext, data) in [
        ("textures", 5, "rgba", top.to_vec()),
        ("meshes", 3, "json", encoded(&mesh)),
        ("models", 2, "json", encoded(&model)),
    ] {
        let file = format!("{group}/{}.{ext}", id(key));
        fs::create_dir(root.join(group)).unwrap();
        fs::write(root.join(&file), &data).unwrap();
        doc[group][id(key)] =
            json!({"bytes":data.len(),"sha256":sha256(&data),"file":file,"source_sha256":hash});
    }
    doc["models"][id(2)]["path_id"] = json!("2");
    let tex = json!({"width":2,"height":2,"sRGBTexture":1,"filterMode":0,"wrapU":1,"wrapV":1,"enableMipMap":1});
    doc["textures"][id(5)]
        .as_object_mut()
        .unwrap()
        .extend(tex.as_object().unwrap().clone());
    doc["materials"][id(4)] = json!({"texture":id(5),"color":[1,1,1,1],"scale":[1,1],"offset":[0,0],"mode":1,"cutoff":0.5,"source_sha256":hash,
      "shader":"{fileID: 46, guid: 0000000000000000f000000000000000, type: 0}"});
    let bytes = encoded(&doc);
    let file = root.join("held.json");
    fs::write(&file, &bytes).unwrap();
    let pin = sha256(&bytes);
    let mut levels = b"HMIP054A".to_vec();
    levels.extend([1, 0, 0, 0, 0, 0, 0, 0]);
    levels.extend(
        (0..64)
            .step_by(2)
            .map(|p| u8::from_str_radix(&hash[p..p + 2], 16).unwrap()),
    );
    levels.extend([2, 0, 2, 0, 59, 2, 0, 0, 0, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]);
    (HeldBank::load(&file, &pin, None).unwrap(), levels, pin)
}
struct Fixture {
    root: tempfile::TempDir,
    bank: HeldBank,
    upload: HeldUpload,
    held: String,
    levels: Vec<u8>,
    levels_hash: String,
    coverage: Value,
    index: Value,
    raw: Vec<u8>,
    placed_model: String,
    asset: String,
    mesh: String,
    placed_material: String,
    top: String,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (bank, levels, held) = bank(root.path());
        let levels_hash = sha256(&levels);
        let upload = HeldUpload::prepare(
            &bank,
            None,
            256,
            Levels::Packed {
                bytes: &levels,
                sha256: &levels_hash,
            },
        )
        .unwrap();
        let top = sha256(&[10; 16]);
        let chain = sha256(&[&[10; 16][..], &[1, 2, 3, 4]].concat());
        let black = json!({"r":0,"g":0,"b":0,"a":1});
        let keys = ["_ALPHATEST_ON", "_METALLICGLOSSMAP"];
        let coverage = json!({"items":{"42":{"asset":id(1),"model":id(2),"root":"2","source":"a/item.prefab","actions":[],
            "links":[{"node":1,"mesh":id(3),"material":id(4),"renderer":"7","path":"Item/Ring","lod":0}]}},
            "materials":{(id(4)):{"id":"4","main":"5","keys":keys,"source_sha256":top,"shader_id":"-4850512016903265157",
            "emissionStored":black,"specularStored":black,"extra":{"_MetallicGlossMap":"11"}}}});
        let binding = json!({"item":42,"asset":id(1),"model":id(2),"root":"2","prefab":"a/item.prefab","path":"Item/Ring","role":"held","renderer":"7",
            "mesh":id(3),"meshId":"3","material":id(4),"materialId":"4","lod":0,"threshold":0.5,"source":top,"cabMaterial":top,
            "shaderId":"-4850512016903265157","shaderSha":"641e48371d42338ae653ef61ecca6f86dde1c9820b22536873e4d1a720144178",
            "property":"_MetallicGlossMap","keywords":keys,"map":0,"condition":"held","actions":[],"readIn":["FORWARD","FORWARD_DELTA","DEFERRED"],
            "cutoff":0.5,"glossiness":0,"glossScale":1,"uvSource":"_MainTex_ST","specularStored":black,"emissionStored":black});
        let mut placed = binding.clone();
        let props = json!({"role":"placed","model":id(6),"material":id(8),"materialId":"8","root":"6","renderer":"9","prefab":"a/placed.prefab",
            "path":"Placed/Ring","condition":"placed","property":"_EmissionMap","keywords":["_ALPHATEST_ON","_EMISSION"],"map":1,
            "shaderId":"2648795551334219967","shaderSha":"9a4ab7bb4d73cf790077bdf6f4ec500bd0b27ff231e48503f32ea0ec8b865487",
            "readIn":["FORWARD","DEFERRED"],"emissionStored":{"r":3,"g":4,"b":5,"a":1}});
        placed
            .as_object_mut()
            .unwrap()
            .extend(props.as_object().unwrap().clone());
        let raw = vec![
            0, 255, 255, 0, 255, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 128, 0, 0, 10, 255, 0,
            0, 0, 255, 0, 0, 0, 255, 0, 128, 10, 255, 255, 255,
        ];
        let image = |t: u32, fmt: usize, hash: &str| {
            json!({"textureGuid":id(t),"texture":t.to_string(),"dimensions":[2,2],"count":2,
          "settings":{"m_Aniso":1,"m_FilterMode":u8::from(t==11),"m_MipBias":0,"m_WrapU":1,"m_WrapV":1,"m_WrapW":1},
          "formatId":fmt,"format":if fmt==4{"RGBA8"}else{"RGB8"},"rgb":"sRGB","alpha":if fmt==4{"linear"}else{"absent"},
          "storedST":[1,1,0,0],"bytes":fmt*5,"streamOffset":0,"sha256":hash})
        };
        let mut main = image(5, 4, &chain);
        for (k, v) in [
            ("tailBytes", json!(4)),
            ("tailOffset", json!(64)),
            ("level0", json!(top)),
            ("flags", json!(59)),
            ("chain", json!(chain)),
        ] {
            main[k] = v;
        }
        let map = |t, f: usize, o: usize| {
            let mut m = image(t, f, &sha256(&raw[o..o + 5 * f]));
            m["levels"] = json!([{"level":0,"width":2,"height":2,"bytes":4*f,"offset":o,"resS":0,"sha256":sha256(&raw[o..o+4*f])},
               {"level":1,"width":1,"height":1,"bytes":f,"offset":o+4*f,"resS":4*f,"sha256":sha256(&raw[o+4*f..o+5*f])}]);
            m
        };
        let index = json!({"schema":1,"driver":"material-059","file":"maps.bin","format":"raw consecutive mip levels, y=0 at v=0, no padding, byte offsets from maps.bin start",
         "coverage":sha256(&encoded(&coverage)),"levels":levels_hash,"held":held,"bytes":raw.len(),"sha256":sha256(&raw),
         "mainReference":main,"maps":[map(11,4,0),map(12,3,20)],"bindings":[binding,placed]});
        Self {
            root,
            bank,
            upload,
            held,
            levels,
            levels_hash,
            index,
            coverage,
            raw,
            placed_model: id(6),
            asset: id(1),
            mesh: id(3),
            placed_material: id(8),
            top,
        }
    }
    fn target(&self) -> Placed<'_> {
        Placed {
            asset: &self.asset,
            model: &self.placed_model,
            path: "Placed/Ring",
            mesh: &self.mesh,
            material: &self.placed_material,
            source_sha256: &self.top,
            main_level0_sha256: &self.top,
        }
    }
    fn generation(&self) -> Generation<'_> {
        Generation {
            held_sha256: &self.held,
            levels_sha256: &self.levels_hash,
            levels: &self.levels,
        }
    }
    fn write(&self) -> String {
        let mut receipt = json!({});
        for (key, data) in [
            ("controls.json", b"offline".to_vec()),
            ("maps.bin", self.raw.clone()),
            ("index.json", encoded(&self.index)),
            ("coverage.json", encoded(&self.coverage)),
        ] {
            receipt[key] = json!({"bytes":data.len(),"sha256":sha256(&data)});
            fs::write(self.root.path().join(key), data).unwrap();
        }
        let bytes = encoded(&receipt);
        fs::write(self.root.path().join("receipt.json"), &bytes).unwrap();
        sha256(&bytes)
    }
    fn load(&self, pin: &str) -> Result<HeldChannels> {
        HeldChannels::load(
            Some((self.root.path(), pin)),
            self.generation(),
            &self.bank,
            &self.upload,
            &[self.target()],
        )
    }
}

#[test]
fn both_channels_and_exact_sampling() {
    let f = Fixture::new();
    let pin = f.write();
    let page = f.load(&pin).unwrap();
    assert_eq!(page.size(), [3, 4]);
    assert_eq!(
        page.rects(),
        &[
            MipRecord([0, 0, 2, 2]),
            MipRecord([2, 0, 1, 1]),
            MipRecord([0, 2, 2, 2]),
            MipRecord([2, 2, 1, 1])
        ]
    );
    let m = page.held(0).unwrap();
    let e = page.placed(0).unwrap();
    assert_eq!(m.words(), [0, 1, 63, 1]);
    assert_eq!(e.words(), [2, 1, 59, 2]);
    assert!(page.held(1).is_none() && page.placed(1).is_none());
    let zero = [0.; 2];
    let fetch = |c: Channel<'_>, uv| c.sample(uv, zero, zero, [0.25, 2., 4.]).unwrap();
    assert_eq!(fetch(e, [1., 0.]), Sample::Emission([0., 2., 0.]));
    assert_eq!(
        fetch(e, [1f32.next_down(), 0.]),
        Sample::Emission([0.25, 0., 0.])
    );
    assert_eq!(fetch(e, [-50., 40.]), Sample::Emission([0., 0., 4.]));
    assert_eq!(
        fetch(m, [1., 1.]),
        Sample::MetallicGloss {
            metallic: 0.5,
            smoothness: 0.5
        }
    );
    assert_eq!(
        fetch(m, [0., -50.]),
        Sample::MetallicGloss {
            metallic: 0.,
            smoothness: 0.
        }
    );
    assert_eq!(
        fetch(m, [2., 3.]),
        Sample::MetallicGloss {
            metallic: 1.,
            smoothness: 0.
        }
    );
    let low = fetch(m, [0., 0.]);
    assert_eq!(
        m.sample_squared(zero, 2f32.next_down(), [1.; 3]).unwrap(),
        low
    );
    let hi = m.sample(zero, zero, [1., 1.], [1.; 3]).unwrap();
    let Sample::MetallicGloss {
        metallic,
        smoothness,
    } = hi
    else {
        panic!()
    };
    assert!((metallic - 0.2158605).abs() < 2e-6);
    assert_eq!(smoothness, 10. / 255.);
    assert_eq!(m.sample([100.; 2], [99., 0.], zero, [0.; 3]).unwrap(), hi);
    assert_eq!(
        e.sample(zero, [1., 1.], zero, [0.3, 1., 7.]).unwrap(),
        Sample::Emission([0.3, 1., 7.])
    );
    assert_eq!(
        e.sample(zero, zero, zero, [0.; 3]).unwrap(),
        Sample::Emission([0.; 3])
    );
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(m.sample([bad, 0.], zero, zero, [1.; 3]).is_err());
        assert!(m.sample(zero, zero, [bad, 0.], [1.; 3]).is_err());
        assert!(e.sample(zero, zero, zero, [bad; 3]).is_err());
    }
    assert!(m.sample(zero, [f32::MAX; 2], zero, [1.; 3]).is_err());
    assert!(e.sample(zero, zero, zero, [-1.; 3]).is_err());
}

#[test]
fn optional_and_shared_placement() {
    let f = Fixture::new();
    let empty = HeldChannels::load(None, f.generation(), &f.bank, &f.upload, &[]).unwrap();
    assert_eq!(empty.size(), [0; 2]);
    assert!(empty.rgba().is_empty() && empty.rects().is_empty());
    assert!(empty.held(0).is_none());
    let pin = f.write();
    let source = Some((f.root.path(), pin.as_str()));
    let load = |targets: &[Placed<'_>]| {
        HeldChannels::load(source, f.generation(), &f.bank, &f.upload, targets)
    };
    let page = load(&[f.target(); MAX_BINDINGS]).unwrap();
    assert_eq!(
        page.placed(0).unwrap().words(),
        page.placed(MAX_BINDINGS - 1).unwrap().words()
    );
    assert_eq!(page.rgba().len(), 48);
    assert_eq!(load(&[]).unwrap().rgba().len(), 24);
    assert!(load(&[f.target(); MAX_BINDINGS + 1]).is_err());
    assert!(
        load(&[Placed {
            material: &id(4),
            ..f.target()
        }])
        .is_err()
    );
    assert!(
        load(&[Placed {
            path: "Dropped/Ring",
            ..f.target()
        }])
        .is_err()
    );
    assert!(
        load(&[Placed {
            source_sha256: "unknown",
            ..f.target()
        }])
        .is_err()
    );
    let base = HeldUpload::prepare(&f.bank, None, 256, Levels::BaseOnly).unwrap();
    assert!(HeldChannels::load(source, f.generation(), &f.bank, &base, &[]).is_err());
}

#[test]
fn damaged_inputs_do_not_replace_live_page() {
    let mut f = Fixture::new();
    let pin = f.write();
    let page = f.load(&pin).unwrap();
    let before = sha256(page.rgba());
    assert!(matches!(f.load(&"1".repeat(64)), Err(Error::Digest)));
    let dir = f.root.path();
    // The test-only controls are not an installation input.
    fs::remove_file(dir.join("controls.json")).unwrap();
    assert!(f.load(&pin).is_ok());
    for name in ["index.json", "coverage.json", "maps.bin"] {
        let path = dir.join(name);
        let data = fs::read(&path).unwrap();
        let mut bad = data.clone();
        bad[0] ^= 1;
        fs::write(&path, &bad).unwrap();
        assert!(matches!(f.load(&pin), Err(Error::Digest)));
        bad.push(0);
        fs::write(&path, &bad).unwrap();
        assert!(matches!(f.load(&pin), Err(Error::Limit)));
        fs::write(&path, &data[..data.len() - 1]).unwrap();
        assert!(matches!(f.load(&pin), Err(Error::Limit)));
        fs::write(&path, data).unwrap();
    }
    f.levels[65] ^= 1;
    assert!(matches!(f.load(&pin), Err(Error::Generation)));
    f.levels[65] ^= 1;
    f.held.clear();
    assert!(matches!(f.load(&pin), Err(Error::Generation)));
    assert_eq!(sha256(page.rgba()), before);
    assert!(page.placed(0).is_some());
}

#[test]
fn reject_resigned_layouts_and_variants() {
    let mut f = Fixture::new();
    let change = [
        ("/maps/0/dimensions", json!([512, 1])),
        ("/maps/1/dimensions", json!([0, 2])),
        ("/maps/0/streamOffset", json!(u64::MAX)),
        ("/mainReference/tailBytes", json!(0)),
        ("/bindings/0/map", json!(2)),
        ("/maps/1/texture", json!("11")),
        ("/schema", json!(0)),
        ("/file", json!("../maps.bin")),
        ("/maps/0/formatId", json!(3)),
        ("/maps/0/rgb", json!("linear")),
        ("/maps/0/alpha", json!("sRGB")),
        ("/maps/0/count", json!(3)),
        ("/maps/0/dimensions", json!([3, 2])),
        ("/maps/0/storedST", json!([1, 1, 0, 1])),
        ("/maps/0/settings/m_FilterMode", json!(0)),
        ("/maps/1/settings/m_WrapU", json!(0)),
        ("/maps/1/settings/m_MipBias", json!(1)),
        ("/maps/0/levels/0/width", json!(0)),
        ("/maps/0/levels/1/resS", json!(3)),
        ("/maps/0/levels/1/offset", json!(usize::MAX)),
        ("/maps/1/levels/0/offset", json!(19)),
        ("/maps/1/levels/1/bytes", json!(4)),
        ("/maps/1/levels/1/sha256", json!(f.top)),
        ("/mainReference/tailOffset", json!(63)),
        ("/mainReference/flags", json!(35)),
        ("/mainReference/chain", json!(f.top)),
        ("/bindings/1/role", json!("held")),
        ("/bindings/0/item", json!(99)),
        ("/bindings/1/map", json!(0)),
        ("/bindings/0/path", json!("Item/../Ring")),
        ("/bindings/0/renderer", json!("98")),
        ("/bindings/0/source", json!("1".repeat(64))),
        ("/bindings/0/cutoff", json!(0.7)),
        ("/bindings/0/keywords/1", json!("_EMISSION")),
        ("/bindings/0/glossScale", json!(2)),
        ("/bindings/1/shaderSha", json!(f.top)),
        ("/bindings/1/readIn/1", json!("FORWARD_DELTA")),
        ("/bindings/1/uvSource", json!("_EmissionMap_ST")),
        ("/bindings/0/mesh", json!(id(9))),
    ];
    for (path, bad) in change {
        let v = f.index.pointer_mut(path).unwrap();
        let old = std::mem::replace(v, bad);
        assert!(f.load(&f.write()).is_err(), "accepted {path}");
        *f.index.pointer_mut(path).unwrap() = old;
    }
    f.coverage["items"]["42"]["links"][0]["node"] = json!(2);
    f.index["coverage"] = json!(sha256(&encoded(&f.coverage)));
    assert!(matches!(f.load(&f.write()), Err(Error::Binding)));
}

#[test]
fn reject_paths_counts_and_over_budget_reads() {
    for s in [
        "", "..", "/a", "a//b", "a/..", "a/./b", r"a\b", "x:stream", "a/dir.",
    ] {
        assert!(!path_ok(s));
    }
    for s in ["0", "-0", "01", "+1", "-01", "1e3", "9223372036854775808"] {
        assert!(!pid(s));
    }
    let f = Fixture::new();
    let path = f.root.path().join("receipt.json");
    fs::File::create(&path)
        .unwrap()
        .set_len(RECEIPT_BYTES as u64 + 1)
        .unwrap();
    assert!(matches!(f.load(""), Err(Error::Limit)));
    let mut receipt: Value = serde_json::from_slice(&{
        f.write();
        fs::read(&path).unwrap()
    })
    .unwrap();
    receipt["maps.bin"]["bytes"] = json!(MAP_BYTES + 1);
    let bytes = encoded(&receipt);
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(f.load(&sha256(&bytes)), Err(Error::Limit)));
    let original = f.write();
    assert!(f.load(&original).is_ok());
    fs::remove_file(f.root.path().join("maps.bin")).unwrap();
    fs::create_dir(f.root.path().join("maps.bin")).unwrap();
    assert!(matches!(f.load(&original), Err(Error::Path)));
}

#[test]
fn narrow_chains_and_exact_page_limit() {
    let f = Fixture::new();
    for (dims, expected) in [([1usize, 256], [2, 512]), ([256, 1], [384, 16])] {
        // Three independent chains. The first pair fits, even at the last
        // row. The third tall one would exceed the page.
        let mut main = f.index["mainReference"].clone();
        main["dimensions"] = json!(dims);
        let doc = encoded(&main);
        let base: Image = serde_json::from_slice(&doc).unwrap();
        let mut bytes = Vec::new();
        let mut maps = Vec::new();
        for k in 0..3 {
            let mut m = f.index["maps"][0].clone();
            let start = bytes.len();
            let mut levels = Vec::new();
            for level in 0..9 {
                let [width, height] = dims.map(|x| (x >> level).max(1));
                let offset = bytes.len();
                let n = width * height * 4;
                bytes.resize(offset + n, (k * 9 + level) as u8);
                levels.push(
                    json!({"level":level,"width":width,"height":height,"bytes":n,
                    "offset":offset,"resS":offset-start,"sha256":sha256(&bytes[offset..])}),
                );
            }
            m["textureGuid"] = json!(id(20 + k));
            m["texture"] = json!((20 + k).to_string());
            m["dimensions"] = json!(dims);
            m["count"] = json!(levels.len());
            m["levels"] = json!(levels);
            m["bytes"] = json!(bytes.len() - start);
            m["sha256"] = json!(sha256(&bytes[start..]));
            maps.push(m);
        }
        let doc = encoded(&json!(maps));
        let images: List<Image<'_>, MAX_MAPS> = serde_json::from_slice(&doc).unwrap();
        let mut cursor = 0;
        for img in images.iter() {
            img.extra(&base, &bytes, &mut cursor).unwrap()
        }
        assert_eq!(cursor, bytes.len());
        let mut plan = Selection {
            held: [None; 1024],
            placed: [None; MAX_BINDINGS],
        };
        plan.held[0] = Some(0);
        plan.held[1] = Some(1);
        let page = HeldChannels::pack(&images, &bytes, &plan, 2, 0).unwrap();
        assert_eq!(page.size(), expected);
        assert_eq!(page.rects().len(), 18);
        let tail = page
            .held(1)
            .unwrap()
            .sample([0.; 2], [256.; 2], [0.; 2], [0.; 3])
            .unwrap();
        let Sample::MetallicGloss { smoothness, .. } = tail else {
            panic!()
        };
        assert_eq!(smoothness, 17. / 255.);
        plan.held[2] = Some(2);
        let three = HeldChannels::pack(&images, &bytes, &plan, 3, 0);
        if dims[1] == 256 {
            assert!(matches!(three, Err(Error::Limit)))
        } else {
            assert_eq!(three.unwrap().size(), [384, 24])
        }
    }
}
