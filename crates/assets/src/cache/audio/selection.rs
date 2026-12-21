//! Selection for one immutable contact world. The file loader has already
//! validated every source index, region and hash before invoking this pass.
use super::{BankMetadata, Result, clip_bytes};
use std::ops::Range;

/// Keep definition indices stable (shared random state), compact only PCM IDs.
/// Return contiguous runs in file order, relative to the original payload.
pub(super) fn select(
    meta: &mut BankMetadata,
    uses: &dyn Fn(&str) -> bool,
) -> Result<Vec<Range<u64>>> {
    meta.surfaces
        .retain(|s| s.unity_names.iter().any(|name| uses(name)));
    let mut used = vec![false; meta.definitions.len()];
    for s in &meta.surfaces {
        for binding in [&s.walk, &s.run, &s.land] {
            if let Some(i) = binding.definition {
                used[usize::from(i)] = true;
            }
        }
    }
    let mut remap = vec![None; meta.clips.len()];
    for (definition, keep) in meta.definitions.iter_mut().zip(used) {
        if keep {
            for &i in definition.clips.iter().flatten() {
                remap[usize::from(i)] = Some(0u16);
            }
        } else {
            definition.clips.clear();
        }
    }
    let mut runs: Vec<Range<u64>> = Vec::new();
    let mut offset = 0;
    for (mut clip, index) in std::mem::take(&mut meta.clips).into_iter().zip(&mut remap) {
        if index.is_none() {
            continue;
        }
        let start = clip.pcm_offset;
        let len = clip_bytes(&clip)? as u64;
        if let Some(last) = runs.last_mut().filter(|r| r.end == start) {
            last.end += len;
        } else {
            runs.push(start..start + len);
        }
        *index = Some(u16::try_from(meta.clips.len()).map_err(|_| "audio clip index overflow")?);
        clip.pcm_offset = offset;
        offset += len;
        meta.clips.push(clip);
    }
    for definition in &mut meta.definitions {
        for i in definition.clips.iter_mut().flatten() {
            *i = remap[usize::from(*i)].ok_or("missing selected audio clip")?;
        }
    }
    Ok(runs)
}
