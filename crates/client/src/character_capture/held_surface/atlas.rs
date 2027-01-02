//! Pack unmodified base levels. Wrapping, filtering and any future mip
//! generation must stay inside the source rectangle, never the whole sheet.
use super::{Error, MAX_RESOURCES, Result, Texture, reserved};
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// Sheet pixels. First texel is at origin + (0.5, 0.5). V grows with row.
    pub origin: [u16; 2],
    pub size: [u16; 2],
    pub srgb: bool,
    /// Source import flag only. This sheet contains level zero.
    pub mipmaps: bool,
    pub filter_mode: u8,
    pub wrap_u: u8,
    pub wrap_v: u8,
}
struct Entry<'a> {
    source: &'a Texture,
    order: usize,
    region: Region,
}

pub(super) struct Layout<'a> {
    entries: Vec<Entry<'a>>,
    pub side: u16,
    pub texels: usize,
}

impl<'a> Layout<'a> {
    pub fn new(side: u16) -> Result<Self> {
        if !matches!(side, 256 | 512) {
            return Err(Error::Side);
        }
        Ok(Self {
            side,
            entries: reserved(MAX_RESOURCES)?,
            texels: 0,
        })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn region(&self, t: &Texture) -> Option<Region> {
        self.entries
            .iter()
            .find(|e| std::ptr::eq(e.source, t))
            .map(|e| e.region)
    }

    pub fn add(&mut self, source: &'a Texture) -> Result<()> {
        if self.region(source).is_some() {
            return Ok(());
        }
        let (w, h) = (source.width, source.height);
        let side = usize::from(self.side);
        if w == 0
            || h == 0
            || w > side
            || h > side
            || source.rgba.len() != w * h * 4
            || source.wrap_u > 1
            || source.wrap_v > 1
            || source.filter_mode > 1
        {
            return Err(Error::Texture);
        }
        let order = self.entries.len();
        if order >= MAX_RESOURCES {
            return Err(Error::Limit);
        }
        let total = self.texels.checked_add(w * h).ok_or(Error::Limit)?;
        if total > side * side {
            return Err(Error::DoesNotFit);
        }
        self.entries.push(Entry {
            source,
            order,
            region: Region {
                origin: [0, 0],
                size: [w as u16, h as u16],
                srgb: source.srgb,
                mipmaps: source.mipmaps,
                filter_mode: source.filter_mode,
                wrap_u: source.wrap_u,
                wrap_v: source.wrap_v,
            },
        });
        self.texels = total;
        Ok(())
    }

    /// First-fit shelves, descending height/width. The tie-breaker is the
    /// first use in ascending ID and node order, never the pointer address.
    pub fn place(&mut self) -> Result<()> {
        self.entries.sort_unstable_by_key(|e| {
            let [w, h] = e.region.size;
            (Reverse(h), Reverse(w), e.order)
        });
        let mut rows = [(0u16, 0u16); 512];
        let mut count = 0;
        let mut bottom = 0;
        for entry in &mut self.entries {
            let [w, h] = entry.region.size;
            let row = if let Some(row) = rows[..count].iter_mut().find(|(x, _)| *x + w <= self.side)
            {
                row
            } else {
                if bottom + h > self.side {
                    return Err(Error::DoesNotFit);
                }
                rows[count] = (0, bottom);
                bottom += h;
                count += 1;
                &mut rows[count - 1]
            };
            entry.region.origin = [row.0, row.1];
            row.0 += w;
        }
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        usize::from(self.side).pow(2) * 4
    }

    pub fn write(&self, rgba: &mut [u8]) {
        for e in &self.entries {
            let [x, y] = e.region.origin.map(usize::from);
            let pitch = e.source.width * 4;
            for (j, src) in e.source.rgba.chunks_exact(pitch).enumerate() {
                let at = ((y + j) * usize::from(self.side) + x) * 4;
                rgba[at..at + pitch].copy_from_slice(src);
            }
        }
    }
}
