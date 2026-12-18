//! Static item input shares the character's existing GPU allocations. The
//! table precedes the vertices and uses a read-only storage view. No new
//! per-frame uploads, allocations or descriptor writes.
use super::{Result, Upload};
use crate::held_upload::HeldUpload;

const PAGE: usize = 256;
const BASE: usize = 384;
const SIDE: usize = 512;

impl Upload {
    pub(super) fn append_held(&mut self, mut source: HeldUpload) -> Result<()> {
        if self.width != BASE as u32
            || self.pixels.len() != BASE * PAGE * 4 * 4
            || !self.uv.len().is_multiple_of(8)
            || self.table_bytes != 0
            || source.side() as usize != SIDE
            || !source.supports_srgb_view()
            || source.unknown_ids().next().is_some()
        {
            return Err("Unsupported held material sheet".into());
        }
        let mats = source.materials();
        let levels = source.addresses();
        let prefix = (1 + mats.len() * 3 + levels.len()) * 16;
        let size = prefix + (self.uv.len() / 8 + source.vertices().len()) * 16;
        if size > 2 * 1024 * 1024 || prefix > 256 * 1024 {
            return Err("Held material stream exceeds budget".into());
        }
        let mut packed = Vec::new();
        packed.try_reserve_exact(size)?;
        let mut words =
            |v: [u32; 4]| packed.extend_from_slice(v.map(u32::to_ne_bytes).as_flattened());
        words([mats.len() as u32, levels.len() as u32, 0, 0]);
        for m in mats {
            words(m.rect);
            words(m.color.map(f32::to_bits));
            words([m.flags, m.mode, m.cutoff.to_bits(), m.family]);
        }
        for r in levels {
            words(r.0)
        }
        // A sentinel selects the old body, palette and holster paths.
        for pair in self.uv.as_chunks::<8>().0 {
            packed.extend_from_slice(pair);
            packed.extend_from_slice(&[255; 8]);
        }
        for vertex in source.vertices() {
            packed.extend_from_slice(vertex.uv_px.map(f32::to_ne_bytes).as_flattened());
            packed.extend_from_slice(&vertex.color);
            packed.extend_from_slice(&vertex.material.to_ne_bytes());
        }
        if packed.len() != size {
            return Err("Invalid static stream".into());
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact((BASE + PAGE) * PAGE * 4 * 4)?;
        for (i, row) in self.pixels.as_chunks::<{ BASE * 4 }>().0.iter().enumerate() {
            let layer = i / PAGE;
            let y = layer / 2 * PAGE + i % PAGE;
            let x = (layer % 2) * PAGE;
            let at = (y * SIDE + x) * 4;
            pixels.extend_from_slice(row);
            pixels.extend_from_slice(&source.rgba()[at..at + PAGE * 4]);
        }
        self.indices.try_reserve_exact(source.indices().len())?;
        self.indices.append(&mut source.take_indices()?);
        self.uv = packed;
        self.width = (BASE + PAGE) as u32;
        self.pixels = pixels;
        self.table_bytes = prefix;
        Ok(())
    }
}
