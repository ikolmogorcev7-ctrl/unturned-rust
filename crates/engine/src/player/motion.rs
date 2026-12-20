//! Capsule movement shared by ordinary motion, support, steps and ladders.
//! Query budgets are fixed; exhausting a slide budget leaves the remaining
//! movement unapplied instead of passing through an unresolved contact.

use super::*;
use crate::collision::{SweepHit, sweep_capsule_aabb};

const CONTACT_GAP: f64 = 0.00001;
const MAX_SLIDE_CONTACTS: usize = 8;

impl Player {
    /// Gravity may touch a face steeper than the walkable limit. Such contact
    /// cannot support the player: stopping its vertical velocity would leave
    /// an airborne body hovering forever. Project the remaining downward path
    /// onto the real contact plane instead, with no added upward displacement.
    /// Geometric support/step/ladder probes still use straight `move_axis`.
    pub(super) fn move_downward(
        &mut self,
        delta: f32,
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) {
        debug_assert!(delta < 0.0);
        let mut remaining = [0.0, f64::from(delta), 0.0];
        for _ in 0..MAX_SLIDE_CONTACTS {
            let length = dot(remaining, remaining).sqrt();
            if length <= 1e-10 {
                break;
            }
            let Some(hit) = self.solid_capsule_hit(remaining, obstacles, scene) else {
                self.translate_checked(remaining, obstacles, scene);
                break;
            };
            let gap = if hit.triangle_index == usize::MAX {
                0.0
            } else {
                CONTACT_GAP
            };
            let fraction = (hit.fraction - gap / length).max(0.0);
            if !self.translate_checked(remaining.map(|value| value * fraction), obstacles, scene) {
                break;
            }
            if hit.surface_normal[1] >= WALKABLE_NORMAL_Y && hit.normal[1] > 0.0 {
                self.grounded = true;
                self.velocity[1] = 0.0;
                self.clear_jump_phase();
                return;
            }
            remaining = remaining.map(|value| value * (1.0 - fraction));
            let inward = dot(remaining, hit.normal);
            if inward >= -1e-12 {
                break;
            }
            remaining = std::array::from_fn(|axis| remaining[axis] - hit.normal[axis] * inward);
            // A second contact can change the tangent direction. Gravity alone
            // never climbs either face or acquires a new jump/step budget.
            remaining[1] = remaining[1].min(0.0);
        }
    }

    /// A rounded foot may touch a top while its feet are still lower than that
    /// top. Step limits apply to the real supporting surface, not this foot
    /// coordinate, or successive corner poses could bypass the step budget.
    pub(super) fn support_surface_height(
        &self,
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) -> Option<f64> {
        let hit = self.solid_capsule_hit([0.0, -0.001, 0.0], obstacles, scene)?;
        (hit.surface_normal[1] >= WALKABLE_NORMAL_Y).then(|| {
            f64::from(self.position[1]) - 0.001 * hit.fraction
                + f64::from(self.half_width()) * (1.0 - hit.normal[1])
        })
    }

    pub(super) fn solid_capsule_hit(
        &self,
        displacement: [f64; 3],
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) -> Option<SweepHit> {
        let capsule = self.collision_capsule().ok()?;
        let mut nearest = scene.and_then(|scene| scene.sweep_capsule(&capsule, displacement));
        for (_, obstacle) in capsule.sweep_candidates(obstacles, displacement) {
            if let Some(hit) = sweep_capsule_aabb(&capsule, obstacle, displacement)
                && nearest.as_ref().is_none_or(|old| {
                    hit.fraction < old.fraction
                        || (hit.fraction == old.fraction
                            && dot(hit.normal, displacement) < dot(old.normal, displacement))
                })
            {
                nearest = Some(hit);
            }
        }
        nearest
    }

