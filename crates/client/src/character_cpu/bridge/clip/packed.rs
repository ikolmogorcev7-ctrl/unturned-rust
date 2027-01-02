//! Little-endian grouped hand actions. All counts include signed scale keys.
//! The skeleton generation binds stable node indices before any pose is sampled.
use super::{NativeRigDefinition, PositionOnlyCharacterCache, Result};
use native_engine::{
    animation_clip::{
        AttachmentScale, BoundClip, MAX_ACTION_KEYS, MAX_DURATION, MAX_TRACKS, RotationKey,
        RotationTrack, VectorKey, VectorKind, VectorTrack,
    },
    rig::Skeleton,
};
use std::sync::Arc;

pub(in crate::character_cpu::bridge) const MAGIC: &[u8; 8] = b"RIGACT01";
pub(in crate::character_cpu::bridge) const MAX_BYTES: usize = 384 * 1024;
pub(in crate::character_cpu::bridge) const BANK_BYTES: usize = 8 * 1024 * 1024;

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (bytes, rest) = self.0.split_first_chunk().ok_or("Truncated action")?;
        self.0 = rest;
        Ok(*bytes)
    }

    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut values = [0.; N];
        for v in &mut values {
            *v = f32::from_le_bytes(self.take()?);
        }
        Ok(values)
    }
}

type Action = (BoundClip, Vec<AttachmentScale>);

pub(super) fn bind(
    bytes: &[u8],
    cache: &PositionOnlyCharacterCache,
    definition: &NativeRigDefinition,
    selected: &[bool],
) -> Result<Action> {
    decode(bytes, cache.generation(), &definition.skeleton, |node| {
        selected.get(node) == Some(&true)
            && cache
                .data()
                .nodes
                .get(node)
                .is_some_and(|n| n.parent.is_some())
    })
}

fn decode(
    bytes: &[u8],
    generation: &[u8; 32],
    rig: &Arc<Skeleton>,
    allowed: impl Fn(usize) -> bool,
) -> Result<Action> {
    let mut r = Reader(bytes);
    if bytes.len() > MAX_BYTES || r.take::<8>()? != *MAGIC || r.take::<32>()? != *generation {
        return Err("Invalid action size, signature or generation".into());
    }
    let duration = u32::from_le_bytes(r.take()?);
    let tracks = usize::from(u16::from_le_bytes(r.take()?));
    let flags = u16::from_le_bytes(r.take()?);
    let mut remaining = u32::from_le_bytes(r.take()?) as usize;
    if !(1..=MAX_DURATION).contains(&duration)
        || !(1..=MAX_TRACKS).contains(&tracks)
        || flags != 0
        || !(2 * tracks..=MAX_ACTION_KEYS).contains(&remaining)
        || r.0.len() < tracks * 4 + remaining * 40
    {
        return Err("Invalid action counts, duration or flags".into());
    }
    let mut rotations = Vec::new();
    let mut vectors = Vec::new();
    let mut scales = Vec::new();
    // Positive and signed scale use the same bit. They are mutually exclusive.
    let mut used = [0u8; 256];
    for _ in 0..tracks {
        let [index, tag] = r.take()?;
        let node = usize::from(index);
        let count = usize::from(u16::from_le_bytes(r.take()?));
        let bit = 1 << tag.min(2);
        if tag > 3
            || !allowed(node)
            || node >= rig.node_count()
            || used[node] & bit != 0
            || !(2..=1024).contains(&count)
            || count > remaining
            || r.0.len() < count * if tag == 0 { 52 } else { 40 }
        {
            return Err("Invalid action target, channel or key count".into());
        }
        used[node] |= bit;
        remaining -= count;
        if tag == 0 {
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(RotationKey {
                    time_ticks: f32::from_le_bytes(r.take()?),
                    value: r.floats()?,
                    incoming: r.floats()?,
                    outgoing: r.floats()?,
                });
            }
            rotations.push(RotationTrack { node, keys });
        } else {
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(VectorKey {
                    time_ticks: f32::from_le_bytes(r.take()?),
                    value: r.floats()?,
                    incoming: r.floats()?,
                    outgoing: r.floats()?,
                });
            }
            if tag == 3 {
                scales.push(AttachmentScale::new(node, duration, keys).map_err(|e| e.to_string())?);
            } else {
                let kind = if tag == 1 {
                    VectorKind::Translation
                } else {
                    VectorKind::Scale
                };
                vectors.push(VectorTrack { node, kind, keys });
            }
        }
    }
    if remaining != 0 || !r.0.is_empty() || scales.iter().any(|s| used[s.node()] & 3 != 3) {
        return Err("Incomplete attachment or mismatched action length".into());
    }
    let clip = BoundClip::bind_action(rig.clone(), duration, rotations, vectors)
        .map_err(|e| format!("Action clip: {e}"))?;
    Ok((clip, scales))
}

