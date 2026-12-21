//! Single pass over the opened PCM handle. Only the completed, verified bank escapes.
use super::{MAX_BYTES, Manifest, PcmClip, Sounds};
use sha2::{Digest, Sha256};
use std::io::{self, Read};

#[cfg(test)]
mod probe;
#[cfg(test)]
mod tests;

const BLOCK: usize = 64 * 1024;

pub(super) fn read(
    data: Manifest,
    mut reader: impl Read,
    len: u64,
    expected: [u8; 32],
    offset: usize,
) -> Result<(Sounds, Vec<PcmClip>), String> {
    if !(1..=MAX_BYTES as u64).contains(&len) {
        return Err("Character item PCM file length outside supported bounds".into());
    }
    let len = usize::try_from(len).map_err(|_| "Character item PCM length is not representable")?;
    let mut scratch = vec![0; BLOCK.min(len)];
    let mut digest = Sha256::new();
    let mut unread = len;
    let mut available = 0..0;
    let mut read_failed = false;
    let mut refill = |buf: &mut [u8], unread: &mut usize| -> Result<usize, String> {
        let n = buf.len().min(*unread);
        reader
            .read_exact(&mut buf[..n])
            .map_err(|e| format!("Reading character item PCM: {e}"))?;
        digest.update(&buf[..n]);
        *unread -= n;
        Ok(n)
    };

    let result = Sounds::assemble(data, false, len, offset, |clip, bytes| {
        PcmClip::read_interaction_pcm(clip.channels, clip.sample_rate, bytes, |mut out| {
            while !out.is_empty() {
                if available.is_empty() {
                    let n =
                        refill(&mut scratch, &mut unread).inspect_err(|_| read_failed = true)?;
                    available = 0..n;
                }
                // Refills start at a word boundary. Only a rejected file tail
                // can be partial, even when individual reads split a sample.
                let count = out.len().min(available.len() / 4);
                if count == 0 {
                    return Err("Partial item PCM sample".into());
                }
                let src = &scratch[available.start..available.start + count * 4];
                let (dst, rest_out) = out.split_at_mut(count);
                for (value, word) in dst.iter_mut().zip(src.as_chunks::<4>().0) {
                    *value = f32::from_le_bytes(*word);
                }
                available.start += count * 4;
                out = rest_out;
            }
            Ok(())
        })
    });

    // As with read_input, a file/identity error takes precedence over a bad
    // sample or manifest. Drain only unread bytes, never retry a failed read.
    if !read_failed {
        while unread > 0 {
            refill(&mut scratch, &mut unread)?;
        }
        match reader.read_exact(&mut [0]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {}
            Err(e) => return Err(format!("Checking character item PCM length: {e}")),
            Ok(()) => return Err("Character item PCM grew during read".into()),
        }
        if digest.finalize()[..] != expected {
            return Err("Character item PCM SHA-256 mismatch".into());
        }
    }
    result
}
