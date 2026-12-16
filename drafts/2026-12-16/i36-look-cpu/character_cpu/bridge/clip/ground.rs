//! Native-time stance cycles. Bind once and sample only visible contributions.
mod gestures;
mod look;
use super::{
    BoundClip, Candidate, JointDelta, NativeRigDefinition, Playback, PositionOnlyCharacterCache,
    Result, Target, bind, commit_pose, native, new_target,
};
use native_engine::animation_clip::Sample;
use serde_json::{Value, json};

// Fixed upper bound for both layouts. The installed clips define the active width.
const MAX_CLIPS: usize = crate::character_cpu::GROUND_ROLES.len();

#[derive(Debug, Default)]
struct Last {
    times: [Option<f32>; MAX_CLIPS],
    weights: [f32; MAX_CLIPS],
    ticks: u64,
    alpha: f32,
    reused: u64,
    gesture: Option<(usize, f32)>,
    look: Option<look::Applied>,
}

#[derive(Debug)]
pub(in crate::character_cpu::bridge) struct Player {
    pub(in crate::character_cpu::bridge) candidate: Candidate,
    definition: NativeRigDefinition,
    generation: [u8; 32],
    gestures: Option<Box<[gestures::Gesture; 2]>>,
    look: look::Layer,
    clips: Vec<BoundClip>,
    targets: Vec<Target>,
    // At most 64 joint slots in a single clip. None means rest in that clip.
    slots: Vec<[Option<u8>; MAX_CLIPS]>,
    last: Last,
}

impl Player {
    pub(in crate::character_cpu::bridge) fn new(
        bytes: &[Vec<u8>],
        cache: &PositionOnlyCharacterCache,
        definition: NativeRigDefinition,
        candidate: Candidate,
    ) -> Result<Self> {
        crate::character_cpu::check_ground_count(bytes.len())?;
        let mut clips = Vec::with_capacity(bytes.len());
        let mut slots = Vec::with_capacity(cache.data().nodes.len());
        let mut targets: Vec<Target> = Vec::with_capacity(cache.data().nodes.len());
        for (index, bytes) in bytes.iter().enumerate() {
            let clip =
                bind(bytes, cache, &definition).map_err(|e| format!("Ground clip {index}: {e}"))?;
            if clip.playback() != Playback::Loop {
                return Err(format!("Ground clip {index} must loop"));
            }
            for (slot, node) in clip.nodes().enumerate() {
                let target = match targets.iter().position(|t| t.node == node) {
                    Some(t) => t,
                    None => {
                        targets.push(new_target(cache, &definition, node)?);
                        slots.push([None; MAX_CLIPS]);
                        targets.len() - 1
                    }
                };
                slots[target][index] =
                    Some(u8::try_from(slot).map_err(|_| "Ground joint slot overflow")?);
            }
            clips.push(clip);
        }
        let mut player = Self {
            look: look::Layer::new(cache, &targets)?,
            clips,
            slots,
            targets,
            candidate,
            definition,
            generation: *cache.generation(),
            gestures: None,
            last: Last::default(),
        };
        let mut stand = [0.; MAX_CLIPS];
        stand[0] = 1.;
        player.evaluate(0, 0., &stand[..bytes.len()], None)?;
        player.last.reused = 0;
        Ok(player)
    }

    pub(in crate::character_cpu::bridge) fn sample_layered<const N: usize>(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: [f32; N],
        gesture: Option<(usize, u64, f32)>,
    ) -> Result<()> {
        self.evaluate(ticks, alpha, &weights, gesture)
    }

    fn evaluate(
        &mut self,
        ticks: u64,
        alpha: f32,
        weights: &[f32],
        gesture: Option<(usize, u64, f32)>,
    ) -> Result<()> {
        // GroundBlend apportions exactly 2^24 parts. Reject malformed input
        // before any player or published pose can change.
        if weights.len() != self.clips.len()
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
            ..Last::default()
        };
        last.weights[..weights.len()].copy_from_slice(weights);
        let layer = if let Some((slot, elapsed, fraction)) = gesture {
            let clip = self
                .gestures
                .as_mut()
                .and_then(|pair| pair.get_mut(slot))
                .ok_or("Gesture slot is not bound")?;
            let pose = clip.sample(&self.definition, elapsed, fraction)?;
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
        for (index, (t, slots)) in self.targets.iter_mut().zip(&self.slots).enumerate() {
            let delta = if let Some(joint) = layer.as_ref().and_then(|p| p.delta(index)) {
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
                delta
            };
            t.pending = native(
                delta.blend_local(JointDelta::default(), 0., t.rest, t.unscaled, t.scale),
                "Ground local",
            )?;
            self.look.record_scale(t, delta);
            t.dirty = self.definition.locals[t.node] != t.pending;
        }
        // The gesture clock owns the playing decision at this exact sample.
        last.look = self
            .look
            .apply(&self.definition, &mut self.targets, layer.is_some())?;
        if !commit_pose(&mut self.targets, &mut self.definition, &mut self.candidate)? {
            last.reused += 1;
        }
        self.last = last;
        Ok(())
    }

    pub(in crate::character_cpu::bridge) fn report(&self) -> Value {
        let count = self.clips.len();
        let mut report = json!({
            "completed_ticks":self.last.ticks,"alpha":self.last.alpha,"time_ticks":&self.last.times[..count],
            "weights":&self.last.weights[..count],"phase_source":"native_ticks",
            "duration_ticks":self.clips.iter().map(BoundClip::duration_ticks).collect::<Vec<_>>(),
            "binding_buffer_bytes":self.clips.iter().map(BoundClip::buffer_bytes).collect::<Vec<_>>(),
            "target_capacity_bytes":self.targets.capacity()*size_of::<Target>()+self.slots.capacity()*size_of::<[Option<u8>;MAX_CLIPS]>(),
            "bound_nodes":self.targets.len(),"evaluated_skins":self.candidate.outputs.len(),
            "reused_samples":self.last.reused
        });
        if let Some(applied) = self.last.look {
            report["look"] = json!(applied);
        }
        if let Some((slot, time)) = self.last.gesture {
            report["gesture"] = json!({"slot":slot, "time_ticks":time});
        }
        report
    }
}
