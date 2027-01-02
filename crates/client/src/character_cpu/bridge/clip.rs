//! Adapter for authored native curves. JSON and cache identities stop here.
pub(super) mod ground;
mod identity;
pub(super) mod packed;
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

// The stock 178-tick drink uses 67,234 bytes. Keep track and key caps unchanged.
pub(in crate::character_cpu) const MAX_BYTES: usize = 68 * 1024;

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
    movement_slots: [Option<usize>; 2],
    channels: JointDelta,
    pending: Affine,
    dirty: bool,
}

fn new_target(
    cache: &PositionOnlyCharacterCache,
    definition: &NativeRigDefinition,
    node: usize,
) -> Result<Target> {
    let source = &cache.data().nodes[node];
    let rest = definition.locals[node];
    Ok(Target {
        movement_slots: [None; 2],
        node,
        rest,
        unscaled: unscaled_local(source)?,
        scale: source.scale_bits.map(f32::from_bits),
        channels: JointDelta::default(),
        pending: rest,
        dirty: false,
    })
}

fn commit_pose(
    targets: &mut [Target],
    definition: &mut NativeRigDefinition,
    candidate: &mut Candidate,
) -> Result<bool> {
    if !targets.iter().any(|target| target.dirty) {
        return Ok(false);
    }
    // All joint matrices are ready. Neither the clock nor any output
    // becomes visible unless every skin completes the same update.
    let mut swap = |definition: &mut NativeRigDefinition| {
        for target in targets.iter_mut().filter(|t| t.dirty) {
            std::mem::swap(&mut target.pending, &mut definition.locals[target.node]);
        }
    };
    swap(definition);
    if let Err(e) = candidate.deform(definition) {
        swap(definition);
        return Err(e);
    }
    Ok(true)
}

#[derive(Debug, Default)]
struct Clock {
    ticks: u64,
    alpha: f32,
    time_ticks: Option<f32>,
    walk_time: Option<f32>,
    run_time: Option<f32>,
    movement_weight: f32,
    run_fraction: f32,
    synced: bool,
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
        run_bytes: Option<&[u8]>,
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        let clip = bind(bytes, cache, &definition)?;
        let walk = walk_bytes
            .map(|input| {
                let second = bind(input, cache, &definition)?;
                let run = run_bytes
                    .map(|bytes| bind(bytes, cache, &definition))
                    .transpose()?;
                Walk::new(&clip, second, run).map(Box::new)
            })
            .transpose()?;
        let mut targets = Vec::new();
        let limit = clip.joint_count()
            + walk.as_ref().map_or(0, |w| {
                w.clip.joint_count() + w.run.as_deref().map_or(0, BoundClip::joint_count)
            });
        targets
            .try_reserve_exact(limit)
            .map_err(|_| "Cannot reserve joint targets")?;
        if targets.capacity() > limit {
            return Err("Clip target capacity exceeds budget".into());
        }
        let target = |node| new_target(cache, &definition, node);
        // Preserve the idle prefix and bind each gait once. A missing joint
        // contributes its rest transform, even if only one gait uses it.
        for node in clip.nodes() {
            targets.push(target(node)?);
        }
        if let Some(walk) = &walk {
            for (gait, source) in std::iter::once(&walk.clip)
                .chain(walk.run.as_deref())
                .enumerate()
            {
                for (slot, node) in source.nodes().enumerate() {
                    let i = match targets.iter().position(|t| t.node == node) {
                        Some(i) => i,
                        None => {
                            targets.push(target(node)?);
                            targets.len() - 1
                        }
                    };
                    targets[i].movement_slots[gait] = Some(slot);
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
        sprinting: bool,
        timing: native_engine::motion_audio::FootstepTiming,
    ) {
        if let Some(walk) = &mut self.walk {
            walk.record_step(moving, sprinting, timing);
        }
    }

    pub(super) fn sample(&mut self, ticks: u64, alpha: f32) -> Result<()> {
        if !(0.0..=1.0).contains(&alpha) {
            return Err("Invalid clip sample fraction".into());
        }
        let movement = match &mut self.walk {
            Some(walk) => walk.sample(&self.definition.skeleton, alpha)?,
            None => walk::MovementSample::default(),
        };
        let weight = movement.weight;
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
        for (index, target) in self.targets.iter_mut().enumerate() {
            let delta = joints.get(index).copied().unwrap_or_default();
            if weight == 0. && self.clock.movement_weight == 0. && target.channels == delta {
                target.dirty = false;
                continue;
            }
            let other = movement.joint(target.movement_slots)?;
            target.pending = native(
                delta.blend_local(other, weight, target.rest, target.unscaled, target.scale),
                "Clip transform",
            )?;
            target.dirty = self.definition.locals[target.node] != target.pending;
        }
        if !commit_pose(&mut self.targets, &mut self.definition, &mut self.candidate)? {
            self.reused += 1;
        }
        for (target, &delta) in self.targets.iter_mut().zip(joints) {
            target.channels = delta;
        }
        self.clock = Clock {
            ticks,
            alpha,
            time_ticks: idle.map(|s| s.time_ticks),
            walk_time: movement.walk.map(|s| s.time_ticks),
            run_time: movement.run.map(|s| s.time_ticks),
            movement_weight: weight,
            run_fraction: movement.run_fraction,
            synced: movement.synced,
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
                    "value": self.targets[slot].channels.value(track.channel),
                    "keys": track.curve.keys().len()
                })
            })
            .collect();
        tracks.extend(self.clip.rotations().map(|(slot, r)| {
            json!({
                "node":r.node, "channel":"xyzw", "value":self.targets[slot].channels.xyzw(),
                "keys":r.keys.len()
            })
        }));
        tracks.extend(self.clip.vectors().map(|(slot, v)| {
            let delta = self.targets[slot].channels;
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
            let describe = |clip: &BoundClip, time: Option<f32>, weight: f32, bytes: usize| {
                let keys: usize = clip.bindings().map(|(_, t)| t.curve.keys().len()).sum();
                json!({
                    "time_ticks": time,
                    "weight": weight,
                    "duration_ticks": clip.duration_ticks(),
                    "fade_ticks": walk::FADE_STEPS,
                    "bound_nodes": clip.joint_count(),
                    "boxed_state_bytes": bytes,
                    "binding_buffer_bytes": clip.buffer_bytes(),
                    "curve_key_logical_bytes": keys * std::mem::size_of::<ScalarHermiteKey>() + rotation::key_bytes(clip) + vector::key_bytes(clip),
                })
            };
            let weight = self.clock.movement_weight;
            let share = self.clock.run_fraction;
            report["walk"] = describe(
                &walk.clip,
                self.clock.walk_time,
                weight * (1. - share),
                size_of::<Walk>(),
            );
            if self.clock.synced {
                report["walk"]["phase_source"] = json!("footstep_requests");
            }
            if let Some(run) = &walk.run {
                report["run"] = describe(
                    run,
                    self.clock.run_time,
                    weight * share,
                    size_of::<BoundClip>(),
                );
                if self.clock.synced {
                    report["run"]["phase_source"] = json!("footstep_requests");
                }
            }
        }
        report
    }
}
