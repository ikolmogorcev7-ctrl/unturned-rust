//! Post-mix look follows the supplied U3 SDK c8f74c43, HumanAnimator.cs:29–65.
//! See LICENSE.txt, THIRDPARTYNOTICES.txt and CONTENT-036 / GPU-037.
use super::{
    JointDelta, NativeRigDefinition, Player, PositionOnlyCharacterCache, Result, Target, native,
};
use crate::character_capture::look_pose::{
    LookState,
    active::{Followers, Local, MixedPose},
};
use glam::{Mat3, Mat4, Quat, Vec3};
use native_engine::rig::Affine;

#[cfg(test)]
mod tests;

// The sealed skeleton does not expose its parent table. Retain the checked
// links and signed TRS scales (matrix column lengths cannot recover signs).
#[derive(Debug)]
struct Link {
    parent: Option<u32>,
    slot: Option<u8>,
    scale: Vec3,
}

#[derive(Debug)]
struct Binding {
    spine: usize,
    children: [usize; 3],
    state: LookState,
}

#[derive(Debug)]
pub(super) struct Layer {
    nodes: Box<[Link]>,
    binding: Option<Binding>,
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub(super) struct Applied {
    skull_shift_world: [f32; 3],
    following: bool,
    ordinary_fallback: bool,
}

impl Player {
    pub(in crate::character_cpu::bridge) fn install_look(&mut self, roots: [u8; 3]) -> Result<()> {
        self.look.bind(roots)
    }

    pub(in crate::character_cpu::bridge) fn set_look(&mut self, state: LookState) -> Result<()> {
        self.look.binding.as_mut().ok_or("Look is not bound")?.state = state;
        Ok(())
    }
}

impl Layer {
    pub(super) fn new(cache: &PositionOnlyCharacterCache, targets: &[Target]) -> Result<Self> {
        let mut nodes: Box<[_]> = cache
            .data()
            .nodes
            .iter()
            .map(|n| Link {
                parent: n.parent,
                slot: None,
                scale: Vec3::from_array(n.scale_bits.map(f32::from_bits)),
            })
            .collect();
        for (i, t) in targets.iter().enumerate() {
            nodes[t.node].slot = Some(u8::try_from(i).map_err(|_| "Look target overflow")?);
        }
        Ok(Self {
            nodes,
            binding: None,
        })
    }

    fn bind(&mut self, roots: [u8; 3]) -> Result<()> {
        let [left, right, head] = roots.map(usize::from);
        if left == right || left == head || right == head {
            return Err("Look roots must be distinct".into());
        }
        let joint = |i: usize| self.nodes.get(i).ok_or("Look node out of range");
        let parent = joint(head)?.parent.ok_or("Skull has no spine")?;
        if joint(left)?.parent != Some(parent) || joint(right)?.parent != Some(parent) {
            return Err("Shoulders and skull must have a common spine".into());
        }
        let slot = |i| {
            joint(i)?
                .slot
                .map(usize::from)
                .ok_or("Look joint missing from motion set")
        };
        self.binding = Some(Binding {
            spine: slot(parent as usize)?,
            children: [slot(left)?, slot(right)?, slot(head)?],
            state: LookState::default(),
        });
        Ok(())
    }

    pub(super) fn record_scale(&mut self, target: &Target, delta: JointDelta) {
        if self.binding.is_some() {
            self.nodes[target.node].scale =
                Vec3::from_array(target.scale) * Vec3::from_array(delta.scale_factor());
        }
    }

