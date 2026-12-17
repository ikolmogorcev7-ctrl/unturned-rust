//! Overlay one upper-body clip without resetting the simulation or base clip phase.
//! U3 SDK c8f74c43 PlayerAnimator.cs:769–777,1709–1710 and CharacterAnimator.cs:159–198.
use super::{CaptureMesh, Result};
use crate::{
    animation_set::{OverlayClip, OverlayRole},
    character_cpu::ClipFile,
    gesture_mask::GestureMask,
    pose_layer::PoseLayer,
};
use native_assets::cache::character::PositionOnlyCharacterCache;
use winit::keyboard::KeyCode;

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
        script: Option<&str>,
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
        let mut layer = Self::new(names, PoseLayer::new(roles, durations)?, action_keys)?;
        // Scripts address IDs so keyboard remapping cannot change the probe.
        match script {
            Some("replace") => {
                layer.play("wave", 0)?;
                layer.play("salute", 30)?;
            }
            Some(id) => layer.play(id, 0)?,
            None => {}
        }
        Ok(layer)
    }

    fn new(names: Vec<String>, layer: PoseLayer, action_keys: &[String]) -> Result<Self> {
        let mut bindings = Vec::new();
        let mut hint = String::new();
        for arg in action_keys {
            let (label, id) = arg.split_once('=').ok_or("Expected binding KEY=id")?;
            let key = match label {
                "F5" => KeyCode::F5,
                "F6" => KeyCode::F6,
                "F7" => KeyCode::F7,
                "F8" => KeyCode::F8,
                "F9" => KeyCode::F9,
                "F10" => KeyCode::F10,
                "F11" => KeyCode::F11,
                "F12" => KeyCode::F12,
                _ => return Err("Action keys: F5 through F12".into()),
            };
            let slot = names
                .iter()
                .position(|name| name == id)
                .ok_or("Unknown animation id")?;
            if !layer.is_action(slot) {
                return Err("Direct bindings require an action outside the gesture wheel".into());
            }
            if bindings.iter().any(|&(k, s)| k == key || s == slot) {
                return Err("Duplicate animation binding".into());
            }
            bindings.push((key, slot));
            hint.push_str(&format!(" | {label} {id}"));
        }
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

    pub(super) fn equipment_slot(&self, id: &str) -> Result<usize> {
        self.names
            .iter()
            .position(|v| v == id)
            .filter(|&i| self.layer.is_action(i))
            .ok_or_else(|| "Unknown equipment action".into())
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
        if matches!(code, KeyCode::KeyX | KeyCode::KeyZ) && self.layer.held.constrained() {
            self.layer.cancel(ticks)?;
        } else if let Some(&(_, slot)) = self.bindings.iter().find(|(k, _)| *k == code) {
            self.layer.play_action(slot, ticks)?;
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
            Some(time) => mesh.sample_overlay(
                ticks,
                alpha,
                weights,
                (time.id, time.ticks, time.alpha),
                self.layer.arm_weight(ticks, alpha),
            )?,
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
        let setup = |actions: &[String]| {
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
                actions,
            )
        };
        let mut controls = setup(&["F5=wave".into()]).unwrap();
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
        assert!(controls.layer.sample(4, 1., true).unwrap().is_some());
        controls.layer.cancel(4).unwrap();
        assert!(controls.layer.sample(4, 1., true).unwrap().is_none());
        for arg in ["F5=hands", "F5=hello", "F7=unknown", "J=wave", "G=wave"] {
            assert!(setup(&[arg.into()]).is_err());
        }
        assert!(setup(&["F5=wave".into(), "F6=wave".into()]).is_err());
    }

    #[test]
    fn only_the_wheel_selects_gestures() {
        let mut g = PoseControls::new(
            vec!["wave".into(), "salute".into()],
            PoseLayer::new(vec![OverlayRole::Gesture(None); 2], vec![8, 9]).unwrap(),
            &[],
        )
        .unwrap();
        for key in [
            KeyCode::KeyG,
            KeyCode::KeyJ,
            KeyCode::KeyK,
            KeyCode::Tab,
            KeyCode::Enter,
        ] {
            g.press(key, 1).unwrap();
            assert!(g.layer.sample(1, 1., false).unwrap().is_none());
        }
        g.layer.select_gesture(SALUTE, 2).unwrap();
        g.press(KeyCode::KeyK, 3).unwrap();
        assert_eq!(g.layer.sample(3, 1., false).unwrap().unwrap().id, SALUTE);
    }

    #[test]
    fn only_the_current_branches_remain_after_replacement_and_cancellation() {
        let mut controls = PoseControls::new(
            vec!["wave".into(), "salute".into()],
            PoseLayer::new(vec![OverlayRole::Gesture(None); 2], vec![78, 98]).unwrap(),
            &[],
        )
        .unwrap();
        controls.layer.select_gesture(WAVE, 0).unwrap();
        controls.layer.select_gesture(SALUTE, 30).unwrap();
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
        controls.layer.cancel(37).unwrap();
        assert!(controls.layer.sample(37, 1., false).unwrap().is_none());
        controls.layer.select_gesture(WAVE, 40).unwrap();
        controls.layer.reset();
        assert!(controls.layer.sample(40, 1., false).unwrap().is_none());
    }
}