// Local numerical verification only. No shell, window, GPU or audio device.
// Write a new file to compare against independently sampled source channels.
#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE and a fresh NATIVE_ACTION_SAMPLES path"]
fn local_packed_action_samples() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use super::super::{Origin, evaluate_all};
    use crate::{
        animation_set::AnimationSet,
        character_cpu::{load, parse_generation, read_input},
    };
    use std::{
        env, fs,
        io::{BufWriter, Write},
        path::PathBuf,
    };
    let root = PathBuf::from(env::var_os("NATIVE_INTERACTION_PROFILE").unwrap()).join("player");
    let preview: serde_json::Value = serde_json::from_slice(&fs::read(root.join("preview.json"))?)?;
    let hash = |key: &str| parse_generation(preview[key].as_str().unwrap());
    let cache = load(&root.join("positions.bin"), Some(hash("generation")?))?;
    let player_root = u16::try_from(preview["root"].as_u64().unwrap())?;
    let frames = vec![player_root; cache.data().skins.len()];
    let rig = evaluate_all(&cache, &frames, Origin::PlayerRoot(player_root))?.definition;
    let selected = vec![true; cache.data().nodes.len()];
    let set = AnimationSet::load(&root, hash("animation_set_sha256")?)?;
    let output = env::var_os("NATIVE_ACTION_SAMPLES").unwrap();
    let mut out = BufWriter::new(fs::File::create_new(output)?);
    let mut remaining = BANK_BYTES;
    let mut actions = 0;
    let mut samples = 0;
    for row in set.overlays {
        if row.file.path.extension().is_none_or(|ext| ext != "bin") {
            continue;
        }
        let bytes = read_input(
            &row.file.path,
            &row.id,
            remaining.min(MAX_BYTES),
            row.file.sha256,
        )?;
        remaining -= bytes.len();
        let (mut clip, scales) = bind(&bytes, &cache, &rig, &selected)?;
        let nodes: Vec<_> = clip.nodes().collect();
        let end = clip.duration_ticks();
        out.write_all(&row.file.sha256.unwrap())?;
        out.write_all(&end.to_le_bytes())?;
        out.write_all(&[nodes.len() as u8])?;
        for &node in &nodes {
            out.write_all(&[node as u8])?;
        }
        for half in 0..=end * 2 {
            let frame = clip.sample(
                &rig.skeleton,
                u64::from(half / 2) + 1,
                (half % 2) as f32 * 0.5,
            )?;
            assert_eq!(frame.time_ticks, half as f32 * 0.5);
            for (delta, &node) in frame.joints.iter().zip(&nodes) {
                let mut scale = delta.scale_factor();
                if let Some(curve) = scales.iter().find(|c| c.node() == node) {
                    assert_eq!(scale, [1.; 3]);
                    scale = curve.sample(frame.time_ticks)?;
                }
                for v in delta
                    .translation()
                    .into_iter()
                    .chain(delta.xyzw().unwrap())
                    .chain(scale)
                {
                    assert!(v.is_finite());
                    out.write_all(&v.to_le_bytes())?;
                }
                samples += 1;
            }
        }
        actions += 1;
    }
    out.flush()?;
    assert!(actions > 0);
    println!("Exported {samples} joint samples for {actions} actions");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Arc<Skeleton> {
        Skeleton::new(&[None, Some(0), Some(1)]).unwrap()
    }

    fn header(tracks: u16, count: u32) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend([9; 32]);
        bytes.extend(2u32.to_le_bytes());
        bytes.extend(tracks.to_le_bytes());
        bytes.extend([0; 2]);
        bytes.extend(count.to_le_bytes());
        bytes
    }

    fn action() -> Vec<u8> {
        let mut data = header(3, 6);
        for tag in [0u8, 1, 3] {
            data.extend([1, tag, 2, 0]);
            for t in [0f32, 2.] {
                data.extend(t.to_le_bytes());
                let values = match tag {
                    0 => vec![0f32, 0., 0., 1.],
                    1 => vec![t, 0., 0.],
                    _ => vec![1. - t, 1., 1.],
                };
                for v in &values {
                    data.extend(v.to_le_bytes());
                }
                data.extend(vec![0; values.len() * 8]);
            }
        }
        data
    }

    fn read(b: &[u8]) -> Result<Action> {
        decode(b, &[9; 32], &rig(), |i| i > 0)
    }

    #[test]
    fn signed_attachment_never_enters_the_pose() {
        let rig = rig();
        let (mut clip, curves) = decode(&action(), &[9; 32], &rig, |i| i > 0).unwrap();
        assert_eq!(clip.nodes().collect::<Vec<_>>(), [1]);
        assert_eq!(curves.len(), 1);
        let c = &curves[0];
        assert_eq!(c.node(), 1);
        for (tick, x) in [(0, 1.), (1, 0.), (2, -1.)] {
            let time = clip.sample(&rig, tick + 1, 0.).unwrap().time_ticks;
            assert_eq!(c.sample(time).unwrap(), [x, 1., 1.]);
        }
        for t in [-1., 2.01, f32::NAN] {
            assert!(c.sample(t).is_err());
        }
    }

    #[test]
    fn counts_targets_channels_and_payload_are_strict() {
        let valid = action();
        for end in 0..valid.len() {
            assert!(read(&valid[..end]).is_err());
        }
        let mut extra = valid.clone();
        extra.push(0);
        assert!(read(&extra).is_err());
        assert!(decode(&valid, &[9; 32], &rig(), |_| false).is_err());
        for (offset, bad) in [
            (0, 0),
            (8, 8),
            (40, 0),
            (44, 65),
            (46, 1),
            (48, 5),
            (48, 7),
            (52, 0),
            (52, 3),
            (53, 4),
            (54, 1),
            (56, 1),
            (161, 0),
            (244, 2),
            (245, 1),
            (245, 2),
        ] {
            let mut data = valid.clone();
            data[offset] = bad;
            assert!(read(&data).is_err(), "offset {offset}");
        }
        for offset in [56, 60, 76, 92, 168, 180, 192, 252, 264, 276] {
            let mut data = valid.clone();
            data[offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(read(&data).is_err(), "offset {offset}");
        }
    }

    #[test]
    fn dense_action_has_a_separate_bounded_budget() {
        let rig = Skeleton::new(&[
            Some(8),
            Some(8),
            Some(8),
            Some(8),
            Some(8),
            Some(8),
            Some(8),
            Some(8),
            None,
        ])
        .unwrap();
        let mut bytes = header(8, 8192);
        for node in 0..8 {
            bytes.extend([node, 1, 0, 4]);
            for k in 0..1024 {
                bytes.extend((2. * k as f32 / 1023.).to_le_bytes());
                bytes.extend([0; 36]);
            }
        }
        assert!(decode(&bytes, &[9; 32], &rig, |_| true).is_ok());
        bytes[48..52].copy_from_slice(&8193u32.to_le_bytes());
        assert!(decode(&bytes, &[9; 32], &rig, |_| true).is_err());
        bytes.resize(MAX_BYTES + 1, 0);
        assert!(read(&bytes).is_err());
    }
}
