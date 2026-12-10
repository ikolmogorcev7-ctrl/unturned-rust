//! Ground stance parameters derived from pinned U3 SDK
//! c8f74c43e229e0510f246b17c0650c050ae0d203. Paths under
//! Assets/Runtime/Assembly-CSharp/Unturned/:
//! Player/PlayerMovement.cs:49-51,91-96,253-285,303-323,1308-1314;
//! Player/PlayerStance.cs:136,184-198,348-385,675-715;
//! Player/PlayerLook.cs:18-20,83-88,649-680.
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! SDK geometry is an upright CharacterController capsule with radius 0.4m
//! (Assets/Resources/Characters/Player_Server.prefab:405-411). Its local center
//! is half the requested height, so resizing preserves the feet position.
//! Prone height 0.8m equals the capsule diameter; no requested stance height is
//! below that diameter. The native controller currently uses an axis-aligned
//! box with the same full height and horizontal half-width. That box is an
//! explicit approximation, not identical capsule collision or a horizontal
//! capsule following the prone character model.

/// Radius of the source capsule, used as the native box's horizontal half-width.
pub const STANCE_RADIUS: f32 = 0.4;
/// Source cooldown applies to an attempted increase in stance height only.
/// The caller checks elapsed time strictly greater than this value and updates
/// its timestamp before checking headroom, including a failed headroom attempt.
pub const RISE_COOLDOWN_SECONDS: f32 = 0.5;
/// Source first-person eye interpolation is Lerp(current, target, 4 * frame_dt).
/// Ceiling obstruction is a separate query and must clamp the interpolated eye.
pub const EYE_HEIGHT_LERP_RATE: f32 = 4.0;

/// Ground stance only. Sprint is a standing speed state; climbing, swimming,
/// vehicles and gestures are separate movement states and are not represented.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerStance {
    #[default]
    Stand,
    Crouch,
    Prone,
}