    /// UP and DOWN are deliberately straight sweeps. The side pass below is
    /// responsible for contact sliding; a falling body never receives a
    /// horizontal displacement from an axis-only support query.
    pub(super) fn move_axis(
        &mut self,
        axis: usize,
        delta: f32,
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) -> Option<[f64; 3]> {
        if delta == 0.0 {
            return None;
        }
        let mut displacement = [0.0; 3];
        displacement[axis] = f64::from(delta);
        let Some(hit) = self.solid_capsule_hit(displacement, obstacles, scene) else {
            // Even a mathematically separated f64 endpoint can round inward
            // when the public pose is stored as f32 at distant world points.
            self.translate_checked(displacement, obstacles, scene);
            return None;
        };
        // Flat primitive planes can be rounded outward directly. Mesh contacts
        // keep the previous small arithmetic gap; curved contacts are also
        // checked after committing the f32 pose by side-pass translation.
        let gap = if hit.triangle_index == usize::MAX {
            0.0
        } else {
            CONTACT_GAP
        };
        let travel = (f64::from(delta.abs()) * hit.fraction - gap).max(0.0);
        let target = f64::from(self.position[axis]) + f64::from(delta.signum()) * travel;
        let target = if delta > 0.0 {
            outward_below(target)
        } else {
            outward_above(target)
        };
        let mut contact_displacement = [0.0; 3];
        contact_displacement[axis] = f64::from(target) - f64::from(self.position[axis]);
        let committed = self.translate_checked(contact_displacement, obstacles, scene);
        if axis == 1 {
            self.clear_jump_phase();
            self.grounded = committed && delta < 0.0 && hit.surface_normal[1] >= WALKABLE_NORMAL_Y;
        }
        self.velocity[axis] = 0.0;
        Some(hit.surface_normal)
    }

    /// Slide the requested side displacement against the real capsule contact
    /// normal. Projection cannot increase its length. A rounded lower contact
    /// may turn part of horizontal movement upward while a flat wall cannot.
    /// No source stepOffset is added to an ascending jump.
    pub(super) fn move_horizontal(
        &mut self,
        desired: [f32; 2],
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
        ground_support: Option<f64>,
    ) {
        let mut remaining = [f64::from(desired[0]), 0.0, f64::from(desired[1])];
        for _ in 0..MAX_SLIDE_CONTACTS {
            let length = dot(remaining, remaining).sqrt();
            if length <= 1e-10 {
                break;
            }
            // This absolute guard belongs to the original takeoff, rather than
            // the current edge. It cannot reset on successive airborne edges.
            if let Some(takeoff) = self.jump_takeoff_y {
                let maximum = f64::from(takeoff + source_jump_apex() + STEP_OFFSET);
                remaining[1] = remaining[1].min((maximum - f64::from(self.position[1])).max(0.0));
            }
            if let Some(support) = ground_support {
                remaining[1] = remaining[1]
                    .min((support + f64::from(STEP_OFFSET) - f64::from(self.position[1])).max(0.0));
            }
            let Some(hit) = self.solid_capsule_hit(remaining, obstacles, scene) else {
                self.translate_checked(remaining, obstacles, scene);
                break;
            };
            let fraction = (hit.fraction - CONTACT_GAP / length).max(0.0);
            let travel = remaining.map(|value| value * fraction);
            if !self.translate_checked(travel, obstacles, scene) {
                break;
            }
            remaining = remaining.map(|value| value * (1.0 - fraction));
            let inward = dot(remaining, hit.normal);
            if inward >= -1e-12 {
                break;
            }
            remaining = std::array::from_fn(|axis| remaining[axis] - hit.normal[axis] * inward);
            if remaining[1] > 0.0 {
                let top = self.walkable_edge_top(hit, obstacles, scene);
                // Finish rolling onto the very surface which already supports
                // the body. Tiny remaining rises are below the explicit step
                // helper's minimum lift, but must not stop motion after a
                // ladder exit. Larger rises still need its swept step route.
                // The anchor is fixed for this entire side pass; it cannot be
                // renewed at successive contacts to climb a taller obstacle.
                let grounded_finish = ground_support.zip(top).is_some_and(|(support, top)| {
                    support - f64::from(self.position[1]) <= f64::from(CONTACT_EPSILON)
                        && (top - support).abs() <= f64::from(CONTACT_EPSILON)
                        && top <= support + f64::from(STEP_OFFSET)
                });
                let eligible =
                    self.jump_takeoff_y.is_some() || self.ladder_exit.is_some() || grounded_finish;
                // Ordinary airborne motion does not gain a step or wall boost.
                // A vertical membrane also has a rounded contact edge, but no
                // supporting top: it cannot be used as a climbing foothold.
                if !eligible || top.is_none() {
                    remaining[1] = 0.0;
                }
            }
            let velocity = [
                f64::from(self.velocity[0]),
                0.0,
                f64::from(self.velocity[2]),
            ];
            let inward_velocity = dot(velocity, hit.normal).min(0.0);
            self.velocity[0] = (velocity[0] - hit.normal[0] * inward_velocity) as f32;
            self.velocity[2] = (velocity[2] - hit.normal[2] * inward_velocity) as f32;
        }
    }

