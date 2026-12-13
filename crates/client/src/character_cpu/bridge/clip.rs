//! Adapter for authored native curves. JSON and cache identities stop here.
use super::{
    Affine, Candidate, NativeRigDefinition, PositionOnlyCharacterCache, Result, native,
    unscaled_local,
};
use native_engine::{
    animation_clip::{BoundClip, Channel, JointDelta, MAX_KEYS, MAX_TRACKS, Playback, Track},
    animation_curve::{ScalarHermiteCurve, ScalarHermiteKey},
};
use serde::{
    Deserialize, Deserializer,
    de::{
        MapAccess, Visitor,
        value::{MapAccessDeserializer, StrDeserializer},
    },
};
use serde_json::{Value, json};
use std::marker::PhantomData;

pub(in crate::character_cpu) const MAX_BYTES: usize = 64 * 1024;

// Derived struct deserializers also accept positional tuples. Require
// named records so swapped fields cannot silently change the target.
struct Record<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Record<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Object<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<T> {
            type Value = Record<T>;

            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("a named JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(
                self,
                map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Record)
            }
        }
        d.deserialize_map(Object(PhantomData))
    }
}

// Unit enums on this wire are bare strings, never externally tagged objects.
fn enum_name<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<T, D::Error> {
    T::deserialize(StrDeserializer::new(<&str>::deserialize(d)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input<'a> {
    schema: u8,
    generation: &'a str,
    duration_ticks: u32,
    #[serde(deserialize_with = "enum_name")]
    playback: Playback,
    tracks: Vec<Record<InputTrack>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputTrack {
    node: u8,
    #[serde(deserialize_with = "enum_name")]
    channel: Channel,
    keys: Vec<[f32; 4]>,
}

fn bind(
    bytes: &[u8],
    cache: &PositionOnlyCharacterCache,
    definition: &NativeRigDefinition,
) -> Result<BoundClip> {
    if !(1..=MAX_BYTES).contains(&bytes.len()) {
        return Err("Clip file length outside supported bounds".into());
    }
    // A hard file limit also bounds transient JSON decoding. Do not retain
    // the input file or any wire arrays on the presentation path.
    let Record(input): Record<Input<'_>> =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid joint clip: {e}"))?;
    if input.schema != 1 {
        return Err("Unsupported joint clip schema".into());
    }
    if crate::character_cpu::parse_generation(input.generation)? != *cache.generation() {
        return Err("Joint clip generation mismatch".into());
    }
    if !(1..=MAX_TRACKS).contains(&input.tracks.len()) {
        return Err("Expected 1..64 joint clip tracks".into());
    }
    let mut total = 0;
    for (i, Record(t)) in input.tracks.iter().enumerate() {
        let node = cache
            .data()
            .nodes
            .get(usize::from(t.node))
            .ok_or_else(|| format!("Clip track {i} outside skeleton"))?;
        if node.parent.is_none() {
            return Err(format!("Clip track {i} cannot move the root"));
        }
        total += t.keys.len();
        if !(2..=1024).contains(&t.keys.len()) || total > MAX_KEYS {
            return Err(format!("Clip track {i} outside key budget"));
        }
    }
    let mut tracks = Vec::new();
    tracks
        .try_reserve_exact(input.tracks.len())
        .map_err(|_| "Cannot reserve joint tracks")?;
    let mut keys = Vec::new();
    let largest = input
        .tracks
        .iter()
        .map(|Record(t)| t.keys.len())
        .max()
        .unwrap_or_default();
    keys.try_reserve_exact(largest)
        .map_err(|_| "Cannot reserve joint keys")?;
    for (i, Record(t)) in input.tracks.into_iter().enumerate() {
        keys.clear();
        for [time, value, in_derivative, out_derivative] in t.keys {
            keys.push(ScalarHermiteKey {
                time,
                value,
                in_derivative,
                out_derivative,
            });
        }
        let curve =
            ScalarHermiteCurve::try_new(&keys).map_err(|e| format!("Clip track {i}: {e}"))?;
        tracks.push(Track {
            node: usize::from(t.node),
            channel: t.channel,
            curve,
        });
    }
    BoundClip::bind(
        definition.skeleton.clone(),
        input.duration_ticks,
        input.playback,
        tracks,
    )
    .map_err(|e| e.to_string())
}

#[derive(Debug)]
struct Target {
    node: usize,
    rest: Affine,
    unscaled: Affine,
    scale: [f32; 3],
    published: JointDelta,
    pending: Affine,
}

#[derive(Debug, Default)]
struct Clock {
    ticks: u64,
    alpha: f32,
    time_ticks: f32,
}

#[derive(Debug)]
pub(super) struct ClipPlayer {
    pub(super) definition: NativeRigDefinition,
    pub(super) candidate: Candidate,
    clip: BoundClip,
    targets: Vec<Target>,
    clock: Clock,
    reused: u64,
}

impl ClipPlayer {
    pub(super) fn new(
        bytes: &[u8],
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        let clip = bind(bytes, cache, &definition)?;
        let mut targets = Vec::new();
        targets
            .try_reserve_exact(clip.joint_count())
            .map_err(|_| "Cannot reserve joint targets")?;
        if targets.capacity() > MAX_TRACKS {
            return Err("Clip target capacity exceeds budget".into());
        }
        for node in clip.nodes() {
            let source = &cache.data().nodes[node];
            let rest = definition.locals[node];
            targets.push(Target {
                node,
                rest,
                unscaled: unscaled_local(source)?,
                scale: source.scale_bits.map(f32::from_bits),
                published: JointDelta::default(),
                pending: rest,
            });
        }
        let mut player = Self {
            definition,
            candidate,
            clip,
            targets,
            clock: Clock::default(),
            reused: 0,
        };
        // Install the first keyed pose, even for clips with a nonzero start.
        player.sample(0, 0.)?;
        player.reused = 0;
        Ok(player)
    }

    pub(super) fn sample(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        let sample = self
            .clip
            .sample(&self.definition.skeleton, ticks, alpha)
            .map_err(|e| e.to_string())?;
        let mut changed = false;
        for (target, &delta) in self.targets.iter_mut().zip(sample.joints) {
            if target.published != delta {
                target.pending = native(
                    delta.local(target.rest, target.unscaled, target.scale),
                    "Clip transform",
                )?;
                changed = true;
            }
        }
        if changed {
            // Cache only modified locals. Rebuild the whole hierarchy even
            // when an unchanged child inherits motion from its parent.
            let mut swap = |definition: &mut NativeRigDefinition| {
                for (target, &delta) in self.targets.iter_mut().zip(sample.joints) {
                    if target.published != delta {
                        std::mem::swap(&mut target.pending, &mut definition.locals[target.node]);
                    }
                }
            };
            swap(&mut self.definition);
            if let Err(e) = self.candidate.deform(&self.definition) {
                swap(&mut self.definition);
                return Err(e);
            }
            for (target, &delta) in self.targets.iter_mut().zip(sample.joints) {
                target.published = delta;
            }
        } else {
            self.reused += 1;
        }
        self.clock = Clock {
            ticks,
            alpha,
            time_ticks: sample.time_ticks,
        };
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        let mut keys = 0;
        let tracks: Vec<_> = self
            .clip
            .bindings()
            .map(|(slot, track)| {
                keys += track.curve.keys().len();
                json!({
                    "node": track.node, "channel": track.channel,
                    "value": self.targets[slot].published.value(track.channel),
                    "keys": track.curve.keys().len()
                })
            })
            .collect();
        json!({
            "duration_ticks": self.clip.duration_ticks(), "playback": self.clip.playback(),
            "time_ticks": self.clock.time_ticks, "completed_ticks": self.clock.ticks,
            "alpha": self.clock.alpha, "reused_samples": self.reused,
            "tracks": tracks, "bound_nodes": self.targets.len(),
            "evaluated_skins": self.candidate.outputs.len(),
            "boxed_state_bytes": std::mem::size_of::<Self>(),
            "target_capacity_bytes": self.targets.capacity() * std::mem::size_of::<Target>(),
            "binding_buffer_bytes": self.clip.buffer_bytes(),
            "curve_key_logical_bytes": keys * std::mem::size_of::<ScalarHermiteKey>(),
        })
    }
}
