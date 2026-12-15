//! Post-mix follow for a playing clip. U3 SDK c8f74c43, HumanAnimator.cs:29–65,
//! CharacterAnimator.cs:140–143. See LICENSE.txt, THIRDPARTYNOTICES.txt and
//! docs/agents/agent-3/GPU-037.md for the supported transforms.
use super::{LookPose, LookState};
use glam::{Quat, Vec3};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Followers {
    pub left_shoulder: Local,
    pub right_shoulder: Local,
    pub spine_hook: Local,
}

/// Native locals after mixing, before applying look. All four children are
/// relative to Spine. Supply a verified, shear-free, positive uniform ancestor
/// chain. Magnitudes extracted from a signed or skewed matrix cannot prove this.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixedPose {
    pub spine_parent_world: Quat,
    pub spine_parent_scale: Vec3,
    pub spine: Local,
    pub skull: Local,
    pub followers: Followers,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub look: LookPose,
    /// Full replacement locals under Spine. None leaves the mixed roots alone.
    pub followers: Option<Followers>,
}

fn uniform(scale: Vec3) -> Result<f32, &'static str> {
    if scale.x > 0. && scale.x.is_normal() && scale == Vec3::splat(scale.x) {
        Ok(scale.x)
    } else {
        Err("Active look needs positive uniform scales")
    }
}

impl Local {
    fn validate(self) -> Result<f32, &'static str> {
        if !self.translation.is_finite()
            || !self.rotation.is_finite()
            || !self.rotation.is_normalized()
        {
            return Err("Invalid active look transform");
        }
        uniform(self.scale)
    }
}

/// Source Z-X-Y decomposition of the updated local Spine. Reflecting Z
/// negates the matrix entry -sin(x) in row Y, column Z. Keep the signed
/// representative since the next rotation is periodic. Exclude the pole
/// region as a native numerical guard, not a Unity threshold.
fn source_x(spine: Quat) -> Result<f32, &'static str> {
    let z = spine.normalize() * Vec3::Z;
    let cos_x = z.x.hypot(z.z);
    if cos_x <= 1e-3 {
        return Err("Active look too close to a Spine Euler pole");
    }
    Ok(z.y.atan2(cos_x))
}

impl LookState {
    /// Use the same playing decision as the sampled clip, independent of
    /// its mask. Always start from the mixed pose, even for repeated reads.
    pub(in crate::character_capture) fn sample_with_gesture(
        &self,
        pose: &MixedPose,
        playing: bool,
    ) -> Result<Sample, &'static str> {
        let look = self.sample(
            pose.spine_parent_world,
            pose.spine.rotation,
            pose.skull.rotation,
        )?;
        if !playing {
            return Ok(Sample {
                look,
                followers: None,
            });
        }

        let spine_scale = uniform(pose.spine_parent_scale)? * pose.spine.validate()?;
        let skull_scale = pose.skull.validate()?;
        if !spine_scale.is_normal() || !(spine_scale * skull_scale).is_normal() {
            return Err("Invalid active look world scale");
        }
        // World offset precedes the temporary rotation and is measured in metres.
        let spine_world = (pose.spine_parent_world * look.spine_local).normalize();
        let shift = (spine_world.conjugate() * look.skull_shift_world) / spine_scale;
        let pivot = pose.skull.translation;
        let moved = pivot + shift;
        // Source pitch is -pitch. Reflecting Z reverses the extra local Y turn.
        let extra = source_x(look.spine_local)? + self.pitch * 0.5;
        let temporary = look.skull_local * Quat::from_rotation_y(extra);
        // Attach under the original Skull, then detach under the new Spine.
        // The uniform Skull scale cancels. Undoing the last turn leaves 'look'.
        let delta = (temporary * pose.skull.rotation.conjugate()).normalize();
        let follow = |root: Local| {
            let scale = root.validate()?;
            if !(scale / skull_scale).is_normal() || !(spine_scale * scale).is_normal() {
                return Err("Invalid active look follower scale");
            }
            let translation = moved + delta * (root.translation - pivot);
            if !translation.is_finite() {
                return Err("Active look position overflow");
            }
            Ok(Local {
                translation,
                rotation: (delta * root.rotation).normalize(),
                scale: root.scale,
            })
        };
        let roots = pose.followers;
        let followers = Followers {
            left_shoulder: follow(roots.left_shoulder)?,
            right_shoulder: follow(roots.right_shoulder)?,
            spine_hook: follow(roots.spine_hook)?,
        };
        Ok(Sample {
            look,
            followers: Some(followers),
        })
    }
}
