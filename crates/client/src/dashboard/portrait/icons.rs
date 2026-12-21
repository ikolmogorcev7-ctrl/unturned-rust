//! Grid and hotbar icons are regular regions. Large previews use a directory
//! of identical 8x8 blocks so the whole catalogue needs only one resident atlas.
//! No PNG decoding, allocation or texture uploads while the menu is being used.
use super::{Catalog, DefinitionId, Region, Result, SIDE, parse_generation, read_input};
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

const ROW: usize = SIDE as usize * 4;
const MAX_ROWS: u32 = SIDE * 16;
const TILE: u32 = 8;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    sha256: String,
    pages: u32,
    count: u32,
    blocks: u32,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    kind: DefinitionId,
    name: String,
    grid: Region,
    hud: Region,
    first: u32,
}

#[derive(Clone, Copy)]
pub(in crate::dashboard) struct Card {
    pub size: [u32; 2],
    // First block ID in the directory, directory Y, tile Y.
    pub address: [u32; 3],
}

impl Card {
    pub(in crate::dashboard) fn packet(self, screen: [f32; 2], rect: [f32; 4]) -> [u32; 32] {
        let mut item = crate::gesture_menu::paint::packet(screen, rect, [1.; 4], 0., -6.);
        item[12..15].copy_from_slice(&self.address);
        item[16..18].copy_from_slice(&self.size);
        item
    }
}

#[derive(Clone, Copy)]
pub(super) struct Tiles {
    pub grid: Region,
    pub hud: Region,
    pub card: Card,
}

pub(super) struct Sheet {
    pub items: BTreeMap<DefinitionId, Tiles>,
    directory: u32,
    blocks: u32,
    count: u32,
    rows: u32,
    sha256: String,
}

fn region([x, y, w, h]: Region, size: [u32; 2], scale: u32, top: u32) -> Result<Region> {
    if [w, h] != size.map(|v| v * scale)
        || x == 0
        || y >= top
        || y.is_multiple_of(SIDE)
        || x.checked_add(w).is_none_or(|end| end >= SIDE)
        || y % SIDE + h >= SIDE
    {
        return Err("Invalid catalogue region".into());
    }
    Ok([x + SIDE, y, w, h])
}

impl Sheet {
    pub(super) fn load(path: &Path, key: &str, catalog: &Catalog) -> Result<Self> {
        let json = read_input(
            &path.with_file_name("icons.json"),
            "item icons",
            128 * 1024,
            Some(parse_generation(key)?),
        )?;
        let source: Manifest = serde_json::from_slice(&json)?;
        Self::validate(source, catalog)
    }

    fn validate(m: Manifest, catalog: &Catalog) -> Result<Self> {
        if m.schema != 1
            || !(1..16).contains(&m.pages)
            || !(1..=65536).contains(&m.blocks)
            || !(1..=256 * 4096).contains(&m.count)
            || m.entries.is_empty()
            || m.entries.len() > catalog.len()
        {
            return Err("Invalid item icon manifest".into());
        }
        let directory = m.pages * SIDE;
        let blocks_y = directory + m.count.div_ceil(SIDE / 2);
        let rows = blocks_y + m.blocks.div_ceil(SIDE / TILE) * TILE;
        if rows > MAX_ROWS {
            return Err("Icon page budget exceeded".into());
        }
        parse_generation(&m.sha256)?;
        let mut items = BTreeMap::new();
        for entry in m.entries {
            let item = catalog
                .get(&entry.kind)
                .filter(|e| e.art_source.is_none())
                .ok_or("Unknown icon item")?;
            let [w, h] = item.definition.size;
            let size = match w.cmp(&h) {
                std::cmp::Ordering::Equal => [200u32, 200],
                std::cmp::Ordering::Less => [200, 300],
                std::cmp::Ordering::Greater => [500, 200],
            };
            let n = size[0].div_ceil(TILE) * size[1].div_ceil(TILE);
            if entry.name != item.name || entry.first.checked_add(n).is_none_or(|end| end > m.count)
            {
                return Err("Invalid item preview reference".into());
            }
            let tiles = Tiles {
                grid: region(entry.grid, [w, h], 50, directory)?,
                hud: region(entry.hud, [w, h], 25, directory)?,
                card: Card {
                    size,
                    address: [entry.first, directory, blocks_y],
                },
            };
            if items.insert(entry.kind, tiles).is_some() {
                return Err("Duplicate item icon".into());
            }
        }
        for (&id, item) in catalog
            .iter()
            .filter(|(_, e)| e.art_source.is_some() && !e.paged)
        {
            if let Some(tile) = items.get(&item.art_id()).copied() {
                items.insert(id, tile);
            }
        }
        Ok(Self {
            items,
            directory,
            blocks: m.blocks,
            count: m.count,
            rows,
            sha256: m.sha256,
        })
    }

    pub(super) fn extend(&self, path: &Path, left: &mut Vec<u8>) -> Result<()> {
        let bytes = self.rows as usize * ROW;
        let data = read_input(
            &path.with_file_name("icons.rgba"),
            "icon sheet",
            bytes,
            Some(parse_generation(&self.sha256)?),
        )?;
        self.join(left, &data)
    }

    fn join(&self, left: &mut Vec<u8>, data: &[u8]) -> Result<()> {
        let height = (self.rows as usize).max(left.len() / ROW);
        if left.is_empty()
            || !left.len().is_multiple_of(ROW)
            || height > MAX_ROWS as usize
            || data.len() != self.rows as usize * ROW
        {
            return Err("Invalid icon sheet length".into());
        }
        // Alpha is linear even in an sRGB view. Check every address before
        // making it reachable by the fragment shader.
        let start = self.directory as usize * ROW;
        for pair in data[start..start + self.count as usize * 8]
            .as_chunks::<8>()
            .0
        {
            if u32::from(u16::from_le_bytes([pair[3], pair[7]])) >= self.blocks {
                return Err("Invalid preview block".into());
            }
        }
        // Interleave from the bottom. Preserve all original coordinates on
        // the left, including the equipment sheet and distance field.
        let old_rows = left.len() / ROW;
        left.try_reserve_exact(2 * height * ROW - left.len())?;
        left.resize(2 * height * ROW, 0);
        for y in (0..height).rev() {
            let at = y * 2 * ROW;
            if y < old_rows {
                left.copy_within(y * ROW..(y + 1) * ROW, at)
            }
            if y < self.rows as usize {
                left[at + ROW..at + 2 * ROW].copy_from_slice(&data[y * ROW..(y + 1) * ROW]);
            } else {
                left[at + ROW..at + 2 * ROW].fill(0);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
