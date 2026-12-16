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

const WAVE: usize = 0;
const SALUTE: usize = 1;

pub(super) struct Gestures {
    clock: GestureClock<usize>,
    durations: [u32; 2],
}

impl Gestures {
    pub(super) fn prepare(
        cache: &PositionOnlyCharacterCache,
        mesh: &mut CaptureMesh,
        files: &[ClipFile; 2],
        roots: [u8; 3],
        script: Option<GestureSmoke>,
    ) -> Result<Self> {
        let parents: Vec<_> = cache.data().nodes.iter().map(|n| n.parent).collect();
        let selection = |roots: &[u32]| -> Result<Vec<bool>> {
            let mask = GestureMask::new(&parents, roots)?;
            Ok((0..parents.len()).map(|i| mask.contains(i)).collect())
        };
        let wave = selection(&roots.map(u32::from))?;
        let salute = selection(&[u32::from(roots[1])])?;
        let durations = mesh.install_gestures(cache, files, [&wave, &salute])?;
        let mut layer = Self {
            clock: GestureClock::new(),
            durations,
        };
        // A two-command script fits the clock's previous and current slots.
        // Manual input is disabled in scripted runs.
        match script {
            Some(GestureSmoke::Wave) => layer.press(KeyCode::KeyG, 0)?,
            Some(GestureSmoke::Salute) => layer.press(KeyCode::KeyJ, 0)?,
            Some(GestureSmoke::Replace) => {
                layer.press(KeyCode::KeyG, 0)?;
                layer.press(KeyCode::KeyJ, 30)?;
            }
            None => {}
        }
        Ok(layer)
    }

    pub(super) fn press(&mut self, code: KeyCode, ticks: u64) -> Result<()> {
        match code {
            KeyCode::KeyG => self.clock.play(WAVE, ticks, self.durations[WAVE])?,
            KeyCode::KeyJ => self.clock.play(SALUTE, ticks, self.durations[SALUTE])?,
            KeyCode::KeyK => {
                self.clock.stop(WAVE, ticks)?;
                self.clock.stop(SALUTE, ticks)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        self.clock.reset();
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
    fn only_the_current_branches_remain_after_replacement_and_cancellation() {
        let mut layer = Gestures {
            clock: GestureClock::new(),
            durations: [78, 98],
        };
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
