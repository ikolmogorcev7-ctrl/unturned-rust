//! Adapter for authored native curves. JSON and cache identities stop here.
mod identity;
mod rotation;
mod vector;
mod walk;
use super::{
    Affine, Candidate, NativeRigDefinition, PositionOnlyCharacterCache, Result, native,
    unscaled_local,
};
use native_engine::{
    animation_clip::{
        BoundClip, Channel, JointDelta, MAX_KEYS, MAX_TRACKS, Playback, Track, VectorKind,
    },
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
use walk::Walk;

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
    #[serde(default, deserialize_with = "group_list")]
    rotations: Option<Vec<Record<rotation::Input>>>,
    #[serde(default, deserialize_with = "group_list")]
    vectors: Option<Vec<Record<vector::Input>>>,
}

// Missing and null have different meanings. Reject explicit null for every version.
fn group_list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<Record<T>>>, D::Error> {
    Vec::deserialize(d).map(Some)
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
    let (rotations, vectors) = match (input.schema, input.rotations, input.vectors) {
        (1, None, None) => (Vec::new(), Vec::new()),
        (2, Some(r), None) if !r.is_empty() => (r, Vec::new()),
        (3, r, Some(v)) if !v.is_empty() => (r.unwrap_or_default(), v),
        _ => return Err("Unsupported joint clip schema or channel list".into()),
    };
    let generation = crate::character_cpu::parse_generation(input.generation)?;
    if generation != *cache.generation() {
        return Err("Joint clip generation mismatch".into());
    }
    if !(1..=MAX_TRACKS).contains(&(input.tracks.len() + rotations.len() + vectors.len())) {
        return Err("Expected 1..64 joint clip tracks".into());
    }
    let nodes = identity::resolve(cache, generation, &rotations, &vectors)?;
    let (rotation_nodes, vector_nodes) = nodes.split_at(rotations.len());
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
    let rotations = rotation::prepare(
        rotations,
        rotation_nodes,
        cache,
        input.duration_ticks,
        input.playback,
        total,
    )?;
    total += rotations.iter().map(|r| r.keys.len()).sum::<usize>();
    let vectors = vector::prepare(
        vectors,
        vector_nodes,
        cache,
        input.duration_ticks,
        input.playback,
        total,
    )?;
    BoundClip::bind_trs(
        definition.skeleton.clone(),
        input.duration_ticks,
        input.playback,
        tracks,
        rotations,
        vectors,
    )
    .map_err(|e| e.to_string())
}

#[derive(Debug)]
struct Target {
    node: usize,
    rest: Affine,
    unscaled: Affine,
    scale: [f32; 3],
    walk_slot: Option<usize>,
    published: JointDelta,
    pending: Affine,
    dirty: bool,
}

#[derive(Debug, Default)]
struct Clock {
    ticks: u64,
    alpha: f32,
    time_ticks: Option<f32>,
    walk_time: Option<f32>,
    walk_weight: f32,
}

#[derive(Debug)]
pub(super) struct ClipPlayer {
    pub(super) definition: NativeRigDefinition,
    pub(super) candidate: Candidate,
    clip: BoundClip,
    walk: Option<Box<Walk>>,
    targets: Vec<Target>,
    clock: Clock,
    reused: u64,
}

impl ClipPlayer {
    pub(super) fn new(
        bytes: &[u8],
        walk_bytes: Option<&[u8]>,
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        let clip = bind(bytes, cache, &definition)?;
        let walk = walk_bytes
            .map(|input| {
                let second = bind(input, cache, &definition)?;
                Walk::new(&clip, second).map(Box::new)
            })
            .transpose()?;
        let mut targets = Vec::new();
        let limit = clip.joint_count() + walk.as_ref().map_or(0, |w| w.clip.joint_count());
        targets
            .try_reserve_exact(limit)
            .map_err(|_| "Cannot reserve joint targets")?;
        if targets.capacity() > limit {
            return Err("Clip target capacity exceeds budget".into());
        }
        let target = |node: usize, walk_slot| -> Result<Target> {
            let source = &cache.data().nodes[node];
            let rest = definition.locals[node];
            Ok(Target {
                walk_slot,
                node,
                rest,
                unscaled: unscaled_local(source)?,
                scale: source.scale_bits.map(f32::from_bits),
                published: JointDelta::default(),
                pending: rest,
                dirty: false,
            })
        };
        // Idle slots form a stable prefix. Append walk-only joints and resolve
        // the secondary slots once. Missing joints get the rest transform.
        for node in clip.nodes() {
            targets.push(target(node, None)?);
        }
        if let Some(walk) = &walk {
            for (slot, node) in walk.clip.nodes().enumerate() {
                if let Some(existing) = targets.iter_mut().find(|t| t.node == node) {
                    existing.walk_slot = Some(slot);
                } else {
                    targets.push(target(node, Some(slot))?);
                }
            }
        }
        let mut player = Self {
            definition,
            candidate,
            clip,
            walk,
            targets,
            clock: Clock::default(),
            reused: 0,
        };
        // Install the first keyed pose, even for clips with a nonzero start.
        player.sample(0, 0.)?;
        player.reused = 0;
        Ok(player)
    }

    pub(super) fn is_paired(&self) -> bool {
        self.walk.is_some()
    }

    pub(super) fn record_motion(&mut self, moving: bool) {
        if let Some(walk) = &mut self.walk {
            walk.record(moving);
        }
    }

