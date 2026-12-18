//! Bind gesture targets only at installation. The parent supplies masks in
//! source node order (CharacterAnimator.cs, 41–63 in U3 SDK c8f74c43).
use super::{
    BoundClip, JointDelta, NativeRigDefinition, Playback, Player, PositionOnlyCharacterCache,
    Result, Sample, Target, bind,
};

#[derive(Debug)]
pub(super) struct Gesture {
    clip: BoundClip,
    pub(super) scales: Vec<native_engine::animation_clip::AttachmentScale>,
    fade_ticks: u8,
    // At most one sample slot per target. Missing slots stay in locomotion.
    slots: Box<[Option<u8>]>,
}

pub(super) struct Pose<'a> {
    slots: &'a [Option<u8>],
    pub(super) sample: Sample<'a>,
    pub(super) weight: f32,
}

impl Pose<'_> {
    pub(super) fn delta(&self, target: usize) -> Option<JointDelta> {
        self.slots[target].map(|i| self.sample.joints[usize::from(i)])
    }
}

impl Gesture {
    fn new(
        cache: &PositionOnlyCharacterCache,
        definition: &NativeRigDefinition,
        targets: &[Target],
        file: &[u8],
        selected: &[bool],
        loop_fade: Option<u8>,
    ) -> Result<Self> {
        let nodes = &cache.data().nodes;
        if selected.len() != nodes.len()
            || nodes
                .iter()
                .zip(selected)
                .any(|(node, pick)| *pick && node.parent.is_none())
        {
            return Err("Invalid gesture node mask".into());
        }
        use super::super::packed;
        let (clip, scales) = if file.starts_with(packed::MAGIC) {
            packed::bind(file, cache, definition, selected)?
        } else {
            (bind(file, cache, definition)?, Vec::new())
        };
        let expected = if loop_fade.is_some() {
            Playback::Loop
        } else {
            Playback::Once
        };
        if clip.playback() != expected {
            return Err("Gesture playback disagrees with catalog".into());
        }
        let mut slots = vec![None; targets.len()];
        for (index, node) in clip.nodes().enumerate() {
            if !selected[node] {
                continue;
            }
            let target = targets
                .iter()
                .position(|t| t.node == node)
                .ok_or("Gesture joint missing from ground set")?;
            slots[target] = Some(u8::try_from(index).map_err(|_| "Gesture joint slot overflow")?);
        }
        if slots.iter().all(Option::is_none) {
            return Err("Gesture has no tracks on the selected branches".into());
        }
        Ok(Self {
            clip,
            scales,
            fade_ticks: loop_fade.unwrap_or_default(),
            slots: slots.into_boxed_slice(),
        })
    }

    pub(super) fn sample(
        &mut self,
        definition: &NativeRigDefinition,
        ticks: u64,
        alpha: f32,
    ) -> Result<Pose<'_>> {
        // The last tick is inclusive. (duration + 1, 0) aliases its exact end.
        let end = u64::from(self.clip.duration_ticks());
        if self.clip.playback() == Playback::Once
            && ticks > end
            && !(ticks == end + 1 && alpha == 0.)
        {
            return Err("Gesture time exceeds clip duration".into());
        }
        let sample = self
            .clip
            .sample(&definition.skeleton, ticks, alpha)
            .map_err(|e| format!("Gesture clip: {e}"))?;
        let weight = if self.fade_ticks == 0 || ticks > u64::from(self.fade_ticks) {
            1.
        } else if ticks == 0 {
            0.
        } else {
            (ticks as f32 - 1. + alpha) / f32::from(self.fade_ticks)
        };
        Ok(Pose {
            weight,
            slots: &self.slots,
            sample,
        })
    }
}

impl Player {
    #[cfg(test)]
    pub(in crate::character_cpu::bridge) fn bind_gestures(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        files: &[&[u8]],
        selected: &[&[bool]],
    ) -> Result<Vec<u32>> {
        self.bind_bank(cache, files, selected, &vec![None; files.len()])
    }
    pub(in crate::character_cpu::bridge) fn bind_bank(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        files: &[&[u8]],
        selected: &[&[bool]],
        fades: &[Option<u8>],
    ) -> Result<Vec<u32>> {
        if self.generation != *cache.generation() {
            return Err("Gesture cache generation mismatch".into());
        }
        if files.len() != selected.len()
            || files.len() != fades.len()
            || !(1..=crate::animation_set::MAX_OVERLAYS).contains(&files.len())
        {
            return Err("Invalid gesture bank size".into());
        }
        let prepare = |index: usize| {
            Gesture::new(
                cache,
                &self.definition,
                &self.targets,
                files[index],
                selected[index],
                fades[index],
            )
            .map_err(|e| format!("Gesture {index}: {e}"))
        };
        // A rejected file must not replace any existing binding.
        let clips = (0..files.len()).map(prepare).collect::<Result<Vec<_>>>()?;
        let durations = clips.iter().map(|g| g.clip.duration_ticks()).collect();
        self.gestures = Some(clips.into_boxed_slice());
        Ok(durations)
    }
}
