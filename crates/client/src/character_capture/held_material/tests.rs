use super::super::{
    held_parts::HeldBank,
    held_surface::{ItemView, PartRange, Region},
};
use super::*;
use native_assets::source::sha256;
use std::{
    mem::{align_of, offset_of, size_of},
    path::Path,
};

const TOLERANCE: f64 = 2e-6;

#[derive(Debug, PartialEq)]
struct Sample {
    rgba: [f32; 4],
    vertex_color: [f32; 4],
    known: bool,
    clipped: bool,
}

struct Sheet<'a> {
    side: usize,
    bytes: &'a [u8],
    srgb_view: bool,
}

impl Sheet<'_> {
    // CPU model for the WGSL arithmetic, never on a frame path. Emulate an
    // ideal SRGB image view separately from the explicit f32 UNORM path.
    fn read(&self, x: usize, y: usize, decode: bool) -> [f32; 4] {
        assert!(x < self.side && y < self.side);
        let start = 4 * (y * self.side + x);
        std::array::from_fn(|k| {
            let b = self.bytes[start + k];
            let encoded = f32::from(b) / 255.;
            if k == 3 {
                return encoded;
            }
            let v = if self.srgb_view {
                let x = f64::from(b) / 255.;
                if x <= 0.04045 {
                    (x / 12.92) as f32
                } else {
                    ((x + 0.055) / 1.055).powf(2.4) as f32
                }
            } else {
                encoded
            };
            if !decode {
                v
            } else if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    fn level_zero(&self, m: &HeldMaterial, uv: [f32; 2]) -> [f32; 4] {
        if m.flags & TEXTURED == 0 {
            return [1.; 4];
        }
        let decode = !self.srgb_view && m.flags & SRGB != 0;
        let fetch = |x: i32, y: i32| {
            let axis = |p: i32, i: usize, bit| {
                let n = m.rect[i + 2] as i32;
                let local = if m.flags & bit == 0 {
                    p.rem_euclid(n)
                } else {
                    p.clamp(0, n - 1)
                };
                m.rect[i] as usize + local as usize
            };
            self.read(axis(x, 0, CLAMP_U), axis(y, 1, CLAMP_V), decode)
        };
        if m.flags & BILINEAR == 0 {
            return fetch(uv[0].floor() as i32, uv[1].floor() as i32);
        }
        let centered = uv.map(|v| v - 0.5);
        let [x, y] = centered.map(|v| v.floor() as i32);
        let [u, v] = centered.map(|v| v - v.floor());
        let mix =
            |a: [f32; 4], b: [f32; 4], f: f32| std::array::from_fn(|k| a[k] * (1. - f) + b[k] * f);
        let row = |j| mix(fetch(x, j), fetch(x + 1, j), u);
        mix(row(y), row(y + 1), v)
    }

    fn sample(&self, m: &HeldMaterial, uv: [f32; 2], vertex_color: [f32; 4]) -> Sample {
        let t = self.level_zero(m, uv);
        let rgba = std::array::from_fn(|i| t[i] * m.color[i]);
        let known = matches!(m.family, 45 | 46)
            || (m.family == DECAL_CUTOUT && m.mode == 1 && m.flags & TEXTURED != 0);
        Sample {
            rgba,
            vertex_color,
            known,
            clipped: known && m.mode == 1 && rgba[3] < m.cutoff,
        }
    }
}

fn material() -> SurfaceMaterial {
    SurfaceMaterial {
        texture: Some(Region {
            origin: [1, 1],
            size: [2, 2],
            wrap_u: 0,
            wrap_v: 1,
            srgb: false,
            mipmaps: true,
            filter_mode: 0,
        }),
        color: [1.; 4],
        scale: [-2., 3.],
        offset: [0.5, -0.5],
        mode: 0,
        cutoff: 0.5,
        shader: SPECULAR.into(),
        decal_cutout: false,
    }
}

#[test]
fn storage_layout_flags_and_view_contract() {
    assert_eq!(
        (size_of::<HeldMaterial>(), align_of::<HeldMaterial>()),
        (48, 16)
    );
    assert_eq!(
        [
            offset_of!(HeldMaterial, rect),
            offset_of!(HeldMaterial, color),
            offset_of!(HeldMaterial, flags),
            offset_of!(HeldMaterial, mode),
            offset_of!(HeldMaterial, cutoff),
            offset_of!(HeldMaterial, family)
        ],
        [0, 16, 32, 36, 40, 44]
    );
    for (name, bit) in [
        ("TEXTURED", TEXTURED),
        ("SRGB", SRGB),
        ("BILINEAR", BILINEAR),
        ("CLAMP_U", CLAMP_U),
        ("CLAMP_V", CLAMP_V),
    ] {
        assert!(SAMPLE_WGSL.contains(&format!("const HELD_{name}: u32 = {bit}u;")));
    }
    let mut a = material();
    a.texture.as_mut().unwrap().srgb = true;
    let mut b = material();
    b.texture = None;
    let table = HeldMaterials::pack(&[a, b, material()], 4).unwrap();
    let r = table.records();
    assert_eq!(r[0].rect, [1, 1, 2, 2]);
    assert_eq!(r[0].flags, 1 | 2 | 16 | 32);
    assert_eq!(r[1].rect, [0; 4]);
    assert_eq!(r[1].flags, 0);
    assert!(!table.supports_srgb_view());
    assert_eq!(r[2].flags, 1 | 16 | 32);
    assert_eq!(r.as_ptr() as usize % 16, 0);
}

#[test]
fn invalid_metadata_is_rejected_before_publication() {
    assert_eq!(HeldMaterials::pack(&[], 4).err(), Some(Error::Count));
    let mut many: Vec<_> = (0..MAX_RECORDS).map(|_| material()).collect();
    let previous = HeldMaterials::pack(&many, 4).unwrap();
    many.push(material());
    assert_eq!(HeldMaterials::pack(&many, 4).err(), Some(Error::Count));
    for change in [
        (|r: &mut Region| r.origin = [u16::MAX, 0]) as fn(&mut Region),
        |r| r.size[0] = 0,
        |r| r.size[1] = 0,
        |r| r.size[0] = u16::MAX,
        |r| r.origin[1] = 3,
    ] {
        let mut m = material();
        change(m.texture.as_mut().unwrap());
        assert_eq!(
            HeldMaterials::pack(&[material(), m], 4).err(),
            Some(Error::Region(1))
        );
    }
    for change in [
        (|r: &mut Region| r.wrap_u = 2) as fn(&mut Region),
        |r| r.wrap_v = 2,
        |r| r.filter_mode = 2,
    ] {
        let mut m = material();
        change(m.texture.as_mut().unwrap());
        assert_eq!(HeldMaterials::pack(&[m], 4).err(), Some(Error::Sampling(0)));
    }
    for change in [
        (|m: &mut SurfaceMaterial| m.mode = 2) as fn(&mut SurfaceMaterial),
        |m| m.color[3] = f32::NAN,
        |m| m.color[0] = 1.01,
        |m| m.cutoff = f32::INFINITY,
        |m| m.cutoff = -0.1,
        |m| m.shader.clear(),
    ] {
        let mut m = material();
        change(&mut m);
        assert_eq!(HeldMaterials::pack(&[m], 4).err(), Some(Error::Material(0)));
    }
    assert_eq!(previous.records().len(), MAX_RECORDS);
    assert_eq!(previous.records()[0].rect, [1, 1, 2, 2]);
}

#[test]
fn neighbors_are_isolated_on_both_axes_and_filters() {
    let mut bytes = [0; 64];
    let mut m = material();
    for poison in [[255, 0, 255, 255], [0, 255, 255, 0]] {
        for p in bytes.as_chunks_mut::<4>().0 {
            *p = poison;
        }
        for (i, p) in [
            (5, [255, 0, 0, 255]),
            (6, [0, 255, 0, 0]),
            (9, [0, 0, 255, 0]),
            (10, [255; 4]),
        ] {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&p);
        }
        let s = Sheet {
            bytes: &bytes,
            side: 4,
            srgb_view: false,
        };
        for (u, v, expected) in [
            (0, 0, [1.; 4]),
            (0, 1, [0., 1., 0., 0.]),
            (1, 0, [0., 0., 1., 0.]),
            (1, 1, [1., 0., 0., 1.]),
        ] {
            let r = m.texture.as_mut().unwrap();
            (r.wrap_u, r.wrap_v, r.filter_mode) = (u, v, 0);
            let d = HeldMaterial::pack(&m, 4, 0).unwrap();
            assert_eq!(s.level_zero(&d, [-2.25, -0.01]), expected);
            assert_eq!(s.level_zero(&d, [0.5, 0.5]), [1., 0., 0., 1.]);
            assert_eq!(s.level_zero(&d, [1.5, 1.5]), [1.; 4]);
            let d = HeldMaterial {
                flags: d.flags | BILINEAR,
                ..d
            };
            let corner = match (u, v) {
                (0, 0) => [0.5; 4],
                (0, 1) => [0.5, 0.5, 0., 0.5],
                (1, 0) => [0.5, 0., 0.5, 0.5],
                _ => [1., 0., 0., 1.],
            };
            assert_eq!(s.level_zero(&d, [0., 0.]), corner);
            assert_eq!(s.level_zero(&d, [1., 1.]), [0.5; 4]);
            let far = match (u, v) {
                (0, 0) => [0.5; 4],
                (0, 1) => [0.5, 0.5, 1., 0.5],
                (1, 0) => [0.5, 1., 0.5, 0.5],
                _ => [1.; 4],
            };
            assert_eq!(s.level_zero(&d, [2., 2.]), far);
        }
    }
}

#[test]
fn srgb_before_filtering_linear_alpha_and_single_pixel_height() {
    let mut bytes = [255; 64];
    bytes[20..28].copy_from_slice(&[0, 10, 128, 0, 255, 11, 128, 255]);
    let mut m = material();
    let t = m.texture.as_mut().unwrap();
    t.srgb = true;
    t.size = [2, 1];
    t.filter_mode = 1;
    let table = HeldMaterials::pack(&[m], 4).unwrap();
    assert!(table.supports_srgb_view());
    let d = &table.records()[0];
    for srgb_view in [true, false] {
        let s = Sheet {
            bytes: &bytes,
            side: 4,
            srgb_view,
        };
        let rgba = s.level_zero(d, [-2., -9.75]);
        assert_eq!(rgba[0], 0.5);
        assert_eq!(rgba[3], 0.5);
        assert!((rgba[1] - 0.0031909028).abs() < 1e-8);
        assert!((rgba[2] - 0.2158605).abs() < 1e-6);
    }
}

#[test]
fn transformed_pixels_are_not_scaled_again_and_alpha_is_filtered_before_cutout() {
    let mut bytes = [0; 64];
    bytes[20..28].copy_from_slice(&[0, 0, 255, 255, 255, 0, 0, 0]);
    let sheet = Sheet {
        bytes: &bytes,
        side: 4,
        srgb_view: false,
    };
    let mut m = material();
    m.mode = 1;
    m.color = [0.25, 1., 0.5, 0.5];
    m.cutoff = 0.25;
    m.texture.as_mut().unwrap().filter_mode = 1;
    let d = HeldMaterial::pack(&m, 4, 0).unwrap();
    // Authored (0, 0.25) becomes (1, 0.5) in GPU-052.
    let at = sheet.sample(&d, [1., 0.5], [1.; 4]);
    assert_eq!(at.rgba, [0.125, 0., 0.25, 0.25]);
    assert!(!at.clipped);
    assert!(sheet.sample(&d, [1.25, 0.5], [1.; 4]).clipped);
}

#[test]
fn cutoff_uses_surface_alpha_and_never_guesses_an_unknown_shader() {
    let s = Sheet {
        bytes: &[],
        side: 0,
        srgb_view: false,
    };
    let mut m = material();
    m.texture = None;
    m.color = [0.2, 0.4, 0.6, 0.];
    let vertex = [0., 0.5, 0.25, 0.125];
    let plain = HeldMaterial::pack(&m, 4, 0).unwrap();
    let a = s.sample(&plain, [12., -8.], vertex);
    assert_eq!(
        (a.rgba, a.vertex_color, a.known, a.clipped),
        (m.color, vertex, true, false)
    );
    m.mode = 1;
    m.shader = METALLIC.into();
    for (alpha, clip) in [(0., true), (0.499, true), (0.5, false), (1., false)] {
        m.color[3] = alpha;
        let d = HeldMaterial::pack(&m, 4, 0).unwrap();
        assert_eq!(s.sample(&d, [0.; 2], vertex).clipped, clip);
    }
    m.shader = "unclassified".into();
    m.color[3] = 0.;
    let d = HeldMaterial::pack(&m, 4, 0).unwrap();
    let raw = s.sample(&d, [0.; 2], vertex);
    assert!(!raw.known && !raw.clipped);
    assert_eq!(d.mode, 1);
}

// Local reference comes from separate source PNGs, not from either sheet.
// Include the two sides of each discontinuity and its exact coordinate.
fn positions(item: &ItemView<'_>, p: &PartRange, m: &HeldMaterial) -> (Vec<[f32; 2]>, usize) {
    let vertices = &item.vertices[p.first_vertex as usize..][..p.vertex_count as usize];
    let mut points = vertices
        .iter()
        .map(|v| {
            assert_eq!(v.material, p.material);
            v.uv_px
        })
        .collect::<Vec<_>>();
    let indices = &item.indices[p.first_index as usize..][..p.index_count as usize];
    for &[i, j, k] in indices.as_chunks::<3>().0 {
        let [a, b, c] = [i, j, k].map(|idx| item.vertices[idx as usize].uv_px);
        for [x, y, z] in [[0.5, 0.25, 0.25], [0.125, 0.375, 0.5]] {
            points.push(std::array::from_fn(|l| a[l] * x + b[l] * y + c[l] * z));
        }
    }
    let inside = points.len();
    if m.flags & TEXTURED != 0 {
        let axis = |d: u32| {
            let n = d as f32;
            [-0.125, 0., 0.125, n - 0.125, n, n + 0.125]
        };
        for y in axis(m.rect[3]) {
            for x in axis(m.rect[2]) {
                points.push([x, y]);
            }
        }
    }
    (points, inside)
}

#[derive(Default, Debug)]
struct Audit {
    count: usize,
    clips: usize,
    unknown: usize,
    edges: usize,
    peak: f64,
    worst: (u16, u8, usize, usize),
}

fn audit(
    surface: &HeldSurface,
    records: &[HeldMaterial],
    mut control: &[u8],
    srgb_view: bool,
) -> Audit {
    let side = surface.side() as usize;
    let sheet = Sheet {
        bytes: surface.rgba(),
        side,
        srgb_view,
    };
    let mut result = Audit::default();
    // Poison the whole outside with alternating, opaque/transparent neighbors.
    let mut guard = [255, 0, 255, 255, 0, 255, 0, 0].repeat(side * side / 2);
    for range in surface.ranges() {
        let item = surface.item(range.id).unwrap();
        for p in item.parts {
            let m = &records[p.material as usize];
            let (points, inside) = positions(&item, p, m);
            let n = points.len();
            assert_eq!(
                u16::from_le_bytes(control[..2].try_into().unwrap()),
                range.id
            );
            assert_eq!(control[2], p.node);
            assert_eq!(
                u32::from_le_bytes(control[3..7].try_into().unwrap()) as usize,
                n
            );
            let (block, rest) = control[7..].split_at(n * 33);
            control = rest;
            let (colors, clips) = block.split_at(n * 32);
            let [x, y, w, h] = m.rect.map(|v| v as usize);
            let rows = (y..y + h).map(|row| {
                let a = (side * row + x) * 4;
                a..a + w * 4
            });
            for r in rows.clone() {
                guard[r.clone()].copy_from_slice(&sheet.bytes[r]);
            }
            let poison = Sheet {
                bytes: &guard,
                ..sheet
            };
            for (j, uv) in points.into_iter().enumerate() {
                let v = sheet.sample(m, uv, [1.; 4]);
                if j >= inside {
                    assert_eq!(v, poison.sample(m, uv, [1.; 4]));
                    result.edges += 1;
                }
                assert_eq!(v.known, range.id != 1708);
                assert_eq!(u8::from(v.clipped), clips[j]);
                result.count += 1;
                result.clips += usize::from(v.clipped);
                result.unknown += usize::from(!v.known);
                for (k, c) in v.rgba.into_iter().enumerate() {
                    let start = j * 32 + k * 8;
                    let want = f64::from_le_bytes(colors[start..start + 8].try_into().unwrap());
                    let diff = (want - f64::from(c)).abs();
                    assert!(
                        diff <= TOLERANCE,
                        "{} node {} at {uv:?}, channel {k}: {c} vs {want}",
                        range.id,
                        p.node
                    );
                    if diff > result.peak {
                        result.peak = diff;
                        result.worst = (range.id, p.node, j, k);
                    }
                }
            }
            for r in rows {
                for (j, c) in guard[r.clone()].iter_mut().enumerate() {
                    *c = [255, 0, 255, 255, 0, 255, 0, 0][(r.start + j) % 8];
                }
            }
        }
    }
    assert!(control.is_empty());
    assert_eq!(
        (result.count, result.edges, result.clips, result.unknown),
        (133956, 16308, 7476, 236)
    );
    result
}

#[test]
#[ignore = "requires GPU053_INDEX and GPU053_REFERENCE on the owner's machine"]
fn local_material_reference() {
    let index = std::env::var_os("GPU053_INDEX").expect("GPU053_INDEX");
    let path = std::env::var_os("GPU053_REFERENCE").expect("GPU053_REFERENCE");
    let control = std::fs::read(path).unwrap();
    assert_eq!(
        sha256(&control),
        "1edca74259b0122607885fecc609ca58bd2d0f925271050e2ea407f66d493a4e"
    );
    assert_eq!(&control[..8], b"HELD053A");
    let bank = HeldBank::load(
        Path::new(&index),
        "f17ac8456f938e6ca10358fcc1a65a5e0179a2e8f7dd0d0ef9c517ac5b677b3b",
        None,
    )
    .unwrap();
    for side in [256, 512] {
        let surface = HeldSurface::prepare(&bank, None, side).unwrap();
        let table = HeldMaterials::prepare(&surface).unwrap();
        let r = table.records();
        assert_eq!(
            (surface.ranges().len(), r.len(), surface.usage().textures),
            (169, 136, 115)
        );
        assert_eq!(std::mem::size_of_val(r), 6528);
        assert!(table.supports_srgb_view());
        let count = |family, mode| {
            r.iter()
                .filter(|m| m.family == family && m.mode == mode)
                .count()
        };
        assert_eq!(
            [count(45, 0), count(46, 0), count(46, 1), count(0, 1)],
            [103, 19, 13, 1]
        );
        assert_eq!(r.iter().filter(|m| m.flags == 0).count(), 20);
        for (src, m) in surface.materials().iter().zip(r) {
            assert_eq!(
                (src.color, u32::from(src.mode), src.cutoff),
                (m.color, m.mode, m.cutoff)
            );
            if let Some(t) = src.texture {
                assert_eq!(m.flags & HAS_MIPS != 0, t.mipmaps);
                assert_eq!(m.flags & SRGB != 0, t.srgb);
            }
        }
        let can = surface.item(13).unwrap();
        assert!(
            can.parts
                .iter()
                .any(|p| r[p.material as usize].family == 45)
        );
        assert!(can.parts.iter().any(|p| {
            let m = r[p.material as usize];
            (m.family, m.mode, m.cutoff) == (46, 1, 0.125)
        }));
        for srgb_view in [false, true] {
            let report = audit(&surface, r, &control[8..], srgb_view);
            println!("side={side} srgb_view={srgb_view} {report:?}");
        }
    }
}

#[test]
#[ignore = "audited local Forward material manifest and original textures"]
fn local_forward_cutout_reference() {
    let dir = std::env::var_os("NATIVE_FORWARD_BUNDLE").unwrap();
    let bank = HeldBank::load(
        &Path::new(&dir).join("held.json"),
        "dafac643817ddc77169708d7f973f803fc67d8af36d426bb111236c453eb7397",
        None,
    )
    .unwrap();
    for side in [256, 512] {
        let surface = HeldSurface::prepare(&bank, None, side).unwrap();
        let table = HeldMaterials::prepare(&surface).unwrap();
        let rows = table.records();
        assert_eq!(surface.ranges().len(), 169);
        assert!(rows.iter().all(|m| m.family != 0));
        assert_eq!(rows.iter().filter(|m| m.family == DECAL_CUTOUT).count(), 1);
        let object = surface.item(1708).unwrap();
        let material = rows[object.parts[0].material as usize];
        assert_eq!(
            (material.family, material.mode, material.flags),
            (DECAL_CUTOUT, 1, 35)
        );
        assert_eq!(material.cutoff, 0.5);
        assert_eq!(material.rect[2..], [2, 2]);
        for srgb_view in [true, false] {
            let sheet = Sheet {
                bytes: surface.rgba(),
                side: side.into(),
                srgb_view,
            };
            for uv in [[0.5, 0.5], [1.5, 0.5], [0.5, 1.5], [1.5, 1.5]] {
                let v = sheet.sample(&material, uv, [0.; 4]);
                assert!(v.known && !v.clipped);
                assert_eq!(v.rgba[3], 1.);
                if uv == [0.5, 0.5] {
                    for (a, b) in v.rgba.into_iter().zip([0.194618, 0.114435, 0.084376, 1.]) {
                        assert!((a - b).abs() < 0.000002, "{a} vs {b}");
                    }
                }
                for alpha in [0.5, 0.5_f32.next_down()] {
                    let mut edge = material;
                    edge.color[3] = alpha;
                    assert_eq!(sheet.sample(&edge, uv, [0.; 4]).clipped, alpha < 0.5);
                }
            }
        }
    }
}
