//! Resolve the look rig once. Post-mix corrections are staged alongside the
//! original samples, before the single atomic update of both deformed skins.
use super::{Player, PositionOnlyCharacterCache, Result, Target, native, new_target};
use crate::look_pose::{
    LookJoints, LookState,
    active::{Followers, Local, MixedPose, uniform},
};
use glam::{Mat3, Mat4, Quat, Vec3};
use native_engine::rig::Affine;

#[derive(Clone, Copy, Debug)]
struct Joint {
    slot: usize,
    rest: Quat,
}

impl Joint {
    fn mixed(self, targets: &[Target]) -> Local {
        let t = &targets[self.slot];
        let delta = t.channels;
        Local {
            rotation: (self.rest * Quat::from_array(delta.rotation_xyzw())).normalize(),
            translation: Mat4::from_cols_array(&t.pending.to_cols())
                .w_axis
                .truncate(),
            scale: Vec3::from_array(t.scale) * Vec3::from_array(delta.scale_factor()),
        }
    }

    fn stage(self, targets: &mut [Target], local: Local) -> Result<()> {
        targets[self.slot].pending = native(
            Affine::from_trs(
                local.translation.to_array(),
                local.rotation.to_array(),
                local.scale.to_array(),
            ),
            "Look transform",
        )?;
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct Rig {
    ancestors: Box<[Joint]>,
    spine: Joint,
    skull: Joint,
    followers: [Joint; 3],
}

impl Player {
    pub(in crate::character_cpu::bridge) fn bind_look(
        &mut self,
        cache: &PositionOnlyCharacterCache,
        joints: LookJoints,
    ) -> Result<()> {
        if self.generation != *cache.generation()
            || self.gestures.is_some()
            || self.lean_target.is_some()
            || self.look_rig.is_some()
        {
            return Err("Look must bind once to its own rig before overlays".into());
        }
        let nodes = &cache.data().nodes;
        let spine = joints.spine;
        let [head, left, right, hook] = [
            joints.skull,
            joints.left_shoulder,
            joints.right_shoulder,
            joints.spine_hook,
        ];
        let children = [head, left, right, hook];
        if nodes.get(spine).and_then(|n| n.parent).is_none()
            || children.iter().enumerate().any(|(i, &child)| {
                children[..i].contains(&child)
                    || nodes.get(child).and_then(|n| n.parent).map(|p| p as usize) != Some(spine)
            })
        {
            return Err("Look needs a non-root spine with four distinct direct children".into());
        }
        // Unanimated sockets (e.g. the spine attachment) need a rest slot
        // too. Every frame restores it, even after an overlay ends.
        let mut bind = |node: usize| -> Result<Joint> {
            let slot = if let Some(slot) = self.targets.iter().position(|t| t.node == node) {
                slot
            } else {
                self.targets
                    .push(new_target(cache, &self.definition, node)?);
                self.slots.resize(self.slots.len() + self.clips.len(), None);
                self.targets.len() - 1
            };
            let [x, y, z, w] = nodes[node].rotation_bits.map(f32::from_bits);
            Ok(Joint {
                slot,
                rest: Quat::from_xyzw(-x, -y, z, w).normalize(),
            })
        };
        let mut ancestors = Vec::new();
        let mut parent = nodes[spine].parent;
        while let Some(node) = parent {
            parent = nodes[node as usize].parent;
            // Presentation has already factored out the single player root.
            if parent.is_some() {
                ancestors.push(bind(node as usize)?);
            }
        }
        ancestors.reverse();
        self.look_rig = Some(Rig {
            ancestors: ancestors.into_boxed_slice(),
            spine: bind(spine)?,
            skull: bind(head)?,
            followers: [bind(left)?, bind(right)?, bind(hook)?],
        });
        Ok(())
    }
}

impl Rig {
    pub(super) fn nodes(&self, targets: &[Target]) -> [usize; 2] {
        [targets[self.spine.slot].node, targets[self.skull.slot].node]
    }

    pub(super) fn apply(
        &self,
        targets: &mut [Target],
        state: LookState,
        playing: bool,
    ) -> Result<Option<&'static str>> {
        let mut linear = Mat3::IDENTITY;
        let mut rotation = Quat::IDENTITY;
        let mut scale = 1.;
        for joint in &self.ancestors {
            let parent = joint.mixed(targets);
            linear *= Mat3::from_mat4(Mat4::from_cols_array(
                &targets[joint.slot].pending.to_cols(),
            ));
            rotation = (rotation * parent.rotation).normalize();
            // The analytic follower correction is valid only on a positive
            // uniform chain. A reflection cannot be detected from lengths.
            scale *= uniform(parent.scale).unwrap_or(0.);
        }
        let spine = self.spine.mixed(targets);
        let skull = self.skull.mixed(targets);
        let look = state.sample(rotation, spine.rotation, skull.rotation)?;
        let shift = look.local_shift(linear, spine.scale)?;
        if look.spine_local != spine.rotation {
            self.spine.stage(
                targets,
                Local {
                    rotation: look.spine_local,
                    ..spine
                },
            )?;
        }
        if look.skull_local != skull.rotation || shift != Vec3::ZERO {
            self.skull.stage(
                targets,
                Local {
                    translation: skull.translation + shift,
                    rotation: look.skull_local,
                    ..skull
                },
            )?;
        }
        if !playing {
            return Ok(None);
        }
        let [left_shoulder, right_shoulder, spine_hook] = self.followers.map(|j| j.mixed(targets));
        let pose = MixedPose {
            spine_parent_world: rotation,
            spine_parent_scale: Vec3::splat(scale),
            spine,
            skull,
            followers: Followers {
                left_shoulder,
                right_shoulder,
                spine_hook,
            },
        };
        // At an Euler pole or unsupported scale keep the authored shoulder
        // channels, not a stale correction or a partially changed hierarchy.
        let followers = match state.followers(&pose, look, shift) {
            Ok(f) => f,
            Err(reason) => return Ok(Some(reason)),
        };
        for (joint, local) in self.followers.iter().zip([
            followers.left_shoulder,
            followers.right_shoulder,
            followers.spine_hook,
        ]) {
            joint.stage(targets, local)?;
        }
        Ok(None)
    }
}
