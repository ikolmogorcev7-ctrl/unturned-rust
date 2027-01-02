//! Index a pinned, contiguous PCM package without retaining any sample arrays.
//! Recheck the selected range on every cold read, even on the same file handle.
use super::{Manifest, PcmClip, Sounds, open_regular, parse_generation, read_input};
use crate::resources::{Cache, Entry, Key, Kind, Registry};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};

pub(super) const MAX_FILE: usize = 512 << 20;
pub(in crate::audio) const BLOCK: usize = 64 << 10;
struct Range {
    at: u64,
    channels: u16,
    rate: u32,
    key: Key,
}
pub(in crate::audio) struct Index {
    file: File,
    registry: Registry,
    rows: Vec<Range>,
    scratch: Box<[u8]>,
}

fn read_samples(
    file: &mut File,
    scratch: &mut [u8],
    bytes: usize,
    mut write: impl FnMut(usize, f32),
    mut digest: impl FnMut(&[u8]),
) -> Result<[u8; 32], String> {
    let mut sha = Sha256::new();
    for at in (0..bytes).step_by(BLOCK) {
        let slice = &mut scratch[..(bytes - at).min(BLOCK)];
        file.read_exact(slice)
            .map_err(|e| format!("Reading item sound: {e}"))?;
        sha.update(&*slice);
        digest(slice);
        for (i, word) in slice.as_chunks::<4>().0.iter().enumerate() {
            let v = f32::from_le_bytes(*word);
            if !v.is_finite() || v.abs() > 16.0 {
                return Err("Invalid item sound sample".into());
            }
            write(at / 4 + i, v);
        }
    }
    Ok(sha.finalize().into())
}

impl Index {
    pub(in crate::audio) fn open(
        path: &Path,
        hash: &str,
        offset: usize,
    ) -> Result<(Sounds, Self), String> {
        let generation = parse_generation(hash)?;
        let json = read_input(path, "item audio", 4 << 20, Some(generation))?;
        let data: Manifest =
            serde_json::from_slice(&json).map_err(|e| format!("Item audio: {e}"))?;
        drop(json);
        let (file, len) = open_regular(&path.with_file_name("interactions.pcm"), "item PCM")?;
        Self::build(data, file, len, generation, offset)
    }
    fn build(
        data: Manifest,
        mut file: File,
        len: u64,
        generation: [u8; 32],
        offset: usize,
    ) -> Result<(Sounds, Self), String> {
        if !(1..=MAX_FILE as u64).contains(&len) {
            return Err("Item audio file exceeds bounds".into());
        }
        let mut scratch = vec![0; BLOCK].into_boxed_slice();
        let mut total = Sha256::new();
        let mut at = 0;
        let mut entries = Vec::new();
        let expected = parse_generation(&data.pcm_sha256)?;
        let (sounds, rows) = Sounds::assemble(data, true, len as usize, offset, |c, bytes| {
            PcmClip::interaction_size(c.channels, c.sample_rate, bytes)?;
            let digest = read_samples(
                &mut file,
                &mut scratch,
                bytes,
                |_, _| {},
                |part| total.update(part),
            )?;
            let key = Key {
                generation,
                kind: Kind::Sound,
                id: entries.len() as u64,
            };
            entries.push(Entry {
                key,
                format: format!("f32le-v1/{}/{}", c.channels, c.sample_rate).into(),
                bytes,
                sha256: digest,
                path: "interactions.pcm".into(),
            });
            let range = Range {
                at,
                channels: c.channels,
                rate: c.sample_rate,
                key,
            };
            at += bytes as u64;
            Ok(range)
        })?;
        if total.finalize()[..] != expected || file.read(&mut [0]).map_err(|e| e.to_string())? != 0
        {
            return Err("Item PCM changed or SHA-256 mismatch".into());
        }
        Ok((
            sounds,
            Self {
                file,
                scratch,
                rows,
                registry: Registry::new(entries)?,
            },
        ))
    }
    pub(in crate::audio) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(in crate::audio) fn get(
        &mut self,
        cache: &mut Cache,
        i: usize,
    ) -> Result<Arc<PcmClip>, String> {
        let range = self.rows.get(i).ok_or("Unknown item clip")?;
        let bytes = self
            .registry
            .get(range.key)
            .ok_or("Unknown sound key")?
            .bytes;
        if bytes > cache.stats().budget {
            return Err("Clip exceeds item sound budget".into());
        }
        cache.get_or_insert_with(&self.registry, range.key, bytes + BLOCK, |entry| {
            self.file
                .seek(SeekFrom::Start(range.at))
                .map_err(|e| e.to_string())?;
            let pcm = PcmClip::read_interaction_pcm(range.channels, range.rate, bytes, |out| {
                let digest = read_samples(
                    &mut self.file,
                    &mut self.scratch,
                    bytes,
                    |n, v| out[n] = v,
                    |_| {},
                )?;
                if digest != entry.sha256 {
                    return Err("Item clip digest changed".into());
                }
                Ok(())
            })?;
            Ok((Arc::new(pcm), bytes))
        })
    }
}

#[cfg(test)]
mod tests;
