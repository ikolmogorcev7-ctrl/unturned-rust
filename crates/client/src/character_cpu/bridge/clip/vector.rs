//! Native schema 3 XYZ groups. Decode and validate once at clip binding.
use super::{BoundClip, MAX_KEYS, Playback, PositionOnlyCharacterCache, Record, Result, enum_name};
use native_assets::vector_keys as asset;
use native_engine::animation_clip::{VectorKey, VectorKind, VectorTrack};
use serde::Deserialize;

type InputKey = (f32, [f32; 3], [f32; 3], [f32; 3]);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    pub(super) node: super::identity::Node,
    #[serde(deserialize_with = "enum_name")]
    pub(super) kind: VectorKind,
    keys: Vec<InputKey>,
}

pub(super) fn prepare(
    inputs: Vec<Record<Input>>,
    nodes: &[u8],
    cache: &PositionOnlyCharacterCache,
    duration: u32,
    playback: Playback,
    mut total: usize,
) -> Result<Vec<VectorTrack>> {
    let playback = match playback {
        Playback::Once => asset::Playback::Once,
        Playback::Loop => asset::Playback::Loop,
    };
    let mut tracks = Vec::new();
    tracks
        .try_reserve_exact(inputs.len())
        .map_err(|_| "Cannot reserve vectors")?;
    let mut buffer = Vec::new();
    for (i, Record(input)) in inputs.into_iter().enumerate() {
        let node = usize::from(nodes[i]);
        if cache
            .data()
            .nodes
            .get(node)
            .and_then(|n| n.parent)
            .is_none()
        {
            return Err(format!("Vector {i} targets a missing or root node"));
        }
        total += input.keys.len();
        if total > MAX_KEYS || !(2..=1024).contains(&input.keys.len()) {
            return Err(format!("Vector {i} outside key budget"));
        }
        let mode = match input.kind {
            VectorKind::Translation => asset::VectorMode::TranslationOffset,
            VectorKind::Scale => asset::VectorMode::ScaleMultiplier,
        };
        buffer.clear();
        buffer
            .try_reserve_exact(input.keys.len())
            .map_err(|_| "Cannot reserve vector input")?;
        buffer.extend(
            input
                .keys
                .into_iter()
                .map(|(time_ticks, value, incoming, outgoing)| asset::VectorKey {
                    time_ticks,
                    value,
                    incoming,
                    outgoing,
                }),
        );
        let prepared = asset::prepare(duration, playback, mode, &buffer)
            .map_err(|e| format!("Vector {i}: {e}"))?;
        let mut keys = Vec::new();
        keys.try_reserve_exact(prepared.keys().len())
            .map_err(|_| "Cannot reserve vector keys")?;
        keys.extend(prepared.keys().iter().map(|k| VectorKey {
            time_ticks: k.time_ticks,
            value: k.value,
            incoming: k.incoming,
            outgoing: k.outgoing,
        }));
        tracks.push(VectorTrack {
            node,
            kind: input.kind,
            keys,
        });
    }
    Ok(tracks)
}

pub(super) fn key_bytes(clip: &BoundClip) -> usize {
    clip.vectors()
        .map(|(_, r)| r.keys.len() * std::mem::size_of::<VectorKey>())
        .sum()
}
