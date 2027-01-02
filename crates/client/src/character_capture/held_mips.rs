//! Optional, authenticated mip companion for one HeldSurface generation.
//! No position or image copies at draw time. Level zero belongs to GPU-052.
use super::{
    held_material::HeldMaterials,
    held_surface::{HeldSurface, Region},
};
use native_assets::source::sha256;
use std::fmt;

#[cfg(test)]
#[path = "held_mips/tests.rs"]
mod tests;

pub const LEVEL_WGSL: &str = include_str!("held_mips/level.wgsl");

// GPU-052 limits both tables to 1024 entries. GPU-051 textures are at
// most 256 per axis. The sidecar payload is capped at one 512² RGBA sheet.
const MAX: usize = 1024;
const MAX_TAIL: usize = 8;
const ENTRY: usize = 48;
const MAX_PAYLOAD: usize = 512 * 512 * 4;
pub const MAX_PACK_BYTES: usize = 16 + MAX * ENTRY + MAX_PAYLOAD;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Length,
    Digest,
    Header,
    Order,
    Flags,
    Dimensions,
    Surface(usize),
    Missing(usize),
    Capacity,
    NoSpace,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "held mip levels: {self:?}")
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

/// One vec4<u32>. First one header per material [first, count, 0, 0],
/// then [x, y, width, height] in level order, excluding level zero.
/// Index zero always points to a header and selects the original sheet.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct MipRecord(pub [u32; 4]);

pub struct MipUpload<'a> {
    pub rect: [u32; 4],
    pub rgba: &'a [u8],
}

pub struct HeldMips<'a> {
    records: Vec<MipRecord>,
    offsets: Vec<u32>,
    payload: &'a [u8],
}

fn reserve<T>(count: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(count).map_err(|_| Error::Capacity)?;
    if v.capacity() > count {
        return Err(Error::Capacity);
    }
    Ok(v)
}

struct Pack<'a> {
    rows: &'a [[u8; ENTRY]],
    rgba: &'a [u8],
}

fn word(bytes: &[u8], start: usize) -> u32 {
    u32::from_le_bytes([
        bytes[start],
        bytes[start + 1],
        bytes[start + 2],
        bytes[start + 3],
    ])
}
fn dimensions(row: &[u8; ENTRY]) -> [u32; 2] {
    [word(row, 32) & 65535, word(row, 32) >> 16]
}
fn smaller([w, h]: [u32; 2]) -> [u32; 2] {
    [(w / 2).max(1), (h / 2).max(1)]
}

impl<'a> Pack<'a> {
    fn parse(bytes: &'a [u8], expected: &str) -> Result<Self> {
        if !(16..=MAX_PACK_BYTES).contains(&bytes.len()) {
            return Err(Error::Length);
        }
        if sha256(bytes) != expected {
            return Err(Error::Digest);
        }
        let n = word(bytes, 8) as usize;
        if &bytes[..8] != b"HMIP054A" || !(1..=MAX).contains(&n) || word(bytes, 12) != 0 {
            return Err(Error::Header);
        }
        let end = 16 + n * ENTRY;
        let table = bytes.get(16..end).ok_or(Error::Length)?;
        let rows = table.as_chunks::<ENTRY>().0;
        let rgba = &bytes[end..];
        if rgba.len() > MAX_PAYLOAD {
            return Err(Error::Length);
        }
        let mut cursor = 0;
        for (i, row) in rows.iter().enumerate() {
            if i > 0 && rows[i - 1][..32] >= row[..32] {
                return Err(Error::Order);
            }
            let mut size = dimensions(row);
            if !size.iter().all(|v| v.is_power_of_two() && *v <= 256) {
                return Err(Error::Dimensions);
            }
            // The authored point-filtered chains use either repeat or clamp
            // on both axes. Sampling at every level retains these flags.
            let last = match row[36] {
                35 | 59 => size[0].max(size[1]).ilog2(),
                27 | 31 => 0,
                _ => return Err(Error::Flags),
            };
            if row[37] as u32 != last + 1 || (row[36] & 32 != 0 && last == 0) {
                return Err(Error::Dimensions);
            }
            if row[38..40] != [0, 0] {
                return Err(Error::Flags);
            }
            let mut len = 0u32;
            for _ in 0..last {
                size = smaller(size);
                len += 4 * size[0] * size[1];
            }
            if word(row, 40) != cursor || word(row, 44) != len {
                return Err(Error::Length);
            }
            cursor += len; // <= 1024 complete 256² chains, fits u32
        }
        if cursor as usize != rgba.len() {
            return Err(Error::Length);
        }
        Ok(Self { rows, rgba })
    }

    fn lookup(&self, pixels: &[u8], region: Region, flags: u32, material: usize) -> Result<usize> {
        let hash = sha256(pixels);
        let mut key = [0; 32];
        for (i, b) in key.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).map_err(|_| Error::Digest)?;
        }
        let slot = self
            .rows
            .binary_search_by(|row| row[..32].cmp(&key))
            .map_err(|_| Error::Missing(material))?;
        let row = &self.rows[slot];
        if dimensions(row) != region.size.map(u32::from) || u32::from(row[36]) != flags {
            return Err(Error::Surface(material));
        }
        Ok(slot)
    }
}

