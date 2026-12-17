//! Offline local inventory art. U3 SDK c8f74c43, ItemTool.cs:847–905.
//! No bundle access in the game. Compare LICENSE.txt and THIRDPARTYNOTICES.txt.
use clap::Parser;
use glam::Vec2;
use native_assets::bundle::item_icon::{IconSpec, colour};
use native_assets::{
    bundle::{BundleReader, ImportedPrimitive},
    source::sha256,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SIDE: usize = 512;
const ROOT: &str = "assets/coremasterbundle";
#[derive(Parser)]
struct Args {
    #[arg(long)]
    bundle: PathBuf,
    #[arg(long)]
    scratch: PathBuf,
    #[arg(long)]
    recipe: PathBuf,
    #[arg(long)]
    output: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: u16,
    automatic: bool,
    half_height: Option<f32>,
    icon: String,
    folder: String,
    size: [u8; 2],
    layer: Option<String>,
    attachment: Option<String>,
    held: Option<String>,
    #[serde(default)]
    mounts: Vec<Mount>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mount {
    hook: String,
    caliber: Option<u16>,
    prefab: String,
}
struct Tile {
    name: String,
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}
impl Tile {
    fn load(reader: &mut BundleReader, name: &str, path: &str) -> Result<Self> {
        let t = reader.decode_texture(path)?;
        if t.width > 128 || t.height > 128 {
            return Err("Icon exceeds 128 pixels".into());
        }
        Ok(Self {
            name: name.to_string(),
            w: t.width as usize,
            h: t.height as usize,
            rgba: t.rgba.to_vec(),
        })
    }
}
type PackedAtlas = (Vec<u8>, BTreeMap<String, [usize; 4]>);
// Try the top edge of each open strip, including holes next to taller cards.
// Rectangles include a one-texel guard band on all sides.
fn place(used: &[[usize; 4]], w: usize, h: usize) -> Option<[usize; 4]> {
    if w == 0 || h == 0 || w > SIDE - 2 || h > 7 * SIDE - 2 {
        return None;
    }
    let mut rows = vec![0];
    rows.extend(used.iter().map(|r| r[3]));
    rows.sort_unstable();
    rows.dedup();
    for y in rows {
        let bottom = y + h + 2;
        if bottom > 7 * SIDE {
            break;
        }
        let mut x = 0;
        for &[left, top, right, end] in used {
            if top >= bottom || end <= y {
                continue;
            }
            if x + w + 2 <= left {
                break;
            }
            x = x.max(right);
        }
        if x + w + 2 <= SIDE {
            return Some([x, y, x + w + 2, bottom]);
        }
    }
    None
}

fn pack(mut tiles: Vec<Tile>) -> Result<PackedAtlas> {
    tiles.sort_by(|a, b| b.h.cmp(&a.h).then(b.w.cmp(&a.w)).then(a.name.cmp(&b.name)));
    let mut image = vec![0; 4 * SIDE * SIDE];
    let mut map = BTreeMap::new();
    let mut used = Vec::new();
    for t in tiles {
        let occupied = place(&used, t.w, t.h).ok_or("Inventory atlas full")?;
        let (x, y) = (occupied[0] + 1, occupied[1] + 1);
        let at = used.partition_point(|r| r[0] < occupied[0]);
        used.insert(at, occupied);
        if t.rgba.len() != t.w * t.h * 4 || map.insert(t.name, [x, y + SIDE, t.w, t.h]).is_some() {
            return Err("Invalid inventory tile".into());
        }
        if (y + t.h + 1) * SIDE * 4 > image.len() {
            image.resize((y + t.h + 1).div_ceil(SIDE) * SIDE * SIDE * 4, 0);
        }
        for (row, data) in t.rgba.chunks_exact(4 * t.w).enumerate() {
            let offset = 4 * ((row + y) * SIDE + x);
            image[offset..offset + data.len()].copy_from_slice(data);
        }
    }
    Ok((image, map))
}
fn single(reader: &mut BundleReader, path: &str) -> Result<ImportedPrimitive> {
    let mut model = reader.import_level_object_prefab(path, false)?;
    if model.primitives.len() != 1 {
        return Err(format!("Expected one mesh in {path}").into());
    }
    Ok(model.primitives.remove(0))
}
fn write_new(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(name))?
        .write_all(bytes)?;
    Ok(())
}
// Group corners by model-space position and swatch. Native forward is -Z.
// A reflected triangle also needs its winding reversed.
fn rigid(parts: &[ImportedPrimitive]) -> Result<Value> {
    let mut ids = BTreeMap::new();
    let mut vertices = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for m in parts {
        if m.uv.len() != m.positions.len() || !m.indices.len().is_multiple_of(3) {
            return Err("Invalid primitive".into());
        }
        for &[a, b, c] in m.indices.as_chunks::<3>().0 {
            let tri = [a, c, b].map(|i| i as usize);
            let uv = tri.map(|k| Vec2::from(m.uv[k]));
            let rgba = colour(m, (uv[0] + uv[1] + uv[2]) / 3., 1.);
            if rgba[3] == 0 {
                continue;
            }
            for k in tri {
                let [x, y, z] = m.positions[k];
                let p = [x, y, -z];
                let id = *ids.entry((p.map(f32::to_bits), rgba)).or_insert_with(|| {
                    vertices.push(p);
                    colors.push(rgba);
                    vertices.len() - 1
                });
                indices.push(id);
            }
        }
    }
    if vertices.is_empty() || vertices.len() > 8192 || indices.len() > 24576 {
        return Err("Invalid equipment size".into());
    }
    Ok(json!({"vertices":vertices,"colors":colors,"indices":indices}))
}

fn main() -> Result<()> {
    let a = Args::parse();
    if fs::metadata(&a.recipe)?.len() > 65536 {
        return Err("Recipe too large".into());
    }
    let inputs: Vec<Source> = serde_json::from_slice(&fs::read(a.recipe)?)?;
    if inputs.is_empty() || inputs.len() > 256 || inputs.iter().any(|s| s.id == 0) {
        return Err("Invalid icon count".into());
    }
    let mut b = BundleReader::open(&a.bundle, &a.scratch)?;
    let mut tiles = Vec::new();
    let mut attachments = BTreeMap::<String, Value>::new();
    for (folder, names) in [
        (
            "playerdashboard",
            &["inventory", "crafting", "skills", "information"][..],
        ),
        (
            "playerdashboardinventory",
            &[
                "grid_sprite",
                "slot_sprite",
                "quality_0",
                "quality_1",
                "swap_cosmetics",
                "swap_skins",
                "swap_mythics",
            ][..],
        ),
        ("reputation", &["neutral"][..]),
        ("playerdashboardinformation", &["pro"][..]),
    ] {
        for name in names {
            tiles.push(Tile::load(
                &mut b,
                name,
                &format!("{ROOT}/ui/player/icons/{folder}/{name}.png"),
            )?);
        }
    }
    for id in 1..=10 {
        let name = format!("skillset_{id}");
        tiles.push(Tile::load(
            &mut b,
            &name,
            &format!("{ROOT}/ui/menu/icons/survivors/menusurvivorscharacter/{name}.png"),
        )?);
    }
    for source in inputs {
        b.release_unused_icon_textures();
        let prefix = format!("{ROOT}/items/{}", source.folder.to_ascii_lowercase());
        let path = format!("{prefix}/item.prefab");
        let mut parts = b.import_item_prefab(&path)?.primitives;
        if source.mounts.len() > 8 {
            return Err("Too many attachments".into());
        }
        for m in source.mounts {
            let prefab = format!("{ROOT}/items/{}.prefab", m.prefab.to_ascii_lowercase());
            parts.extend(b.item_attachment(&path, &m.hook, m.caliber, &prefab)?);
        }
        if let Some(held) = source.held {
            let alternate;
            let model = if held == "item" {
                &parts
            } else {
                alternate = b
                    .import_item_prefab(&format!("{prefix}/{held}.prefab"))?
                    .primitives;
                &alternate
            };
            let shape = rigid(model).map_err(|why| format!("Item {}: {why}", source.id))?;
            println!(
                "Item {} parts {} verts {} indices {}",
                source.id,
                model.len(),
                shape["vertices"].as_array().unwrap().len(),
                shape["indices"].as_array().unwrap().len()
            );
            write_new(
                &a.output,
                &format!("model_{}.json", source.id),
                &serde_json::to_vec(&shape)?,
            )?;
        }
        // A detail card has its own camera framing and pixel budget.
        // Never stretch the 50px grid thumbnail across a 200px panel.
        let detail = match source.size[0].cmp(&source.size[1]) {
            std::cmp::Ordering::Less => [200, 300],
            std::cmp::Ordering::Equal => [200, 200],
            std::cmp::Ordering::Greater => [500, 200],
        };
        for (prefix, pixels) in [
            ("item", source.size.map(|x| u32::from(x) * 50)),
            ("preview", detail),
            ("hud", source.size.map(|x| u32::from(x) * 25)),
        ] {
            let rgba = b
                .bake_item_parts(
                    &path,
                    &parts,
                    IconSpec {
                        pixels,
                        automatic: source.automatic,
                        half_height: source.half_height,
                    },
                )
                .map_err(|why| format!("Item {}: {why}", source.id))?;
            tiles.push(Tile {
                name: format!("{prefix}_{}", source.id),
                w: pixels[0] as usize,
                h: pixels[1] as usize,
                rgba,
            });
        }
        if let Some(name) = source.layer {
            tiles.push(Tile::load(
                &mut b,
                &format!("layer_{}", source.icon),
                &format!("{prefix}/{name}.png"),
            )?);
        }
        if let Some(name) = source.attachment {
            let m = single(&mut b, &format!("{prefix}/{name}.prefab"))?;
            if m.indices.len() > 3072 || m.positions.len() > 2048 {
                return Err("Excessive preview geometry".into());
            }
            let colors: Vec<_> =
                m.uv.iter()
                    .map(|p| colour(&m, Vec2::from(*p), 1.))
                    .collect();
            attachments.insert(
                source.icon,
                json!({"vertices":m.positions,"colors":colors,"indices":m.indices}),
            );
        }
    }
    let (pixels, regions) = pack(tiles)?;
    let descriptor = serde_json::to_vec(
        &json!({"schema":1,"height":pixels.len()/(4*SIDE),"sha256":sha256(&pixels),"regions":regions,"attachments":attachments}),
    )?;
    write_new(&a.output, "dashboard.rgba", &pixels)?;
    write_new(&a.output, "dashboard.json", &descriptor)?;
    println!("{}", sha256(&descriptor));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_tiles_fill_gaps_without_overlapping_guards() {
        let used = [[0, 0, 202, 202], [0, 202, 502, 404], [202, 0, 404, 202]];
        assert_eq!(place(&used, 100, 100), Some([404, 0, 506, 102]));
        assert_eq!(place(&used, 120, 100), Some([0, 404, 122, 506]));
        assert_eq!(place(&used, SIDE, 1), None);
        assert_eq!(place(&used, 1, usize::MAX), None);
    }
}
