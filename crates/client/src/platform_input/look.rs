//! Display raw motion on the next image. Only the fixed step removes it
//! from the queue. Both paths use the same order, sign and pitch limits.
use super::{App, Edge, Inputs};
use crate::PlayerStance;
use glam::Vec3;
use native_engine::simulation::TurnInput;

const SENSITIVITY: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub yaw: f32,
    pub pitch: f32,
}

impl Look {
    pub fn forward(self) -> Vec3 {
        TurnInput::looking(self.yaw, self.pitch).direction
    }

    fn sample_keys(self, turn: [f32; 2], alpha: f64) -> Self {
        let remaining = 1. - alpha.clamp(0., 1.) as f32;
        Self {
            yaw: self.yaw - remaining * turn[0],
            pitch: self.pitch - remaining * turn[1],
        }
    }

    fn turn(&mut self, delta: (f64, f64), control: &MouseLook) {
        self.yaw += delta.0 as f32 * SENSITIVITY * control.yaw;
        self.pitch = (self.pitch - delta.1 as f32 * SENSITIVITY * control.pitch)
            .clamp(control.min, control.max);
    }
}

#[derive(Clone, Copy)]
pub(super) struct MouseLook {
    yaw: f32,
    pitch: f32,
    min: f32,
    max: f32,
}

impl MouseLook {
    fn new(stance: PlayerStance, climbing: bool, level: bool, yaw: f32, pitch: f32) -> Self {
        let [min, max] = TurnInput::pitch_limits(stance, climbing, level);
        Self {
            yaw,
            pitch,
            min,
            max,
        }
    }
}

impl Inputs {
    fn pending_look(&self, mut look: Look, control: Option<MouseLook>) -> Look {
        if let Some(control) = control {
            for (_, edge) in &self.queue {
                match edge {
                    // Reversing at a pitch limit is not equivalent to adding
                    // the deltas first. Keep each sample in its original order.
                    Edge::Pointer(delta) => look.turn(*delta, &control),
                    Edge::CaptureKey(_) => break,
                    Edge::Window(_) => {}
                }
            }
        }
        look
    }
}

impl App {
    pub(crate) fn look(&self) -> Look {
        Look {
            yaw: self.yaw,
            pitch: self.pitch,
        }
    }

    fn mouse_rules(&self) -> MouseLook {
        MouseLook::new(
            self.player.stance(),
            self.player.is_climbing(),
            self.gestures.level_view(),
            self.vision.controls.yaw,
            self.vision.controls.pitch,
        )
    }

    fn active_look(&self) -> Option<MouseLook> {
        (self.mouse_captured
            && !self.menu.is_open()
            && !self.dashboard.open()
            && !self.args.player_smoke)
            .then(|| self.mouse_rules())
    }

    pub(crate) fn constrain_view(&mut self) {
        let limits = self.mouse_rules();
        self.pitch = self
            .args
            .look_smoke_degrees
            .map_or(self.pitch, |degrees| f32::from(degrees).to_radians())
            .clamp(limits.min, limits.max);
    }

    pub(super) fn commit_pointer(&mut self, delta: (f64, f64)) {
        if let Some(control) = self.active_look() {
            let mut look = self.look();
            look.turn(delta, &control);
            self.yaw = look.yaw;
            self.pitch = look.pitch;
        }
    }

    pub(crate) fn presentation_look(&self) -> Look {
        let base = self
            .look()
            .sample_keys(self.key_turn, self.presentation_alpha());
        self.inputs.pending_look(base, self.active_look())
    }
}

#[cfg(test)]
mod tests;
