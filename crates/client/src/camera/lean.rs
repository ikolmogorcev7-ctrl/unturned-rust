//! Side lean for a player view, separate from the shoulder selection.
//! SDK c8f74c43 PlayerAnimator.cs:1068–1142,1321–1360 and PlayerLook.cs:738–748.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt.
use super::third::Frame;
use glam::Vec3;
use native_engine::camera::{LEAN_RADIANS, Shoulder};
use std::{collections::HashSet, str::FromStr};
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Bindings([KeyCode; 2]);

impl FromStr for Bindings {
    type Err = &'static str;
    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let key = |k: &str| match k.trim().to_ascii_uppercase().as_str() {
            "Q" => Ok(KeyCode::KeyQ),
            "E" => Ok(KeyCode::KeyE),
            "R" => Ok(KeyCode::KeyR),
            "T" => Ok(KeyCode::KeyT),
            "U" => Ok(KeyCode::KeyU),
            "I" => Ok(KeyCode::KeyI),
            "N" => Ok(KeyCode::KeyN),
            "L" => Ok(KeyCode::KeyL),
            _ => Err("Expected lean keys from Q E R T U I N L"),
        };
        let (l, r) = raw.split_once(',').ok_or("Expected left,right lean keys")?;
        let keys = [key(l)?, key(r)?];
        if keys[0] == keys[1] {
            return Err("Lean keys must differ");
        }
        Ok(Self(keys))
    }
}

impl Bindings {
    pub fn held(self, keys: &HashSet<KeyCode>) -> Option<Side> {
        match self.0.map(|key| keys.contains(&key)) {
            [true, false] => Some(Side::Left),
            [false, true] => Some(Side::Right),
            _ => None,
        }
    }

    pub fn side(self, key: KeyCode) -> Option<Side> {
        if key == self.0[0] {
            Some(Side::Left)
        } else if key == self.0[1] {
            Some(Side::Right)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Side {
    Left,
    Right,
}

impl From<Side> for Shoulder {
    fn from(side: Side) -> Self {
        match side {
            Side::Left => Self::Left,
            Side::Right => Self::Right,
        }
    }
}

impl Side {
    pub fn sign(self) -> f32 {
        match self {
            Self::Left => 1.,
            Self::Right => -1.,
        }
    }
}

const SHOULDER_ONLY: std::time::Duration = std::time::Duration::from_millis(75);

/// PlayerAnimator.cs:1321–1359 (hold mode). A shoulder tap changes
/// perspective-side immediately. Gate only the personal tilt at the
/// input tick, using the same clock as the queued press. Rendering
/// gets the raw button, since State already integrates the short delay.
pub(crate) fn for_tick(
    held: Option<Shoulder>,
    third: bool,
    pressed: Option<std::time::Duration>,
    tick: u64,
) -> Option<Shoulder> {
    held.filter(|_| {
        !third
            || pressed.is_none_or(|at| {
                native_engine::simulation::clock::deadline(tick).saturating_sub(at) > SHOULDER_ONLY
            })
    })
}

#[derive(Default)]
pub(super) struct State {
    delay: f32,
    roll: f32,
}

impl State {
    pub fn shoulder_pressed(&mut self) {
        self.delay = SHOULDER_ONLY.as_secs_f32();
    }

    /// The rendered eye is already height- and ceiling-corrected. Recheck
    /// clearance along the current yaw even while returning to the centre.
    pub fn update(
        &mut self,
        f: &Frame<'_>,
        held: Option<Side>,
        third: bool,
        dt: f32,
    ) -> (f32, Vec3, Vec3) {
        let delay = if third { self.delay } else { 0. };
        self.delay = (self.delay - dt).max(0.);
        let target = held.map_or(0., Side::sign) * LEAN_RADIANS;
        // Continuous response at 4/s. Consume only the portion of a frame
        // after the shoulder-only interval, even at low refresh rates.
        let waiting = delay.min(dt);
        self.roll *= (-4. * waiting).exp();
        self.roll += (target - self.roll) * -(-4. * (dt - waiting)).exp_m1();
        if self.roll.abs() < 1e-5 {
            self.roll = 0.;
        }
        let (roll, eye, up) = native_engine::camera::lean(
            self.roll,
            f.eye,
            f.feet.y,
            Vec3::new(f.yaw.cos(), 0., f.yaw.sin()),
            native_engine::ground::DropWorld {
                boxes: f.obstacles,
                terrain: f.terrain,
                triangles: f.triangles,
            },
        );
        self.roll = roll;
        (roll, eye, up)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shoulder_only_interval_uses_event_time_and_includes_exactly_75_ms() {
        use native_engine::simulation::clock::deadline;
        use std::time::Duration;
        for side in [Shoulder::Left, Shoulder::Right] {
            for (ns, allowed) in [
                (0, false),
                (74_999_999, false),
                (75_000_000, false),
                (75_000_001, true),
            ] {
                let at = Some(deadline(12) - Duration::from_nanos(ns));
                assert_eq!(for_tick(Some(side), true, at, 12), allowed.then_some(side));
                assert_eq!(for_tick(Some(side), false, at, 12), Some(side));
                assert_eq!(for_tick(None, true, at, 12), None);
            }
        }
    }

    #[test]
    fn remap_affects_tap_and_hold_and_opposites_cancel() {
        let bindings: Bindings = "e, r".parse().unwrap();
        assert_eq!(bindings.side(KeyCode::KeyQ), None);
        assert_eq!(bindings.side(KeyCode::KeyE), Some(Side::Left));
        let mut keys = HashSet::new();
        assert_eq!(bindings.held(&keys), None);
        keys.insert(KeyCode::KeyE);
        assert_eq!(bindings.held(&keys), Some(Side::Left));
        keys.insert(KeyCode::KeyR);
        assert_eq!(bindings.held(&keys), None);
        keys.remove(&KeyCode::KeyE);
        assert_eq!(bindings.held(&keys), Some(Side::Right));
        for bad in ["Q,Q", "Q", "Q,E,R", "W,E"] {
            assert!(bad.parse::<Bindings>().is_err());
        }
    }
}