    fn walkable_edge_top(
        &self,
        hit: SweepHit,
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) -> Option<f64> {
        if hit.normal[1] <= 0.0 {
            return None;
        }
        let radius = f64::from(self.half_width());
        let horizontal = hit.normal[0].hypot(hit.normal[2]);
        let mut point: [f64; 3] =
            std::array::from_fn(|axis| f64::from(self.position[axis]) - radius * hit.normal[axis]);
        point[1] += radius + 0.001;
        if horizontal > 1e-12 {
            for axis in [0, 2] {
                point[axis] -= hit.normal[axis] * 0.002 / horizontal;
            }
        }
        // This small sphere probes the real face immediately inside the edge;
        // it does not replace the complete body sweep/overlap checks above.
        let probe = Capsule::new(point, 0.00002, 0.00001).ok()?;
        let delta = [0.0, -0.01, 0.0];
        let mut nearest = scene.and_then(|scene| scene.sweep_capsule(&probe, delta));
        for (_, obstacle) in probe.sweep_candidates(obstacles, delta) {
            if let Some(hit) = sweep_capsule_aabb(&probe, obstacle, delta)
                && nearest
                    .as_ref()
                    .is_none_or(|old| hit.fraction < old.fraction)
            {
                nearest = Some(hit);
            }
        }
        let top = nearest?;
        (top.surface_normal[1] >= WALKABLE_NORMAL_Y)
            .then(|| point[1] - 0.01 * top.fraction + 0.00001 * (1.0 - top.normal[1]))
    }

    /// f32 poses can round a curved contact inward. Check the actual committed
    /// capsule, then retreat a bounded amount along the swept path if needed.
    /// Initial penetrations remain unsupported and never receive a teleport.
    fn translate_checked(
        &mut self,
        displacement: [f64; 3],
        obstacles: &(impl crate::BoxSource + ?Sized),
        scene: Option<&StaticTriangleScene>,
    ) -> bool {
        let origin = self.position;
        for retreat in [0.0, 0.00001, 0.0001, 0.001] {
            let length = dot(displacement, displacement).sqrt();
            let scale = if length == 0.0 {
                0.0
            } else {
                (1.0 - retreat / length).max(0.0)
            };
            self.position = std::array::from_fn(|axis| {
                (f64::from(origin[axis]) + displacement[axis] * scale) as f32
            });
            let Ok(capsule) = self.collision_capsule() else {
                break;
            };
            if !capsule
                .sweep_candidates(obstacles, [0.; 3])
                .any(|(_, aabb)| overlaps_capsule_aabb(&capsule, aabb))
                && scene.is_none_or(|scene| scene.first_overlap_capsule(&capsule).is_none())
            {
                return true;
            }
        }
        self.position = origin;
        false
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
