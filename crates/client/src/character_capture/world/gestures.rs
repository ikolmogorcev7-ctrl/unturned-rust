//! Overlay one upper-body clip without resetting the simulation or base clip phase.
//! U3 SDK c8f74c43 PlayerAnimator.cs:769–777,1709–1710 and CharacterAnimator.cs:159–198.
use super::{CaptureMesh, Result};
use crate::{
    character_capture::{gesture_clock::GestureClock, gesture_mask::GestureMask},
    character_cpu::ClipFile,
};
use native_assets::cache::character::PositionOnlyCharacterCache;
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum GestureSmoke {
    Wave,
    Salute,
    Replace,
}

use crate::{
    animation_set::GestureClip,
    held_actions::{Change, HeldActions},
};

#[cfg(test)]
const WAVE: usize = 0;
#[cfg(test)]
const SALUTE: usize = 1;

/// Preserve the old descriptor and its diagnostics, not a limit on the bank.
pub(super) fn legacy([wave, salute]: [ClipFile; 2], roots: [u8; 3]) -> [GestureClip; 2] {
    [
        GestureClip {
            hold: None,
            id: "wave".into(),
            file: wave,
            roots: roots.map(u32::from).to_vec(),
        },
        GestureClip {
            hold: None,
            id: "salute".into(),
            file: salute,
            roots: vec![u32::from(roots[1])],
        },
    ]
}

pub(super) struct Gestures {
    clock: GestureClock<usize>,
    durations: Vec<u32>,
    pub(super) held: HeldActions,
    pub(super) names: Vec<String>,
    bindings: Vec<(KeyCode, usize)>,
    pub(super) hint: String,
}

impl Gestures {
    pub(super) fn prepare(
        cache: &PositionOnlyCharacterCache,
        mesh: &mut CaptureMesh,
        files: &[GestureClip],
        script: Option<GestureSmoke>,
        overrides: &[String],
    ) -> Result<Self> {
        let parents: Vec<_> = cache.data().nodes.iter().map(|n| n.parent).collect();
        let mut masks = Vec::with_capacity(files.len());
        for g in files {
            let mask = GestureMask::new(&parents, &g.roots)?;
            masks.push((0..parents.len()).map(|i| mask.contains(i)).collect());
        }
        let durations = mesh.install_gestures(cache, files, &masks)?;
        let names = files.iter().map(|g| g.id.clone()).collect();
        let mut layer = Self::new(names, durations, overrides)?;
        layer.held = HeldActions::new(files.iter().map(|g| g.hold).collect());
        // Scripts address IDs so keyboard remapping cannot change the probe.
        match script {
            Some(GestureSmoke::Wave) => layer.play("wave", 0)?,
            Some(GestureSmoke::Salute) => layer.play("salute", 0)?,
            Some(GestureSmoke::Replace) => {
                layer.play("wave", 0)?;
                layer.play("salute", 30)?;
            }
            None => {}
        }
        Ok(layer)
    }

    fn new(names: Vec<String>, durations: Vec<u32>, overrides: &[String]) -> Result<Self> {
        let mut bindings = Vec::new();
        let mut hint = String::from(" | ");
        let mut add = |key, slot, label: &str| {
            bindings.push((key, slot));
            hint.push_str(&format!("{label} {}, ", names[slot]));
        };
        let mut custom = Vec::new();
        for arg in overrides {
            let (label, id) = arg.split_once('=').ok_or("Expected gesture key KEY=id")?;
            let key = match label {
                "G" => KeyCode::KeyG,
                "J" => KeyCode::KeyJ,
                "F5" => KeyCode::F5,
                "F6" => KeyCode::F6,
                "F7" => KeyCode::F7,
                "F8" => KeyCode::F8,
                "F9" => KeyCode::F9,
                "F10" => KeyCode::F10,
                "F11" => KeyCode::F11,
                "F12" => KeyCode::F12,
                _ => return Err("Gesture keys: G, J or F5 through F12".into()),
            };
            let slot = names
                .iter()
                .position(|name| name == id)
                .ok_or("Unknown gesture id")?;
            if custom.iter().any(|&(k, s)| k == key || s == slot) {
                return Err("Duplicate gesture binding".into());
            }
            custom.push((key, slot));
            add(key, slot, label);
        }
        for (label, key, id) in [("G", KeyCode::KeyG, "wave"), ("J", KeyCode::KeyJ, "salute")] {
            if let Some(slot) = names.iter().position(|n| n == id)
                && !custom.iter().any(|&(k, s)| k == key || s == slot)
            {
                add(key, slot, label);
            }
        }
        hint.push_str("K cancel");
        Ok(Self {
            clock: GestureClock::new(),
            held: HeldActions::new(vec![None; durations.len()]),
            names,
            durations,
            bindings,
            hint,
        })
    }

