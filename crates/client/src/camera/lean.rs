//! Side lean for a player view, separate from the shoulder selection.
//! SDK c8f74c43 PlayerAnimator.cs:1068–1142,1321–1360 and PlayerLook.cs:738–748.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt.
use super::{obstruction::sphere_distance, third::Frame};
use glam::Vec3;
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

impl Side {
    pub fn sign(self) -> f32 {
        match self {
            Self::Left => 1.,
            Self::Right => -1.,
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    delay: f32,
    roll: f32,
}

impl State {
    pub fn shoulder_pressed(&mut self) {
        self.delay = 0.075;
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
        let target = held.map_or(0., Side::sign) * 20_f32.to_radians();
        // Continuous response at 4/s. Consume only the portion of a frame
        // after the shoulder-only interval, even at low refresh rates.
        let waiting = delay.min(dt);
        self.roll *= (-4. * waiting).exp();
        self.roll += (target - self.roll) * -(-4. * (dt - waiting)).exp_m1();
        if self.roll.abs() < 1e-5 {
            self.roll = 0.;
        }
        if self.roll == 0. {
            return (0., f.eye, Vec3::Y);
        }
        let right = Vec3::new(f.yaw.cos(), 0., f.yaw.sin());
        let side = -self.roll.signum() * right;
        let height = f.eye.y - f.feet.y;
        let (sin, cos) = self.roll.sin_cos();
        let up = Vec3::Y * cos - right * sin;
        let offset = (up - Vec3::Y) * height;
        let radius = native_engine::PLAYER_HALF_WIDTH;
        let reach = 1.2 - radius;
        // A prone eye can be lower than the standing clearance radius.
        let sweep =
            |dir, len, r| sphere_distance(f.eye, dir, len, f.obstacles, f.triangles, f.terrain, r);
        let length = offset.length();
        if height <= 0.
            || sweep(side, reach, f64::from(radius.min(height))) < reach
            || (length > 0.
                && sweep(offset / length, length, crate::projection::EYE_SWEEP_RADIUS) < length)
        {
            self.roll = 0.;
            return (0., f.eye, Vec3::Y);
        }
        (self.roll, f.eye + offset, up)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
