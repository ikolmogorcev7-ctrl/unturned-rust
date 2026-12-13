//! Strict schema 2 XYZW inputs. Asset identities and sign policy stay out
//! of the per-frame engine code.
use super::{BoundClip, MAX_KEYS, Playback, PositionOnlyCharacterCache, Record, Result, enum_name};
use native_assets::rotation_keys as asset;
use native_engine::animation_clip::{RotationKey, RotationTrack};
use serde::{Deserialize, Deserializer};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SignMode {
    ShortestArc,
    Preserve,
}

// One timestamp, then XYZW value, incoming slope and outgoing slope.
type InputKey = (f32, [f32; 4], [f32; 4], [f32; 4]);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    pub(super) node: super::identity::Node,
    #[serde(deserialize_with = "enum_name")]
    sign_mode: SignMode,
    keys: Vec<InputKey>,
}

// Distinguish an absent field in schema 1 from an explicit null.
pub(super) fn read<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<Record<Input>>>, D::Error> {
    Vec::deserialize(d).map(Some)
}

pub(super) fn prepare(
    inputs: Vec<Record<Input>>,
    nodes: &[u8; super::MAX_TRACKS],
    cache: &PositionOnlyCharacterCache,
    duration: u32,
    playback: Playback,
    mut total: usize,
) -> Result<Vec<RotationTrack>> {
    let playback = match playback {
        Playback::Once => asset::Playback::Once,
        Playback::Loop => asset::Playback::Loop,
    };
    let mut tracks = Vec::new();
    tracks
        .try_reserve_exact(inputs.len())
        .map_err(|_| "Cannot reserve rotations")?;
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
            return Err(format!("Rotation {i} targets a missing or root node"));
        }
        total += input.keys.len();
        if total > MAX_KEYS || !(2..=1024).contains(&input.keys.len()) {
            return Err(format!("Rotation {i} outside key budget"));
        }
        let sign = match input.sign_mode {
            SignMode::ShortestArc => asset::SignMode::ShortestArc,
            SignMode::Preserve => asset::SignMode::Preserve,
        };
        buffer.clear();
        buffer
            .try_reserve_exact(input.keys.len())
            .map_err(|_| "Cannot reserve rotation input")?;
        buffer.extend(
            input
                .keys
                .into_iter()
                .map(
                    |(time_ticks, value, incoming, outgoing)| asset::RotationKey {
                        time_ticks,
                        value,
                        incoming,
                        outgoing,
                    },
                ),
        );
        let prepared = asset::prepare(duration, playback, sign, &buffer)
            .map_err(|e| format!("Rotation {i}: {e}"))?;
        let mut keys = Vec::new();
        keys.try_reserve_exact(prepared.keys().len())
            .map_err(|_| "Cannot reserve rotation keys")?;
        keys.extend(prepared.keys().iter().map(|k| RotationKey {
            time_ticks: k.time_ticks,
            value: k.value,
            incoming: k.incoming,
            outgoing: k.outgoing,
        }));
        tracks.push(RotationTrack { node, keys });
    }
    Ok(tracks)
}

pub(super) fn key_bytes(clip: &BoundClip) -> usize {
    clip.rotations()
        .map(|(_, r)| r.keys.len() * std::mem::size_of::<RotationKey>())
        .sum()
}
