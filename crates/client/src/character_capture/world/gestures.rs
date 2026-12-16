//! Overlay one upper-body clip without resetting the simulation or base clip phase.
//! U3 SDK c8f74c43 PlayerAnimator.cs:769–777,1709–1710 and CharacterAnimator.cs:159–198.
use super::{CaptureMesh, Result};
use crate::{
    animation_set::{OverlayClip, OverlayRole},
    character_capture::gesture_mask::GestureMask,
    character_cpu::ClipFile,
    pose_layer::PoseLayer,
};
use native_assets::cache::character::PositionOnlyCharacterCache;
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum GestureSmoke {
    Wave,
    Salute,
    Replace,
}

#[cfg(test)]
const WAVE: usize = 0;
#[cfg(test)]
const SALUTE: usize = 1;

/// Preserve the old descriptor and its diagnostics, not a limit on the bank.
pub(super) fn legacy([wave, salute]: [ClipFile; 2], roots: [u8; 3]) -> [OverlayClip; 2] {
    [
        OverlayClip {
            role: OverlayRole::Gesture(None),
            id: "wave".into(),
            file: wave,
            roots: roots.map(u32::from).to_vec(),
        },
        OverlayClip {
            role: OverlayRole::Gesture(None),
            id: "salute".into(),
            file: salute,
            roots: vec![u32::from(roots[1])],
        },
    ]
}

pub(super) struct PoseControls {
    pub(super) layer: PoseLayer,
    names: Vec<String>,
    bindings: Vec<(KeyCode, usize)>,
    pub(super) hint: String,
}

impl PoseControls {
    pub(super) fn prepare(
        cache: &PositionOnlyCharacterCache,
        mesh: &mut CaptureMesh,
        files: &[OverlayClip],
        script: Option<GestureSmoke>,
        overrides: &[String],
        action_keys: &[String],
    ) -> Result<Self> {
        let parents: Vec<_> = cache.data().nodes.iter().map(|n| n.parent).collect();
        let mut masks = Vec::with_capacity(files.len());
        for g in files {
            let mask = GestureMask::new(&parents, &g.roots)?;
            masks.push((0..parents.len()).map(|i| mask.contains(i)).collect());
        }
        let durations = mesh.install_overlays(cache, files, &masks)?;
        let names = files.iter().map(|g| g.id.clone()).collect();
        let roles = files.iter().map(|g| g.role).collect();
        let mut layer = Self::new(
            names,
            PoseLayer::new(roles, durations)?,
            overrides,
            action_keys,
        )?;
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

    fn new(
        names: Vec<String>,
        layer: PoseLayer,
        overrides: &[String],
        action_keys: &[String],
    ) -> Result<Self> {
        let mut bindings = Vec::new();
        let mut hint = String::from(" | ");
        let mut add = |key, slot, label: &str| {
            bindings.push((key, slot));
            hint.push_str(&format!("{label} {}, ", names[slot]));
        };
        let mut custom = Vec::new();
        for (arg, action) in overrides
            .iter()
            .map(|s| (s, false))
            .chain(action_keys.iter().map(|s| (s, true)))
        {
            let (label, id) = arg.split_once('=').ok_or("Expected binding KEY=id")?;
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
                _ => return Err("Animation keys: G, J or F5 through F12".into()),
            };
            let slot = names
                .iter()
                .position(|name| name == id)
                .ok_or("Unknown animation id")?;
            if (action && !layer.is_action(slot)) || (!action && slot >= layer.gesture_count()) {
                return Err("Animation ID does not match the binding type".into());
            }
            if custom.iter().any(|&(k, s)| k == key || s == slot) {
                return Err("Duplicate animation binding".into());
            }
            custom.push((key, slot));
            add(key, slot, label);
        }
        for (label, key, id) in [("G", KeyCode::KeyG, "wave"), ("J", KeyCode::KeyJ, "salute")] {
            if let Some(slot) = names[..layer.gesture_count()].iter().position(|n| n == id)
                && !custom.iter().any(|&(k, s)| k == key || s == slot)
            {
                add(key, slot, label);
            }
        }
        hint.push_str("K cancel");
        Ok(Self {
            layer,
            names,
            bindings,
            hint,
        })
    }

    pub(super) fn gesture_ids(&self) -> &[String] {
        &self.names[..self.layer.gesture_count()]
    }

    pub(super) fn describe(&self, sample: &mut serde_json::Value) {
        use serde_json::json;
        sample["gesture_names"] = json!(self.gesture_ids());
        let Some(slot) = sample
            .get("gesture")
            .and_then(|g| g["slot"].as_u64())
            .map(|i| i as usize)
        else {
            return;
        };
        // An action slot is internal and must never index the gesture menu.
        if let Some(owner) = self.layer.action_owner(slot)
            && let Some(gesture) = sample
                .as_object_mut()
                .and_then(|object| object.remove("gesture"))
        {
            sample["action"] = json!({
                "id": self.names[owner],
                "clip": self.names[slot],
                "time_ticks": gesture["time_ticks"],
            });
        }
    }

    fn play(&mut self, id: &str, ticks: u64) -> Result<()> {
        let slot = self
            .gesture_ids()
            .iter()
            .position(|s| s == id)
            .ok_or("Script requires a missing gesture")?;
        self.layer.select_gesture(slot, ticks)?;
        Ok(())
    }