    pub(super) fn apply(
        &self,
        rig: &NativeRigDefinition,
        targets: &mut [Target],
        playing: bool,
    ) -> Result<Option<Applied>> {
        let Some(binding) = &self.binding else {
            return Ok(None);
        };
        let [left, right, head] = binding.children;
        // Walk only the spine ancestry. Animated ancestors use this frame's
        // pending locals. Static ones include the factored-out player root.
        let mut rotation = Quat::IDENTITY;
        let mut linear = Mat3::IDENTITY;
        let mut scale = Some(1_f32);
        let mut cursor = self.nodes[targets[binding.spine].node].parent;
        while let Some(node) = cursor {
            let i = node as usize;
            let link = &self.nodes[i];
            let matrix = link
                .slot
                .map_or(rig.locals[i], |k| targets[usize::from(k)].pending);
            let parent = read(matrix, link.scale)?;
            rotation = (parent.rotation * rotation).normalize();
            linear = axes(matrix) * linear;
            scale = scale.and_then(|s| uniform(parent.scale).map(|p| p * s));
            cursor = link.parent;
        }

        let local = |i: usize| read(targets[i].pending, self.nodes[targets[i].node].scale);
        let spine = local(binding.spine)?;
        let skull = local(head)?;
        let l = local(left)?;
        let r = local(right)?;
        let pose = MixedPose {
            spine_parent_world: rotation,
            // A nonuniform ancestor disallows temporary reparenting, even
            // when a later ancestor happens to cancel the scale.
            spine_parent_scale: Vec3::splat(scale.unwrap_or(0.)),
            spine: for_follow(spine),
            skull: for_follow(skull),
            followers: Followers {
                left_shoulder: for_follow(l),
                right_shoulder: for_follow(r),
                // No equipment attachment is drawn by this player.
                spine_hook: Local {
                    translation: Vec3::ZERO,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            },
        };
        let sample = match binding.state.sample_with_gesture(&pose, playing) {
            Ok(sample) => sample,
            // A pole or unsupported scale should not stop the ground or gesture clip.
            Err(_) if playing => binding.state.sample_with_gesture(&pose, false)?,
            Err(error) => return Err(error.into()),
        };
        let look = sample.look;
        let new_spine = update(
            &targets[binding.spine],
            spine,
            look.spine_local,
            spine.translation,
        )?;
        let shift = if look.skull_shift_world == Vec3::ZERO {
            Vec3::ZERO
        } else {
            let world = linear * axes(new_spine);
            let d = world.determinant();
            if !d.is_finite() || d == 0. {
                return Err("Singular look parent transform".into());
            }
            world.inverse() * look.skull_shift_world
        };
        let new_skull = update(
            &targets[head],
            skull,
            look.skull_local,
            skull.translation + shift,
        )?;
        let stage = |target: &mut Target, matrix: Affine| {
            target.pending = matrix;
            target.dirty = rig.locals[target.node] != matrix;
        };
        stage(&mut targets[binding.spine], new_spine);
        stage(&mut targets[head], new_skull);
        if let Some(followers) = sample.followers {
            for (i, before, after) in [
                (left, l, followers.left_shoulder),
                (right, r, followers.right_shoulder),
            ] {
                let matrix = update(&targets[i], before, after.rotation, after.translation)?;
                stage(&mut targets[i], matrix);
            }
        }
        Ok(Some(Applied {
            skull_shift_world: look.skull_shift_world.to_array(),
            following: sample.followers.is_some(),
            ordinary_fallback: playing && sample.followers.is_none(),
        }))
    }
}

fn axes(value: Affine) -> Mat3 {
    Mat3::from_mat4(Mat4::from_cols_array(&value.to_cols()))
}

fn read(value: Affine, scale: Vec3) -> Result<Local> {
    let matrix = Mat4::from_cols_array(&value.to_cols());
    let rotation = Mat3::from_mat4(matrix) * Mat3::from_diagonal(scale.recip());
    if !rotation.is_finite()
        || !rotation.x_axis.is_normalized()
        || !rotation.y_axis.is_normalized()
        || !rotation.z_axis.is_normalized()
    {
        return Err("Invalid rotation in mixed look pose".into());
    }
    Ok(Local {
        translation: matrix.w_axis.truncate(),
        rotation: Quat::from_mat3(&rotation).normalize(),
        scale,
    })
}

// The supplied curves vary by a few f32 ulps around a uniform scale.
// Snap only the follower calculation. Preserve every signed scale on output.
fn uniform(scale: Vec3) -> Option<f32> {
    (scale.min_element() > 0.
        && scale.abs_diff_eq(Vec3::splat(scale.x), 8. * f32::EPSILON * scale.x))
    .then_some(scale.x)
}

fn for_follow(mut local: Local) -> Local {
    if let Some(scale) = uniform(local.scale) {
        local.scale = Vec3::splat(scale);
    }
    local
}

fn update(target: &Target, old: Local, rotation: Quat, translation: Vec3) -> Result<Affine> {
    if rotation == old.rotation && translation == old.translation {
        return Ok(target.pending);
    }
    native(
        Affine::from_trs(
            translation.to_array(),
            rotation.to_array(),
            old.scale.to_array(),
        ),
        "Look local",
    )
}
