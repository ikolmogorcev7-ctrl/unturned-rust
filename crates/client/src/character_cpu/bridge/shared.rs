//! Load-time adapter. A file-based request always authenticates every input,
//! including hits. Use install_overlays_from for an already admitted group.
use super::{CaptureMesh, MeshOutput, PositionOnlyCharacterCache, Result, clip};
use crate::{
    animation_set::{HandBase, MAX_OVERLAYS, OverlayClip, OverlayRole, RequiredStance},
    character_cpu::{hex, read_input},
    resources::{Cache, Entry, Key, Kind, Registry},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[cfg(test)]
mod profile;

impl CaptureMesh {
    pub(crate) fn install_overlays_cached(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        files: &[OverlayClip],
        masks: &[Vec<bool>],
        owner: &mut Cache,
    ) -> Result<Vec<u32>> {
        let MeshOutput::Ground(player) = &mut self.output else {
            return Err("Gestures require a ground preview".into());
        };
        player.install_cached(cache, files, masks, owner)
    }

    /// Copy the complete binding, never the source player's controls or pose.
    /// No files are consulted. The source must have finished installation.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "world group integration is owned by the caller")
    )]
    pub(crate) fn install_overlays_from(&mut self, source: &Self) -> Result<Vec<u32>> {
        let (MeshOutput::Ground(player), MeshOutput::Ground(other)) =
            (&mut self.output, &source.output)
        else {
            return Err("Gestures require a ground preview".into());
        };
        player.install_from(other)
    }
}

// Include the interpretation, not just the file digest. Length prefixes
// separate the variable-size fields. No addresses or process-local identity.
fn format_key(layout: &[u8; 32], row: &OverlayClip, mask: &[bool], packed: bool) -> Arc<str> {
    let mut sha = Sha256::new();
    sha.update(layout);
    sha.update([u8::from(packed)]);
    match row.role {
        OverlayRole::Hands => sha.update([0]),
        OverlayRole::Gesture(None) => sha.update([1]),
        OverlayRole::Gesture(Some(h)) => {
            let stance = match h.stance {
                None => 0,
                Some(RequiredStance::Stand) => 1,
                Some(RequiredStance::Crouch) => 2,
            };
            sha.update([2, h.fade_ticks, stance, u8::from(h.level_view)]);
        }
        OverlayRole::Action { hands, base } => {
            let motion = match base {
                HandBase::Motion => 0,
                HandBase::Idle => 1,
            };
            sha.update([3, motion, u8::from(hands.is_some())]);
            sha.update((hands.unwrap_or_default() as u64).to_le_bytes());
        }
    }
    sha.update((row.roots.len() as u64).to_le_bytes());
    for root in &row.roots {
        sha.update(root.to_le_bytes());
    }
    sha.update((mask.len() as u64).to_le_bytes());
    for &selected in mask {
        sha.update([u8::from(selected)]);
    }
    format!("bound-overlay-v1/{}", hex(&sha.finalize().into())).into()
}

pub(super) fn prepare<T: Send + Sync + 'static>(
    generation: [u8; 32],
    layout: [u8; 32],
    files: &[OverlayClip],
    masks: &[Vec<bool>],
    owner: &mut Cache,
    bind: impl Fn(usize, &[u8], Option<u8>) -> Result<(Arc<T>, usize)>,
) -> Result<Vec<Arc<T>>> {
    if files.len() != masks.len() || !(1..=MAX_OVERLAYS).contains(&files.len()) {
        return Err("Invalid gesture bank size".into());
    }
    let mut remaining = clip::packed::BANK_BYTES;
    let mut clips = Vec::with_capacity(files.len());
    for (index, (row, mask)) in files.iter().zip(masks).enumerate() {
        let packed = row.file.path.extension().is_some_and(|s| s == "bin");
        let limit = if packed {
            clip::packed::MAX_BYTES
        } else {
            clip::MAX_BYTES
        };
        let bytes = read_input(
            &row.file.path,
            &row.id,
            limit.min(remaining).min(owner.stats().staging_budget),
            row.file.sha256,
        )?;
        if bytes.starts_with(clip::packed::MAGIC) != packed {
            return Err("Overlay encoding does not match manifest".into());
        }
        remaining -= bytes.len();
        // This is a prepared binding, not a file alias. The manifest may
        // supply an absolute source path. Keep only the logical slot here.
        let key = Key {
            generation,
            kind: Kind::Animation,
            id: index as u64,
        };
        let registry = Registry::new(vec![Entry {
            key,
            format: format_key(&layout, row, mask, packed),
            path: format!("overlays/{index}").into(),
            bytes: bytes.len(),
            sha256: row
                .file
                .sha256
                .unwrap_or_else(|| Sha256::digest(&bytes).into()),
        }])?;
        // Fixed workspace for the bounded tracks, nodes and binding tables.
        // Packed keys have the same size as their wire records. Keep room
        // for the original input and two expanded key arrays during binding.
        let reservation = bytes.capacity() + 2 * limit + 128 * 1024;
        let gesture = owner.get_or_insert_with(&registry, key, reservation, |_| {
            let fade = match row.role {
                OverlayRole::Gesture(Some(h)) => Some(h.fade_ticks),
                _ => None,
            };
            bind(index, &bytes, fade).map_err(|e| format!("Gesture {index}: {e}"))
        })?;
        clips.push(gesture);
    }
    Ok(clips)
}