impl PlayerStance {
    /// Stable report label, independent of Debug formatting.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stand => "stand",
            Self::Crouch => "crouch",
            Self::Prone => "prone",
        }
    }

    /// Resolves simulation input flags, rather than keyboard toggle events.
    /// The SDK gives crouch priority if both flags are present. A client must
    /// keep those requests separate from the actual stance: blocked growth
    /// must not erase the request or report that the player already stood up.
    pub const fn from_requests(crouch: bool, prone: bool) -> Self {
        if crouch {
            Self::Crouch
        } else if prone {
            Self::Prone
        } else {
            Self::Stand
        }
    }

    /// Logical height assigned directly to the source CharacterController.
    pub const fn source_height(self) -> f32 {
        match self {
            Self::Stand => 2.0,
            Self::Crouch => 1.2,
            Self::Prone => 0.8,
        }
    }

    /// Full native AABB height, not its half-extent. The current source heights
    /// all meet the source capsule's minimum diameter, including prone at 2R.
    pub const fn native_height(self) -> f32 {
        self.source_height()
    }

    /// Local offset from feet to the collision volume center.
    pub const fn center_offset(self) -> [f32; 3] {
        [0.0, self.native_height() * 0.5, 0.0]
    }

    /// First-person eye target, relative to feet. The crouch target reaches the
    /// body's top; rendering must still perform the source ceiling adjustment.
    pub const fn eye_height(self) -> f32 {
        match self {
            Self::Stand => 1.75,
            Self::Crouch => 1.2,
            Self::Prone => 0.35,
        }
    }

    /// Baseline speed with no skill, equipment, clothing or plugin multipliers.
    /// Requesting sprint while low never makes the character stand or speeds
    /// crouching/crawling up. Stamina and movement checks belong to the caller.
    pub const fn speed(self, sprint_requested: bool) -> f32 {
        match self {
            Self::Stand if sprint_requested => 7.0,
            Self::Stand => 4.5,
            Self::Crouch => 2.5,
            Self::Prone => 1.5,
        }
    }

    /// Native [minimum, maximum] camera pitch in radians, positive upward.
    /// Source pitch measures 90 degrees at the horizon in the opposite sense.
    pub const fn pitch_limits_radians(self) -> [f32; 2] {
        let half_range = match self {
            Self::Stand => 90.0,
            Self::Crouch => 70.0,
            Self::Prone => 30.0,
        } * std::f32::consts::PI
            / 180.0;
        [-half_range, half_range]
    }

    /// Jump input while low requests standing first; it is not a low jump.
    pub const fn can_jump(self) -> bool {
        matches!(self, Self::Stand)
    }

    /// Only standing/sprinting ground movement may enter the climb state.
    /// While already climbing, low-stance input is discarded by the SDK.
    pub const fn can_enter_ladder(self) -> bool {
        matches!(self, Self::Stand)
    }

    /// All increases require full destination-volume clearance and the source
    /// rise cooldown. Decreases are instantaneous and keep the feet anchored.
    pub const fn requires_growth_clearance(self, target: Self) -> bool {
        target.source_height() > self.source_height()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_preserves_feet_and_respects_source_capsule_diameter() {
        for (stance, height) in [
            (PlayerStance::Stand, 2.0),
            (PlayerStance::Crouch, 1.2),
            (PlayerStance::Prone, 0.8),
        ] {
            assert_eq!(stance.source_height(), height);
            assert_eq!(stance.native_height(), height);
            assert!(height >= 2.0 * STANCE_RADIUS);
            let [x, center_y, z] = stance.center_offset();
            assert_eq!([x, z], [0.0, 0.0]);
            assert_eq!(center_y - height * 0.5, 0.0);
            assert_eq!(center_y + height * 0.5, height);
        }
        assert_eq!(PlayerStance::Prone.source_height(), 2.0 * STANCE_RADIUS);
        assert_eq!(PlayerStance::Stand.as_str(), "stand");
        assert_eq!(PlayerStance::Crouch.as_str(), "crouch");
        assert_eq!(PlayerStance::Prone.as_str(), "prone");
    }

    #[test]
    fn simulation_requests_choose_low_stance_directly_with_crouch_priority() {
        assert_eq!(PlayerStance::default(), PlayerStance::Stand);
        assert_eq!(
            PlayerStance::from_requests(false, false),
            PlayerStance::Stand
        );
        assert_eq!(
            PlayerStance::from_requests(true, false),
            PlayerStance::Crouch
        );
        assert_eq!(
            PlayerStance::from_requests(false, true),
            PlayerStance::Prone
        );
        assert_eq!(
            PlayerStance::from_requests(true, true),
            PlayerStance::Crouch
        );
    }

    #[test]
    fn sprint_jump_and_ladder_requests_do_not_bypass_low_stance() {
        assert_eq!(PlayerStance::Stand.speed(false), 4.5);
        assert_eq!(PlayerStance::Stand.speed(true), 7.0);
        assert!(PlayerStance::Stand.can_jump());
        assert!(PlayerStance::Stand.can_enter_ladder());
        for (stance, speed) in [(PlayerStance::Crouch, 2.5), (PlayerStance::Prone, 1.5)] {
            assert_eq!(stance.speed(false), speed);
            assert_eq!(stance.speed(true), speed);
            assert!(!stance.can_jump());
            assert!(!stance.can_enter_ladder());
        }
    }

    #[test]
    fn only_rising_requires_headroom_and_cooldown() {
        for (current, target) in [
            (PlayerStance::Crouch, PlayerStance::Stand),
            (PlayerStance::Prone, PlayerStance::Stand),
            (PlayerStance::Prone, PlayerStance::Crouch),
        ] {
            assert!(current.requires_growth_clearance(target));
            assert!(!target.requires_growth_clearance(current));
        }
        for same in [
            PlayerStance::Stand,
            PlayerStance::Crouch,
            PlayerStance::Prone,
        ] {
            assert!(!same.requires_growth_clearance(same));
        }
        assert_eq!(RISE_COOLDOWN_SECONDS, 0.5);
    }

    #[test]
    fn camera_targets_and_pitch_limits_follow_each_source_stance() {
        for (stance, eye, pitch_degrees) in [
            (PlayerStance::Stand, 1.75, 90.0_f32),
            (PlayerStance::Crouch, 1.2, 70.0),
            (PlayerStance::Prone, 0.35, 30.0),
        ] {
            assert_eq!(stance.eye_height(), eye);
            let [min, max] = stance.pitch_limits_radians();
            assert!((max.to_degrees() - pitch_degrees).abs() < 0.00001);
            assert!((min.to_degrees() + pitch_degrees).abs() < 0.00001);
        }
        assert_eq!(EYE_HEIGHT_LERP_RATE, 4.0);
    }
}