    pub(super) fn select(&mut self, slot: usize, ticks: u64) -> Result<()> {
        self.durations.get(slot).ok_or("Gesture is not installed")?;
        match self.held.select(slot) {
            Some(Change::Start(i)) => self.clock.play(i, ticks, self.durations[i])?,
            Some(Change::Stop) => self.clock.cancel(ticks)?,
            None => {}
        }
        Ok(())
    }
    pub(super) fn resolve(
        &mut self,
        state: &native_engine::player::MotionState,
        ticks: u64,
    ) -> Result<()> {
        match self.held.resolve(state) {
            Some(Change::Start(i)) => self.clock.start(i, ticks, self.durations[i], true)?,
            Some(Change::Stop) => self.clock.cancel(ticks)?,
            None => {}
        }
        Ok(())
    }

    fn play(&mut self, id: &str, ticks: u64) -> Result<()> {
        let slot = self
            .names
            .iter()
            .position(|s| s == id)
            .ok_or("Script requires a missing gesture")?;
        self.select(slot, ticks)?;
        Ok(())
    }

    pub(super) fn press(&mut self, code: KeyCode, ticks: u64) -> Result<()> {
        if code == KeyCode::KeyK
            || (matches!(code, KeyCode::KeyX | KeyCode::KeyZ) && self.held.constrained())
        {
            self.held.cancel();
            self.clock.cancel(ticks)?;
        } else if let Some(&(_, slot)) = self.bindings.iter().find(|(k, _)| *k == code) {
            self.select(slot, ticks)?;
        }
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        self.held.cancel();
        self.clock.reset();
    }

    pub(super) fn is_playing(&self, ticks: u64) -> Result<bool> {
        Ok(self.clock.sample(ticks, 1.)?.is_some())
    }

    pub(super) fn sample(
        &self,
        mesh: &mut CaptureMesh,
        ticks: u64,
        alpha: f32,
        weights: impl AsRef<[f32]>,
    ) -> Result<()> {
        match self.clock.sample(ticks, alpha)? {
            Some(time) => {
                mesh.sample_gesture(ticks, alpha, weights, (time.id, time.ticks, time.alpha))?
            }
            None => mesh.sample_ground(ticks, alpha, weights)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_selects_by_id_and_detects_conflicts() {
        let setup = |args: &[&str]| {
            Gestures::new(
                vec!["hello".into(), "salute".into(), "wave".into()],
                vec![5, 7, 9],
                &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        let mut g = setup(&["F5=hello", "F7=wave"]).unwrap();
        g.press(KeyCode::KeyG, 1).unwrap();
        assert!(g.clock.sample(1, 1.).unwrap().is_none());
        for (i, key, slot) in [
            (2, KeyCode::F5, 0),
            (3, KeyCode::F7, 2),
            (4, KeyCode::KeyJ, 1),
        ] {
            g.press(key, i).unwrap();
            assert_eq!(g.clock.sample(i, 1.).unwrap().unwrap().id, slot);
        }
        g.press(KeyCode::KeyK, 5).unwrap();
        assert!(g.clock.sample(5, 1.).unwrap().is_none());
        for args in [
            vec!["K=hello"],
            vec!["F5=unknown"],
            vec!["F7=wave", "F7=hello"],
            vec!["G=hello", "F8=hello"],
        ] {
            assert!(setup(&args).is_err());
        }
    }

    #[test]
    fn only_the_current_branches_remain_after_replacement_and_cancellation() {
        let mut layer =
            Gestures::new(vec!["wave".into(), "salute".into()], vec![78, 98], &[]).unwrap();
        layer.press(KeyCode::KeyG, 0).unwrap();
        layer.press(KeyCode::KeyJ, 30).unwrap();
        assert_eq!(layer.clock.sample(30, 0.875).unwrap().unwrap().id, WAVE);
        let at = layer.clock.sample(30, 1.).unwrap().unwrap();
        assert_eq!((at.id, at.ticks), (SALUTE, 0));
        layer.press(KeyCode::KeyQ, 36).unwrap();
        assert_eq!(layer.clock.sample(36, 1.).unwrap().unwrap().ticks, 6);
        layer.press(KeyCode::KeyK, 37).unwrap();
        assert!(layer.clock.sample(37, 1.).unwrap().is_none());
        layer.press(KeyCode::KeyG, 40).unwrap();
        layer.reset();
        assert!(layer.clock.sample(40, 1.).unwrap().is_none());
    }
}