    pub(super) fn record_step_motion(
        &mut self,
        moving: bool,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        if let Some(walk) = &mut self.walk {
            walk.record_step(moving, timing);
        }
    }

    pub(super) fn sample(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&alpha) {
            return Err("Invalid clip sample fraction".into());
        }
        let (weight, second) = match &mut self.walk {
            Some(walk) => walk.sample(&self.definition.skeleton, alpha)?,
            None => (0., None),
        };
        // At the endpoints an unused clip must not waste work or reject
        // the entire pose because of an overshoot outside its visible phase.
        let idle = if weight == 1. {
            None
        } else {
            Some(
                self.clip
                    .sample(&self.definition.skeleton, ticks, alpha)
                    .map_err(|e| e.to_string())?,
            )
        };
        let joints = idle.as_ref().map_or(&[][..], |sample| sample.joints);
        let mut changed = false;
        for (index, target) in self.targets.iter_mut().enumerate() {
            let delta = joints.get(index).copied().unwrap_or_default();
            if weight == 0. && self.clock.walk_weight == 0. && target.published == delta {
                target.dirty = false;
                continue;
            }
            let other = target
                .walk_slot
                .and_then(|slot| second.as_ref().map(|s| s.joints[slot]))
                .unwrap_or_default();
            target.pending = native(
                delta.blend_local(other, weight, target.rest, target.unscaled, target.scale),
                "Clip transform",
            )?;
            target.dirty = self.definition.locals[target.node] != target.pending;
            changed |= target.dirty;
        }
        if changed {
            // All joint matrices are ready. Neither the clock nor any output
            // becomes visible unless every skin completes the same update.
            let mut swap = |definition: &mut NativeRigDefinition| {
                for target in self.targets.iter_mut().filter(|t| t.dirty) {
                    std::mem::swap(&mut target.pending, &mut definition.locals[target.node]);
                }
            };
            swap(&mut self.definition);
            if let Err(e) = self.candidate.deform(&self.definition) {
                swap(&mut self.definition);
                return Err(e);
            }
        } else {
            self.reused += 1;
        }
        for (target, &delta) in self.targets.iter_mut().zip(joints) {
            target.published = delta;
        }
        self.clock = Clock {
            ticks,
            alpha,
            time_ticks: idle.map(|s| s.time_ticks),
            walk_time: second.map(|s| s.time_ticks),
            walk_weight: weight,
        };
        Ok(())
    }

    pub(super) fn report(&self) -> Value {
        let mut keys = 0;
        let mut tracks: Vec<_> = self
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
        tracks.extend(self.clip.rotations().map(|(slot, r)| {
            json!({
                "node":r.node, "channel":"xyzw", "value":self.targets[slot].published.xyzw(),
                "keys":r.keys.len()
            })
        }));
        tracks.extend(self.clip.vectors().map(|(slot, v)| {
            let delta = self.targets[slot].published;
            let value = match v.kind {
                VectorKind::Translation => delta.translation(),
                VectorKind::Scale => delta.scale_factor(),
            };
            json!({"node":v.node, "channel":v.kind, "value":value, "keys":v.keys.len()})
        }));
        let mut report = json!({
            "duration_ticks": self.clip.duration_ticks(), "playback": self.clip.playback(),
            "time_ticks": self.clock.time_ticks, "completed_ticks": self.clock.ticks,
            "alpha": self.clock.alpha, "reused_samples": self.reused,
            "tracks": tracks, "bound_nodes": self.targets.len(),
            "evaluated_skins": self.candidate.outputs.len(),
            "boxed_state_bytes": std::mem::size_of::<Self>(),
            "target_capacity_bytes": self.targets.capacity() * std::mem::size_of::<Target>(),
            "binding_buffer_bytes": self.clip.buffer_bytes(),
            "curve_key_logical_bytes": keys * std::mem::size_of::<ScalarHermiteKey>() + rotation::key_bytes(&self.clip) + vector::key_bytes(&self.clip),
        });
        if let Some(walk) = &self.walk {
            // The input channels cannot describe a blended quaternion. Label
            // them explicitly, and publish only the last committed sample.
            let inputs = report["tracks"].take();
            if let Some(fields) = report.as_object_mut() {
                fields.remove("tracks");
                fields.insert(
                    "idle_tracks".to_owned(),
                    if self.clock.time_ticks.is_some() {
                        inputs
                    } else {
                        Value::Null
                    },
                );
            }
            let keys: usize = walk
                .clip
                .bindings()
                .map(|(_, t)| t.curve.keys().len())
                .sum();
            report["walk"] = json!({
                "time_ticks": self.clock.walk_time,
                "weight": self.clock.walk_weight,
                "duration_ticks": walk.clip.duration_ticks(),
                "fade_ticks": walk::FADE_STEPS,
                "bound_nodes": walk.clip.joint_count(),
                "boxed_state_bytes": std::mem::size_of::<Walk>(),
                "binding_buffer_bytes": walk.clip.buffer_bytes(),
                "curve_key_logical_bytes": keys * std::mem::size_of::<ScalarHermiteKey>() + rotation::key_bytes(&walk.clip) + vector::key_bytes(&walk.clip),
            });
            if walk.step_sync() {
                report["walk"]["phase_source"] = json!("footstep_requests");
            }
        }
        report
    }
}