    pub(super) fn play_action(&mut self, id: &str, ticks: u64) -> Result<bool> {
        let slot = self
            .names
            .iter()
            .position(|name| name == id)
            .ok_or("Unknown action id")?;
        Ok(self.layer.play_action(slot, ticks)?)
    }

    pub(super) fn press(&mut self, code: KeyCode, ticks: u64) -> Result<()> {
        if code == KeyCode::KeyK
            || (matches!(code, KeyCode::KeyX | KeyCode::KeyZ) && self.layer.held.constrained())
        {
            self.layer.cancel(ticks)?;
        } else if let Some(&(_, slot)) = self.bindings.iter().find(|(k, _)| *k == code) {
            if self.layer.is_action(slot) {
                self.layer.play_action(slot, ticks)?;
            } else {
                self.layer.select_gesture(slot, ticks)?;
            }
        }
        Ok(())
    }

    pub(super) fn sample(
        &self,
        mesh: &mut CaptureMesh,
        ticks: u64,
        alpha: f32,
        weights: impl AsRef<[f32]>,
        first_person: bool,
    ) -> Result<()> {
        match self.layer.sample(ticks, alpha, first_person)? {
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
    fn actions_and_hand_variants_never_become_menu_entries() {
        let setup = |gestures: &[String], actions: &[String]| {
            let roles = vec![
                OverlayRole::Gesture(None),
                OverlayRole::Hands,
                OverlayRole::Action {
                    hands: Some(1),
                    base: crate::animation_set::HandBase::Motion,
                },
            ];
            PoseControls::new(
                vec!["hello".into(), "hands".into(), "wave".into()],
                PoseLayer::new(roles, vec![8, 10, 10]).unwrap(),
                gestures,
                actions,
            )
        };
        let mut controls = setup(&[], &["F5=wave".into()]).unwrap();
        assert_eq!(controls.gesture_ids(), &["hello"]);
        assert!(controls.play("wave", 0).is_err());
        controls.press(KeyCode::KeyG, 1).unwrap();
        assert!(controls.layer.sample(1, 1., true).unwrap().is_none());
        controls.press(KeyCode::F5, 2).unwrap();
        assert_eq!(controls.layer.sample(3, 1., true).unwrap().unwrap().id, 1);
        let mut sample = serde_json::json!({"gesture":{"slot":1,"time_ticks":1.0}});
        controls.describe(&mut sample);
        assert!(sample.get("gesture").is_none());
        assert_eq!(
            sample["action"],
            serde_json::json!({"id":"wave","clip":"hands","time_ticks":1.0})
        );
        controls.press(KeyCode::KeyK, 4).unwrap();
        assert!(controls.layer.sample(4, 1., true).unwrap().is_none());
        assert!(setup(&["F5=wave".into()], &[]).is_err());
        assert!(setup(&[], &["F5=hands".into()]).is_err());
        assert!(setup(&[], &["F5=hello".into()]).is_err());
        assert!(setup(&["F5=hello".into()], &["F5=wave".into()]).is_err());
    }

    #[test]
    fn binding_selects_by_id_and_detects_conflicts() {
        let setup = |args: &[&str]| {
            PoseControls::new(
                vec!["hello".into(), "salute".into(), "wave".into()],
                PoseLayer::new(vec![OverlayRole::Gesture(None); 3], vec![5, 7, 9]).unwrap(),
                &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                &[],
            )
        };
        let mut g = setup(&["F5=hello", "F7=wave"]).unwrap();
        g.press(KeyCode::KeyG, 1).unwrap();
        assert!(g.layer.sample(1, 1., false).unwrap().is_none());
        for (i, key, slot) in [
            (2, KeyCode::F5, 0),
            (3, KeyCode::F7, 2),
            (4, KeyCode::KeyJ, 1),
        ] {
            g.press(key, i).unwrap();
            assert_eq!(g.layer.sample(i, 1., false).unwrap().unwrap().id, slot);
        }
        g.press(KeyCode::KeyK, 5).unwrap();
        assert!(g.layer.sample(5, 1., false).unwrap().is_none());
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
        let mut controls = PoseControls::new(
            vec!["wave".into(), "salute".into()],
            PoseLayer::new(vec![OverlayRole::Gesture(None); 2], vec![78, 98]).unwrap(),
            &[],
            &[],
        )
        .unwrap();
        controls.press(KeyCode::KeyG, 0).unwrap();
        controls.press(KeyCode::KeyJ, 30).unwrap();
        assert_eq!(
            controls.layer.sample(30, 0.875, false).unwrap().unwrap().id,
            WAVE
        );
        let at = controls.layer.sample(30, 1., false).unwrap().unwrap();
        assert_eq!((at.id, at.ticks), (SALUTE, 0));
        controls.press(KeyCode::KeyQ, 36).unwrap();
        assert_eq!(
            controls.layer.sample(36, 1., false).unwrap().unwrap().ticks,
            6
        );
        controls.press(KeyCode::KeyK, 37).unwrap();
        assert!(controls.layer.sample(37, 1., false).unwrap().is_none());
        controls.press(KeyCode::KeyG, 40).unwrap();
        controls.layer.reset();
        assert!(controls.layer.sample(40, 1., false).unwrap().is_none());
    }
}
