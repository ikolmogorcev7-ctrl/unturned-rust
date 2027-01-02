//! Native-time stance cycles. Bind once and sample only visible contributions.
mod gestures;
mod look;
use super::{
    BoundClip, Candidate, JointDelta, NativeRigDefinition, Playback, PositionOnlyCharacterCache,
    Result, Target, bind, commit_pose, native, new_target,
};
use native_engine::animation_clip::Sample;
use serde_json::{Value, json};
use std::sync::Arc;

// Bounded scratch space for simultaneous contributors. The descriptor owns
// role names and completeness. Never reserve a full bank per joint.
use crate::animation_set::MAX_CYCLES as MAX_CLIPS;

#[derive(Debug, Default)]
struct Last {
    times: [Option<f32>; MAX_CLIPS],
    weights: [f32; MAX_CLIPS],
    ticks: u64,
    alpha: f32,
    reused: u64,
    gesture: Option<(usize, f32)>,
    pitch_degrees: Option<f32>,
    follower_skip: Option<&'static str>,
    follower_skips: u64,
}

#[derive(Debug)]
pub(in crate::character_cpu::bridge) struct Player {
    pub(in crate::character_cpu::bridge) candidate: Candidate,
    definition: NativeRigDefinition,
    generation: [u8; 32],
    gestures: Option<Arc<[Arc<gestures::Gesture>]>>,
    gesture_scratch: Vec<JointDelta>,
    clips: Vec<BoundClip>,
    targets: Vec<Target>,
    lean_target: Option<usize>,
    look_rig: Option<look::Rig>,
    pub(in crate::character_cpu::bridge) look: Option<crate::look_pose::LookState>,
    pub(in crate::character_cpu::bridge) lean_radians: f32,
    // At most 64 joint slots in a single clip. None means rest in that clip.
    slots: Vec<Option<u8>>,
    last: Last,
}

impl Player {
    pub(in crate::character_cpu::bridge) fn new(
        bytes: &[Vec<u8>],
        initial: usize,
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        if !(1..=MAX_CLIPS).contains(&bytes.len()) || initial >= bytes.len() {
            return Err("Invalid base layer clip budget".into());
        }
        let mut clips = Vec::with_capacity(bytes.len());
        let mut slots = Vec::with_capacity(cache.data().nodes.len() * bytes.len());
        let mut targets: Vec<Target> = Vec::with_capacity(cache.data().nodes.len());
        for (index, encoded) in bytes.iter().enumerate() {
            let clip = bind(encoded, cache, &definition)
                .map_err(|e| format!("Ground clip {index}: {e}"))?;
            if clip.playback() != Playback::Loop {
                return Err(format!("Ground clip {index} must loop"));
            }
            for (slot, node) in clip.nodes().enumerate() {
                let target = match targets.iter().position(|t| t.node == node) {
                    Some(t) => t,
                    None => {
                        targets.push(new_target(cache, &definition, node)?);
                        slots.resize(slots.len() + bytes.len(), None);
                        targets.len() - 1
                    }
                };
                slots[target * bytes.len() + index] =
                    Some(u8::try_from(slot).map_err(|_| "Ground joint slot overflow")?);
            }
            clips.push(clip);
        }
        let mut player = Self {
            clips,
            slots,
            targets,
            lean_target: None,
            look_rig: None,
            look: None,
            lean_radians: 0.,
            candidate,
            definition,
            generation: *cache.generation(),
            gestures: None,
            gesture_scratch: Vec::new(),
            last: Last::default(),
        };
        let mut weights = [0.; MAX_CLIPS];
        weights[initial] = 1.;
        player.sample_layered(0, 0., &weights[..bytes.len()], None)?;
        player.last.reused = 0;
        Ok(player)
    }

    pub(in crate::character_cpu::bridge) fn bind_lean(&mut self, node: usize) -> Result<()> {
        let slot = self
            .targets
            .iter()
            .position(|t| t.node == node)
            .ok_or("Lean joint must be a bound cycle target")?;
        self.lean_target = Some(slot);
        Ok(())
    }

