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
fn pack(mut tiles: Vec<Tile>) -> Result<PackedAtlas> {
    tiles.sort_by_key(|t| std::cmp::Reverse(t.h));
    let mut image = vec![0; 4 * SIDE * SIDE];
    let mut map = BTreeMap::new();
    let (mut x, mut y, mut h) = (1, 1, 0);
    for t in tiles {
        if x + t.w >= SIDE {
            x = 1;
            y += h + 2;
            h = 0;
        }
        if x + t.w >= SIDE
            || y + t.h >= SIDE * 7
            || t.h == 0
            || t.w == 0
            || t.rgba.len() != t.w * t.h * 4
            || map.insert(t.name, [x, y + SIDE, t.w, t.h]).is_some()
        {
            return Err("Invalid or full inventory atlas".into());
        }
        if (y + t.h + 1) * SIDE * 4 > image.len() {
            image.resize((y + t.h + 1).div_ceil(SIDE) * SIDE * SIDE * 4, 0);
        }
        for (row, data) in t.rgba.chunks_exact(4 * t.w).enumerate() {
            let offset = 4 * ((row + y) * SIDE + x);
            image[offset..offset + data.len()].copy_from_slice(data);
        }
        h = h.max(t.h);
        x += t.w + 2;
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
        ] {
            let rgba = b
                .bake_inventory_icon(
                    &path,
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