// One open shelf per power-of-two height. Only whole rows beyond GPU-052
// are available. Failing to fit a selection never changes the original sheet.
struct Placement {
    side: u32,
    bottom: u32,
    shelves: [[u32; 2]; MAX_TAIL],
}
impl Placement {
    fn place(&mut self, [w, h]: [u32; 2]) -> Result<MipRecord> {
        let [x, y] = &mut self.shelves[h.ilog2() as usize];
        if *x == 0 || *x + w > self.side {
            if self.bottom + h > self.side || w > self.side {
                return Err(Error::NoSpace);
            }
            *x = 0;
            *y = self.bottom;
            self.bottom += h;
        }
        let record = MipRecord([*x, *y, w, h]);
        *x += w;
        Ok(record)
    }
}

impl<'a> HeldMips<'a> {
    /// Explicit old-data path. Never silently replace a failed preparation.
    pub fn base_only(materials: &HeldMaterials) -> Result<Self> {
        Self::empty(materials.records().len(), 0, &[])
    }

    fn empty(count: usize, levels: usize, payload: &'a [u8]) -> Result<Self> {
        if !(1..=MAX).contains(&count) || levels > MAX * MAX_TAIL {
            return Err(Error::Capacity);
        }
        let mut records = reserve(count + levels)?;
        records.resize(count, MipRecord::default());
        Ok(Self {
            records,
            offsets: reserve(levels)?,
            payload,
        })
    }

    /// The caller pins the digest independently of the untrusted file.
    /// The returned upload slices borrow that file. No base pixels are stored.
    pub fn prepare(
        surface: &HeldSurface,
        materials: &HeldMaterials,
        bytes: &'a [u8],
        expected_sha256: &str,
    ) -> Result<Self> {
        let pack = Pack::parse(bytes, expected_sha256)?;
        let records = materials.records();
        let count = records.len();
        if count != surface.materials().len() || count > MAX {
            return Err(Error::Header);
        }
        let side = u32::from(surface.side());
        let mut placement = Placement {
            side,
            bottom: 0,
            shelves: [[0; 2]; MAX_TAIL],
        };
        let mut slots = [None; MAX];
        let mut heads = [MipRecord::default(); MAX];
        let mut levels = 0;
        let mut scratch = reserve(
            surface
                .materials()
                .iter()
                .filter_map(|m| m.texture)
                .map(|r| 4 * usize::from(r.size[0]) * usize::from(r.size[1]))
                .max()
                .unwrap_or(0),
        )?;
        for (i, (src, m)) in surface.materials().iter().zip(records).enumerate() {
            let Some(t) = src.texture else {
                if m.flags != 0 || m.rect != [0; 4] {
                    return Err(Error::Surface(i));
                }
                continue;
            };
            let [x, y] = t.origin.map(u32::from);
            let [w, h] = t.size.map(u32::from);
            let flags = 1
                | (u32::from(t.srgb) << 1)
                | (u32::from(t.filter_mode) << 2)
                | (u32::from(t.wrap_u) << 3)
                | (u32::from(t.wrap_v) << 4)
                | (u32::from(t.mipmaps) << 5);
            if [x, y, w, h] != m.rect || m.flags != flags {
                return Err(Error::Surface(i));
            }
            placement.bottom = placement.bottom.max(y + h);
            if let Some(first) = records[..i].iter().position(|a| a.rect == m.rect) {
                slots[i] = slots[first];
                continue;
            }
            scratch.clear();
            for row in y..y + h {
                let start = (4 * (row * side + x)) as usize;
                scratch.extend_from_slice(&surface.rgba()[start..start + 4 * w as usize]);
            }
            let slot = pack.lookup(&scratch, t, m.flags, i)?;
            slots[i] = Some(slot);
            if heads[slot].0[1] == 0 {
                let n = pack.rows[slot][37] - 1;
                heads[slot].0[1] = u32::from(n);
                levels += usize::from(n);
            }
        }

        let mut out = Self::empty(count, levels, pack.rgba)?;
        for (row, header) in pack.rows.iter().zip(heads.iter_mut()) {
            let n = header.0[1];
            if n == 0 {
                continue;
            }
            header.0[0] = out.records.len() as u32;
            let mut size = dimensions(row);
            let mut offset = word(row, 40);
            for _ in 0..n {
                size = smaller(size);
                out.records.push(placement.place(size)?);
                out.offsets.push(offset);
                offset += 4 * size[0] * size[1];
            }
        }
        for (record, slot) in out.records[..count].iter_mut().zip(slots) {
            if let Some(i) = slot {
                *record = heads[i];
            }
        }
        Ok(out)
    }

    pub fn records(&self) -> &[MipRecord] {
        &self.records
    }

    /// Apply to the same image as level zero, once, in addition to the base upload.
    pub fn uploads(&self) -> impl ExactSizeIterator<Item = MipUpload<'a>> + '_ {
        let first = self.records.len() - self.offsets.len();
        self.records[first..]
            .iter()
            .zip(&self.offsets)
            .map(|(r, &offset)| {
                let [_, _, w, h] = r.0;
                MipUpload {
                    rect: r.0,
                    rgba: &self.payload[offset as usize..(offset + 4 * w * h) as usize],
                }
            })
    }
}
