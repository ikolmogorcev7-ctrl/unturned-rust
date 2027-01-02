//! Inspect uses an independent set of boxes. Keep blockers in the query
//! even when their action (for instance removing a shirt) is unavailable.
use super::{Bank, CaptureMesh, Result};
use crate::inspect_projection::Ray;
use glam::{Mat4, Vec3};
use native_engine::inventory::DefinitionId;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub(crate) enum Target {
    Block,
    Shirt,
    Pants,
    Worn(DefinitionId),
    #[serde(skip)]
    Item,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shape {
    center: [f32; 3],
    size: [f32; 3],
}

impl Shape {
    fn valid(self) -> bool {
        self.center.iter().all(|v| v.abs() <= 4.) && self.size.iter().all(|&v| v > 0. && v <= 8.)
    }

    pub(super) fn at(self, root: Mat4, target: Target) -> Collider {
        Collider {
            frame: root * Mat4::from_translation(self.center.into()),
            half: Vec3::from(self.size) * 0.5,
            target,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Forms {
    pub hand: Shape,
    pub stowed: Option<Shape>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Anchor {
    joint: usize,
    target: Target,
    shape: Shape,
}

impl Anchor {
    pub(super) fn sample(&self, mesh: &CaptureMesh) -> Result<Collider> {
        let joint = mesh.joint_in_mesh(self.joint)?;
        Ok(self
            .shape
            .at(Mat4::from_cols_array(&joint.to_cols()), self.target))
    }
}

impl Bank {
    pub(crate) fn supports_clothing(&self, valid: impl Fn(DefinitionId) -> bool) -> bool {
        self.inspect.as_ref().is_none_or(|anchors| {
            anchors.iter().all(|a| match a.target {
                Target::Worn(k) => valid(k),
                _ => true,
            })
        })
    }
    pub(crate) fn authored(&self) -> bool {
        self.inspect.is_some()
    }
    pub(super) fn check_inspect(&self, mesh: &CaptureMesh) -> Result<()> {
        if let Some(anchors) = &self.inspect {
            // Reserve at most one body anchor per joint and a small set of
            // clothing alternatives. The item boxes have their own model cap.
            let mut body = std::collections::BTreeSet::new();
            let mut wear = std::collections::BTreeSet::new();
            let mut counts = [0; 3];
            if anchors.len() > 32 {
                return Err("Inspect anchor limit".into());
            }
            for a in anchors {
                let unique = match a.target {
                    Target::Worn(kind) => kind != 0 && wear.insert(kind),
                    Target::Item => false,
                    target => {
                        counts[match target {
                            Target::Block => 0,
                            Target::Shirt => 1,
                            _ => 2,
                        }] += 1;
                        body.insert(a.joint)
                    }
                };
                if !unique || !a.shape.valid() {
                    return Err("Invalid Inspect anchor".into());
                }
                a.sample(mesh)?;
            }
            if counts != [1, 3, 2] {
                return Err("Incomplete Inspect rig".into());
            }
        }
        for m in &self.models {
            if self.inspect.is_some() != m.inspect.is_some()
                || m.inspect.as_ref().is_some_and(|b| {
                    !b.hand.valid()
                        || b.stowed.is_some_and(|s| !s.valid())
                        || b.stowed.is_some() != m.stow.iter().any(Option::is_some)
                })
            {
                return Err("Incomplete Inspect model".into());
            }
        }
        Ok(())
    }
}

pub(crate) struct Collider {
    frame: Mat4,
    half: Vec3,
    target: Target,
}

pub(crate) fn nearest(
    poses: &[Collider],
    ray: Ray,
    wearing: impl Fn(DefinitionId) -> bool,
) -> Option<Target> {
    let mut limit = 8.;
    let mut hit = None;
    for b in poses {
        if let Target::Worn(kind) = b.target
            && !wearing(kind)
        {
            continue;
        }
        if let Some(d) = ray.intersect_box(b.frame, b.half, limit)
            && (hit.is_none() || d < limit)
        {
            limit = d;
            hit = Some(b.target);
        }
    }
    hit
}

#[cfg(test)]
impl Collider {
    pub(crate) fn inspect_sample(&self) -> (Target, Vec3) {
        (self.target, self.frame.w_axis.truncate())
    }

    /// The can's fixed shell is at the prefab origin. Its extrema should
    /// touch all six local planes, even as the hook and root animate.
    pub(crate) fn assert_shell(&self, vertices: &[[f32; 3]]) {
        assert_eq!(self.target, Target::Item);
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let inv = self.frame.as_dmat4().inverse();
        for &v in vertices {
            let local = inv.transform_point3(Vec3::from(v).as_dvec3()).as_vec3();
            lo = lo.min(local);
            hi = hi.max(local);
        }
        let error = (hi - self.half)
            .abs()
            .max((lo + self.half).abs())
            .max_element();
        assert!(
            error < 0.0005,
            "shell bounds {lo:?}..{hi:?}, half {:?}, local error {error}",
            self.half
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect_projection::Camera;
    use glam::Vec2;

    #[test]
    fn inspect_skull_blocks_and_unequipped_clothing_has_no_body() {
        let camera = Camera::new([0., 0., 100., 100.], 0., 0., true).unwrap();
        let ray = camera.ray(Vec2::splat(50.)).unwrap();
        let at = |target, d| {
            Shape {
                size: [0.5; 3],
                center: [0.; 3],
            }
            .at(
                Mat4::from_translation(ray.origin() + ray.direction() * d),
                target,
            )
        };
        let poses = [
            at(Target::Shirt, 6.),
            at(Target::Worn(89), 4.),
            at(Target::Item, 3.),
            at(Target::Block, 2.),
        ];
        assert_eq!(nearest(&poses[..2], ray, |_| false), Some(Target::Shirt));
        assert_eq!(
            nearest(&poses[..2], ray, |id| id == 89),
            Some(Target::Worn(89))
        );
        assert_eq!(nearest(&poses[..3], ray, |_| true), Some(Target::Item));
        assert_eq!(nearest(&poses, ray, |_| true), Some(Target::Block));
        assert_eq!(nearest(&[at(Target::Pants, 9.)], ray, |_| true), None);
    }

    #[test]
    fn center_is_local_and_full_sizes_are_halved_once() {
        let shape = Shape {
            size: [0.4, 0.2, 0.6],
            center: [0.5, 0., -0.1],
        };
        let mut frame = Mat4::from_scale(Vec3::new(-1., 1., 0.001));
        frame.w_axis = glam::Vec4::new(1., 2., 3., 1.);
        let b = shape.at(frame, Target::Item);
        assert_eq!(b.half, Vec3::new(0.2, 0.1, 0.3));
        assert_eq!(b.frame.w_axis.truncate(), Vec3::new(0.5, 2., 2.9999));
        assert!(
            !Shape {
                size: [1., 0., 1.],
                ..shape
            }
            .valid()
        );
        assert!(
            !Shape {
                center: [f32::NAN; 3],
                ..shape
            }
            .valid()
        );
        assert!(serde_json::from_str::<Target>("\"Item\"").is_err());
    }
}