    pub(in crate::character_cpu::bridge) fn sample_layered(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: &[f32],
        gesture: Option<(usize, u64, f32)>,
    ) -> Result<()> {
        self.sample_weighted(ticks, alpha, weights, gesture, None)
    }
    pub(in crate::character_cpu::bridge) fn sample_weighted(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: &[f32],
        gesture: Option<(usize, u64, f32)>,
        blend: Option<(usize, f32)>,
    ) -> Result<()> {
        // GroundBlend apportions exactly 2^24 parts. Reject malformed input
        // before any player or published pose can change.
        if blend.is_some_and(|(_, w)| !(0.0..=1.0).contains(&w))
            || weights.len() != self.clips.len()
            || !(0.0..=1.0).contains(&alpha)
            || weights.iter().any(|w| !(0.0..=1.0).contains(w))
            || weights.iter().copied().sum::<f32>() != 1.
        {
            return Err("Invalid ground pose weights or fraction".into());
        }
        let mut last = Last {
            ticks,
            alpha,
            reused: self.last.reused,
            follower_skips: self.last.follower_skips,
            ..Last::default()
        };
        last.weights[..weights.len()].copy_from_slice(weights);
        let layer = if let Some((slot, elapsed, fraction)) = gesture {
            let clip = self
                .gestures
                .as_ref()
                .and_then(|pair| pair.get(slot))
                .ok_or("Gesture slot is not bound")?;
            let pose = clip.sample(&mut self.gesture_scratch, elapsed, fraction)?;
            last.gesture = Some((slot, pose.sample.time_ticks));
            Some(pose)
        } else {
            None
        };
        let mut active: [Option<(usize, f32, Sample<'_>)>; MAX_CLIPS] =
            std::array::from_fn(|_| None);
        let mut sum = 0.;
        let mut count = 0;
        for (i, (clip, &weight)) in self.clips.iter_mut().zip(weights).enumerate() {
            if weight == 0. {
                continue;
            }
            let pose = clip
                .sample(&self.definition.skeleton, ticks, alpha)
                .map_err(|e| format!("Ground clip {i}: {e}"))?;
            last.times[i] = Some(pose.time_ticks);
            sum += weight;
            active[count] = Some((i, weight / sum, pose));
            count += 1;
        }
        // Fold in stable channel order, using a normalized fraction of the
        // running sum. No matrix interpolation or per-frame heap allocation.
        for (index, (t, slots)) in self
            .targets
            .iter_mut()
            .zip(self.slots.chunks_exact(weights.len()))
            .enumerate()
        {
            let overlay = layer.as_ref().and_then(|p| {
                p.delta(index).map(|d| {
                    let amount = blend
                        .filter(|(fixed, _)| *fixed != t.node)
                        .map_or(1., |(_, weight)| weight);
                    (d, p.weight * amount)
                })
            });
            let delta = if let Some((joint, 1.)) = overlay {
                joint
            } else {
                let mut delta = JointDelta::default();
                for (i, ratio, pose) in active[..count].iter().flatten() {
                    let next = slots[*i]
                        .map(|s| pose.joints[usize::from(s)])
                        .unwrap_or_default();
                    delta = if *ratio == 1. {
                        next
                    } else {
                        native(delta.blend(next, *ratio), "Ground blend")?
                    };
                }
                if let Some((joint, weight)) = overlay {
                    native(delta.blend(joint, weight), "Gesture entry")?
                } else {
                    delta
                }
            };
            // Always start with this frame's mixed pose. Never accumulate the
            // correction in the skeleton or re-apply it to camera-space arms.
            let delta = if self.lean_target == Some(index) && self.lean_radians != 0. {
                let rotation = glam::Quat::from_rotation_z(self.lean_radians);
                native(delta.rotate_local(rotation.to_array()), "Lean joint")?
            } else {
                delta
            };
            t.channels = delta;
            t.pending = native(
                delta.blend_local(JointDelta::default(), 0., t.rest, t.unscaled, t.scale),
                "Ground local",
            )?;
        }
        if let (Some(rig), Some(state)) = (&self.look_rig, self.look) {
            last.pitch_degrees = Some(state.pitch_degrees());
            last.follower_skip = rig.apply(&mut self.targets, state, layer.is_some())?;
            last.follower_skips += u64::from(last.follower_skip.is_some());
        }
        for t in &mut self.targets {
            t.dirty = self.definition.locals[t.node] != t.pending;
        }
        if !commit_pose(&mut self.targets, &mut self.definition, &mut self.candidate)? {
            last.reused += 1;
        }
        self.last = last;
        Ok(())
    }

    pub(in crate::character_cpu::bridge) fn overlay_phase(&self) -> Option<(usize, f32)> {
        self.last.gesture
    }

    pub(in crate::character_cpu::bridge) fn attachment_scale(
        &self,
        node: usize,
    ) -> Result<[f32; 3]> {
        if let Some((slot, time)) = self.last.gesture
            && let Some(curve) = self
                .gestures
                .as_ref()
                .and_then(|bank| bank.get(slot))
                .and_then(|gesture| gesture.scales.iter().find(|curve| curve.node() == node))
        {
            return curve.sample(time).map_err(|e| e.to_string());
        }
        Ok([1.; 3])
    }

    pub(in crate::character_cpu::bridge) fn spine(&self) -> Option<usize> {
        self.look_rig
            .as_ref()
            .map(|rig| rig.nodes(&self.targets)[0])
    }
    pub(in crate::character_cpu::bridge) fn report(&self) -> Value {
        let count = self.clips.len();
        let mut report = json!({
            "completed_ticks":self.last.ticks,"alpha":self.last.alpha,"time_ticks":&self.last.times[..count],
            "weights":&self.last.weights[..count],"phase_source":"native_ticks",
            "duration_ticks":self.clips.iter().map(BoundClip::duration_ticks).collect::<Vec<_>>(),
            "binding_buffer_bytes":self.clips.iter().map(BoundClip::buffer_bytes).collect::<Vec<_>>(),
            "target_capacity_bytes":self.targets.capacity()*size_of::<Target>()+self.slots.capacity()*size_of::<Option<u8>>(),
            "bound_nodes":self.targets.len(),"evaluated_skins":self.candidate.outputs.len(),
            "reused_samples":self.last.reused
        });
        if let Some(slot) = self.lean_target {
            report["lean_joint"] = json!(self.targets[slot].node);
            report["lean_degrees"] = json!(self.lean_radians.to_degrees());
        }
        if let Some(rig) = &self.look_rig {
            let [spine, head] = rig.nodes(&self.targets);
            report["lean_joint"] = json!(spine);
            report["lean_degrees"] = json!(self.lean_radians.to_degrees());
            report["look"] = json!({"head":head, "pitch_degrees":self.last.pitch_degrees, "follower_skip":self.last.follower_skip, "follower_skips": self.last.follower_skips});
        }
        if let Some((slot, time)) = self.last.gesture {
            report["gesture"] = json!({"slot":slot, "time_ticks":time});
        }
        report
    }
}
