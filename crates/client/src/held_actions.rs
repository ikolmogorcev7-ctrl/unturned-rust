//! Translate authored posture restrictions to the simulation contract.
//! Clip durations and fade times stay in the animation bank.
pub(crate) use native_engine::gestures::{Change, Command, HeldActions, gestures_allowed};

impl From<crate::animation_set::Hold> for native_engine::gestures::Hold {
    fn from(hold: crate::animation_set::Hold) -> Self {
        Self {
            stance: hold.stance,
            level_view: hold.level_view,
        }
    }
}
