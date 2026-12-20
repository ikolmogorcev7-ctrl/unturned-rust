//! The manifest authenticates independently seekable item records. Only fixed-size
//! metadata is needed for placement, culling and admission of a visible item.
use super::super::{Attachment, Result};

use glam::{Mat4, Vec3};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::Arc,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u8,
    entries: Vec<Meta>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Meta {
    pub id: u16,
    pub half: [f32; 3],
    pub pivot: [f32; 3],
    pub width: u32,
    pub height: u32,
    pub icon: [u32; 4],
    vertices: u32,
    pub count: u32,
    sha256: String,
    #[serde(skip)]
    offset: u64,
}
fn buffer<T>(n: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n)?;
    Ok(v)
}
impl Meta {
    fn geometry(&self) -> usize {
        self.vertices as usize * 20 + self.count as usize * 4
    }

    /// Payload high-water mark. Indexed geometry and RGBA remain live.
    /// The encoded mesh, expanded vertices and interface copy never overlap
    /// one another. Vulkan staging is charged separately by the device ledger.
    pub(super) fn scratch(&self) -> usize {
        let pixels = self.length() - self.geometry();
        self.length() + self.geometry().max(self.count as usize * 36).max(pixels)
    }

    fn valid(&self) -> bool {
        let [x, y, w, h] = self.icon;
        self.id != 0
            && (1..=1024).contains(&self.width)
            && (1..=1024).contains(&self.height)
            && w > 0
            && h > 0
            && x.saturating_add(w) <= self.width
            && y.saturating_add(h) <= self.height
            && (3..=65536).contains(&self.vertices)
            && (3..=65536).contains(&self.count)
            && self.count.is_multiple_of(3)
            && self.half.iter().all(|v| (0.0..=4.0).contains(v))
            && self.half[1] > 0.
            && self.pivot.iter().all(|v| v.abs() <= 4.)
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|c| c.is_ascii_hexdigit())
    }
    fn length(&self) -> usize {
        (self.vertices * 20 + self.count * 4 + 4 * self.width * self.height) as usize
    }
    pub(super) fn charge(&self) -> usize {
        // Texture and expanded triangles on device, indexed geometry for Inspect.
        self.length() + self.count as usize * 36 + 28
    }
    fn decode(&self, bytes: Vec<u8>, pixels: Vec<u8>) -> Result<Page> {
        // Hash the same contiguous record in file order, without joining two
        // buffers or keeping the encoded mesh alive during the upload.
        let digest = Sha256::new()
            .chain_update(&bytes)
            .chain_update(&pixels)
            .finalize();
        if bytes.len() != self.geometry()
            || pixels.len() != self.length() - self.geometry()
            || !format!("{digest:x}").eq_ignore_ascii_case(&self.sha256)
        {
            return Err("Item page length or SHA-256 mismatch".into());
        }
        let n = self.vertices as usize;
        let mut shape = Attachment {
            vertices: buffer(n)?,
            uv: buffer(n)?,
            indices: buffer(self.count as usize)?,
            ..Default::default()
        };
        let mut data = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes);
        for _ in 0..n {
            let [x, y, z, u, v] = std::array::from_fn(|_| f32::from_bits(data.next().unwrap()));
            if ![x, y, z].into_iter().all(|a| a.abs() <= 4.)
                || ![u, v].into_iter().all(|a| (0.0..=1.0).contains(&a))
            {
                return Err("Invalid paged vertex".into());
            }
            shape.vertices.push([x, y, z]);
            shape
                .uv
                .push([u * self.width as f32, v * self.height as f32]);
        }
        shape.indices.extend(data);
        drop(bytes);
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        let mut triangles = buffer(shape.indices.len())?;
        let pivot = Vec3::from(self.pivot);
        for &i in &shape.indices {
            let [x, y, z] = *shape.vertices.get(i as usize).ok_or("Invalid page index")?;
            let raw = Vec3::new(x, -z, y);
            lo = lo.min(raw);
            hi = hi.max(raw);
            let p = raw + pivot;
            let [u, v] = shape.uv[i as usize];
            triangles.push([
                p.x,
                p.y,
                p.z,
                1.,
                1.,
                1.,
                u / self.width as f32,
                v / self.height as f32,
                0.,
            ]);
        }
        let half = (hi - lo) * 0.5;
        if !half.abs_diff_eq(self.half.into(), 0.000002)
            || !(Vec3::Y * half.y - (hi + lo) * 0.5).abs_diff_eq(pivot, 0.000002)
        {
            return Err("Page and manifest bounds disagree".into());
        }
        Ok(Page {
            shape: Arc::new(shape),
            triangles,
            pixels,
        })
    }
    pub(super) fn unbake(&self) -> Mat4 {
        Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_translation(-Vec3::from(self.pivot))
    }
}
pub(super) struct Page {
    pub shape: Arc<Attachment>,
    pub triangles: Vec<[f32; 9]>,
    pixels: Vec<u8>,
}
impl Page {
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}
pub(crate) struct Index {
    pub entries: Arc<BTreeMap<u16, Meta>>,
    pub(super) file: File,
}
impl Index {
    pub(crate) fn open(bytes: &[u8], (file, len): (File, u64)) -> Result<Self> {
        let m: Manifest = serde_json::from_slice(bytes)?;
        if m.schema != 1
            || m.entries.is_empty()
            || m.entries.len() > native_assets::cache::MAX_DEFINITIONS
        {
            return Err("Invalid item page count or version".into());
        }
        let mut offset = 0;
        let mut entries = BTreeMap::new();
        for mut e in m.entries {
            if !e.valid() {
                return Err("Invalid item page description".into());
            }
            e.offset = offset;
            offset += e.length() as u64;
            if entries.insert(e.id, e).is_some() {
                return Err("Duplicate item page".into());
            }
        }

        if offset != len {
            return Err("Item pack size mismatch".into());
        }
        Ok(Self {
            entries: Arc::new(entries),
            file,
        })
    }
    pub(super) fn read(&mut self, id: u16) -> Result<Page> {
        let meta = self.entries.get(&id).ok_or("Missing item page")?;
        self.file.seek(SeekFrom::Start(meta.offset))?;
        let mut read = |len| -> Result<_> {
            let mut bytes = buffer(len)?;
            bytes.resize(len, 0);
            self.file.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        let geometry = read(meta.geometry())?;
        let pixels = read(meta.length() - meta.geometry())?;
        meta.decode(geometry, pixels)
    }
}
