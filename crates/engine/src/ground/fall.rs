//! A free box against the static world. Spawn and drag from ItemManager.cs
//! (SDK c8f74c43). Contacts and sleeping are native approximations.
use super::{Body, DropWorld, ItemId, Quat, Shape, Vec3, contact::Contact};
use crate::FIXED_DT;
use glam::Mat3;

pub(super) mod recovery;

const QUIET_TICKS: u8 = 18;
const FRICTION: f32 = 0.6;
// ProjectSettings/DynamicsManager.asset. Clamp spin before integrating,
// allowing the current contact impulses to modify it for the next step.
const MAX_SPIN: f32 = 7.;
const MAX_SEPARATION_SPEED: f32 = 10.;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Fall {
    pub(super) anchor: Vec3,
    center: Vec3,
    turn: Quat,
    velocity: Vec3,
    spin: Vec3,
    quiet: u8,
}

impl Shape {
    pub fn spawn(self, id: ItemId, anchor: Vec3, yaw: f32, generation: u64) -> Fall {
        // Integer overloads [-15, 15). The mesh already has the source -90 X
        // basis (reflected Z). The last local axis now points down native Y.
        let mut x = (u64::from(id) ^ generation.rotate_left(31)).wrapping_mul(0x9E3779B97F4A7C15);
        x ^= x >> 29;
        let jitter = |v: u64| ((v % 30) as f32 - 15.).to_radians();
        let turn = (Quat::from_rotation_y(yaw)
            * Quat::from_rotation_x(-jitter(x))
            * Quat::from_rotation_y(-jitter(x >> 32)))
        .normalize();
        let mut fall = Fall {
            anchor,
            center: anchor + Vec3::Y * 0.75 + turn * (self.center - self.pivot),
            turn,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            quiet: 0,
        };
        fall.constrain_horizontal(self, true);
        fall
    }

    /// Uniform box of unit mass, inertia about the authored collider centre.
    fn inverse_inertia(self) -> Vec3 {
        let q = self.half * self.half;
        Vec3::splat(3.) / Vec3::new(q.y + q.z, q.z + q.x, q.x + q.y).max(Vec3::splat(1e-8))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Pending,
    Active,
    Sleeping,
}

impl Fall {
    // A region can load later. An out-of-world cell never will. Constrain
    // the whole translation so that the base, interaction pivot and physical
    // centre stay addressable even when the collider rotates about an offset.
    pub(super) fn constrain_horizontal(&mut self, shape: Shape, initial: bool) {
        let base = -(self.turn * shape.center);
        let pivot = base + self.turn * shape.pivot;
        for axis in [0, 2] {
            let limit = crate::POSITION_LIMITS[axis];
            let min = -limit - base[axis].min(pivot[axis]).min(0.);
            let max = limit - base[axis].max(pivot[axis]).max(0.);
            let old = self.center[axis];
            if min > max || !old.is_finite() {
                continue;
            }
            if old < min || old > max {
                self.center[axis] = old.clamp(min, max);
                if initial {
                    self.anchor[axis] += self.center[axis] - old;
                }
                if (old > max && self.velocity[axis] > 0.)
                    || (old < min && self.velocity[axis] < 0.)
                {
                    self.velocity[axis] = 0.;
                }
            }
        }
    }

    // A parked v3 body never gets another physics tick. Wake only the
    // old lower-limit marker near a missing terrain edge, then check support
    // when the relevant window becomes available.
    pub(super) fn parked_off_edge(
        &self,
        shape: Shape,
        terrain: &crate::terrain::HeightField,
    ) -> bool {
        let marker = -crate::POSITION_LIMITS[1] + self.extent_y(shape);
        (self.center.y - marker).abs() <= 0.0001
            && self.velocity == Vec3::ZERO
            && self.spin == Vec3::ZERO
            && self.outside_release(terrain.bounds())
    }

    fn outside_release(&self, (lo, hi): ([f32; 2], [f32; 2])) -> bool {
        let inside = |p: Vec3| (lo[0]..=hi[0]).contains(&p.x) && (lo[1]..=hi[1]).contains(&p.z);
        let dx = self.anchor.x.clamp(lo[0], hi[0]) - self.anchor.x;
        let dz = self.anchor.z.clamp(lo[1], hi[1]) - self.anchor.z;
        !inside(self.anchor) && !inside(self.center) && dx * dx + dz * dz <= 4.
    }

    // A v3 drop made at a map edge could have both its anchor and its
    // centre outside the height field. Only repair the narrow release band.
    // Wait for the loaded window and preserve support on authored geometry.
    fn release_bounds(
        &mut self,
        shape: Shape,
        world: DropWorld<'_>,
    ) -> Option<([f32; 2], [f32; 2])> {
        let terrain = world.terrain?;
        let (lo, hi) = terrain.bounds();
        let inside = |p: Vec3| (lo[0]..=hi[0]).contains(&p.x) && (lo[1]..=hi[1]).contains(&p.z);
        if !inside(self.anchor) {
            if self.quiet != 0 || !self.outside_release((lo, hi)) {
                return None;
            }
            let depth = (self.center.y + crate::POSITION_LIMITS[1]).max(0.1);
            let radius = f64::from(shape.half.min_element().min(0.1));
            if super::sphere_distance(
                self.center,
                -Vec3::Y,
                depth,
                world.boxes,
                world.triangles,
                None,
                radius,
            ) < depth
            {
                return None;
            }
            for (i, axis) in [0, 2].into_iter().enumerate() {
                let inset = 0.1_f32.min((hi[i] - lo[i]) * 0.25);
                let old = self.anchor[axis];
                self.anchor[axis] = old.clamp(lo[i] + inset, hi[i] - inset);
                self.center[axis] += self.anchor[axis] - old;
            }
            if let Some(y) = terrain.height_at(self.anchor.x, self.anchor.z) {
                let bottom = y + self.extent_y(shape);
                if self.center.y < bottom {
                    self.center.y = bottom;
                    self.velocity = Vec3::ZERO;
                    self.spin = Vec3::ZERO;
                }
            }
        }
        Some((lo, hi))
    }

    fn slow(&self) -> bool {
        self.velocity.length_squared() < 0.012_f32.powi(2)
            && self.spin.length_squared() < 0.035_f32.powi(2)
    }

    pub(super) fn valid_phase(&self, shape: Shape, phase: Phase, asleep: bool) -> bool {
        if asleep != (phase == Phase::Sleeping)
            || !self.velocity.is_finite()
            || !self.spin.is_finite()
            || (self.quiet > 0 && !self.slow())
        {
            return false;
        }
        match phase {
            Phase::Active => self.quiet < QUIET_TICKS,
            Phase::Sleeping => self.quiet == QUIET_TICKS,
            Phase::Pending => {
                let initial =
                    self.anchor + Vec3::Y * 0.75 + self.turn * (shape.center - shape.pivot);
                self.quiet == 0
                    && self.velocity == Vec3::ZERO
                    && self.spin == Vec3::ZERO
                    && self.center.abs_diff_eq(initial, 0.0005)
            }
        }
    }

    /// The support point can be clear while the item, lifted 0.75 m
    /// above it and rotated about its pivot, would be behind a second
    /// surface. Test the actual pose and the lift, even for a thin shelf.
    fn release_fits(&self, shape: Shape, feet: Vec3, world: DropWorld<'_>) -> bool {
        let start = self.anchor.with_y(feet.y + 1.);
        if self.enclosed(shape, world)
            || (self.center.distance_squared(start) > 1e-10 && !world.visible(start, self.center))
        {
            return false;
        }
        let frame = Mat3::from_quat(self.turn * shape.orientation);
        let mut contacts = world.contacts_with_floor(self.center, frame, shape.half, false);
        !contacts
            .all()
            .iter()
            .any(|c| c.normal.y <= 0. && c.depth > super::contact::SKIN)
    }

    /// Ownership has already changed. Reuse the same ID and orientation,
    /// reducing only the horizontal distance to the releasing player.
    pub(super) fn clear_release(&mut self, shape: Shape, feet: Vec3, world: DropWorld<'_>) {
        // A blocked lift in settle() gives the feet themselves as the
        // anchor. Disallow the usual lift above that same obstruction.
        if self.anchor == feet && world.release_start(feet).is_none() {
            self.release_inside_capsule(shape, feet);
            return;
        }
        if self.release_fits(shape, feet, world) {
            return;
        }
        let delta = (self.anchor - feet).with_y(0.);
        for factor in [0.5, 0.] {
            self.anchor = world.settle(feet, delta * factor, shape.half.max_element());
            self.center = self.anchor + Vec3::Y * 0.75 + self.turn * (shape.center - shape.pivot);
            self.constrain_horizontal(shape, true);
            if self.release_fits(shape, feet, world) {
                return;
            }
        }
        self.release_inside_capsule(shape, feet);
    }

    fn release_inside_capsule(&mut self, shape: Shape, feet: Vec3) {
        // Leave the sound at the release point, on the player's side.
        self.anchor = feet;
        self.center = feet + Vec3::Y * 0.4;
        self.constrain_horizontal(shape, true);
    }

    /// Triangle faces are two-sided in the contact solver. A floor on
    /// the wrong side of a solid's bottom face can produce a positive
    /// normal too. Only reject full containment by one solid box, using
    /// the exact bounds of the oriented shape without contact padding.
    pub(super) fn enclosed(&self, shape: Shape, world: DropWorld<'_>) -> bool {
        let extent = Mat3::from_quat(self.turn * shape.orientation).abs() * shape.half;
        let lo = self.center - extent;
        let hi = self.center + extent;
        let center = self.center.as_dvec3().to_array();
        world.boxes.view().query(center, center).any(|(_, b)| {
            lo.cmpge(Vec3::from_array(b.min)).all() && hi.cmple(Vec3::from_array(b.max)).all()
        })
    }

    /// A new free fall must have somewhere to land. Accept contact at
    /// the edge of the oriented shape, the existing narrow edge recovery,
    /// and independent box or mesh platforms beyond the height field.
    pub(super) fn has_landing_surface(&self, shape: Shape, world: DropWorld<'_>) -> bool {
        let Some(terrain) = world.terrain else {
            return true;
        };
        if self.outside_release(terrain.bounds())
            || terrain
                .height_at(self.center.x, self.center.z)
                .is_some_and(|h| self.center.y >= h)
        {
            return true;
        }
        world.supports_fall(
            self.center,
            Mat3::from_quat(self.turn * shape.orientation),
            shape.half,
        )
    }

    /// A sleeping body has no future simulation step to correct an
    /// impossible position. Use the same oriented contacts as the solver.
    /// Allow a few contact skins for separation over the final substeps
    /// and f32 resolution at map edges. Friction can also carry load.
    #[cfg(test)]
    pub(super) fn can_rest(&self, shape: Shape, world: DropWorld<'_>) -> bool {
        self.can_rest_with_floor(shape, world, false)
    }
    pub(super) fn can_rest_with_floor(
        &self,
        shape: Shape,
        world: DropWorld<'_>,
        flat: bool,
    ) -> bool {
        if self.enclosed(shape, world) || (flat && self.below_plane(shape)) {
            return false;
        }
        let frame = Mat3::from_quat(self.turn * shape.orientation);
        let half = shape.half + Vec3::splat(4. * super::contact::SKIN);
        let mut contacts = world.contacts_with_floor(self.center, frame, half, flat);
        let points = contacts.all();
        // One vertical face cannot provide pressure by itself. Opposing
        // contacts can supply it in a narrow gap, with friction carrying
        // weight. Use a small angular tolerance for transformed normals.
        points.iter().any(|point| {
            let n = point.normal;
            n.y > 1e-5
                || (n.y + FRICTION * (1. - n.y * n.y).max(0.).sqrt() > 0.
                    && points
                        .iter()
                        .any(|other| n.x * other.normal.x + n.z * other.normal.z < -1e-5))
        })
    }

    fn extent_y(&self, shape: Shape) -> f32 {
        (Mat3::from_quat(self.turn * shape.orientation).abs() * shape.half).y
    }

    pub(crate) fn below_plane(&self, shape: Shape) -> bool {
        self.center.y < 0. && self.center.y + self.extent_y(shape) < 0.
    }

    pub(super) fn linear_motion(&self) -> (Vec3, Vec3) {
        (self.center, self.velocity)
    }

    pub(super) fn wake(&mut self) {
        self.quiet = 0;
    }

    pub fn body(&self, id: ItemId, shape: Shape) -> Body {
        let mut body = shape.placed(id, self.center - self.turn * shape.center, self.turn);
        body.anchor = self.anchor;
        body
    }

    /// Advance exactly one simulation tick. Only supported bodies can sleep.
    pub fn step(&mut self, shape: Shape, world: DropWorld<'_>) -> bool {
        self.step_with_floor(shape, world, false)
    }
    pub(super) fn step_with_floor(
        &mut self,
        shape: Shape,
        world: DropWorld<'_>,
        flat: bool,
    ) -> bool {
        if self.quiet >= QUIET_TICKS {
            return true;
        }
        let bounds = self.release_bounds(shape, world);
        // The implicit floor exists only in a standalone scene without terrain.
        // Recover an old falling record that already passed through it. Beyond
        // the lowest possible terrain, park escaped bodies at the world bound.
        if flat && self.below_plane(shape) {
            self.center.y = self.extent_y(shape);
            self.velocity = Vec3::ZERO;
            self.spin = Vec3::ZERO;
            self.quiet = 0;
        } else if self.center.y < -crate::POSITION_LIMITS[1]
            && self.center.y + self.extent_y(shape) < -crate::POSITION_LIMITS[1]
        {
            self.center.y = -crate::POSITION_LIMITS[1] + self.extent_y(shape);
            self.velocity = Vec3::ZERO;
            self.spin = Vec3::ZERO;
            self.quiet = QUIET_TICKS;
            return true;
        }
        let radius = shape.half.length();
        let movement = (self.velocity.length() + self.spin.length() * radius) * FIXED_DT;
        // Limit travel between narrow-phase tests for long falls and thin boxes.
        let thickness = shape.half.min_element();
        let normal_steps = ((movement / (0.5 * thickness).max(0.005)).ceil() as u32).clamp(4, 16);
        // A two-sided face chooses its normal from the approaching centre.
        // Leave at least one sample between first possible contact and the
        // centre crossing the face. Keep the existing cadence for thicker
        // objects. Bound pathological inputs even for sub-millimetre shapes.
        const MAX_STEPS: u32 = 1024;
        let travel = movement + 9.81 * FIXED_DT * FIXED_DT;
        let crossing_steps = (travel / (thickness + super::contact::SKIN)).ceil() as u32;
        let steps = normal_steps.max(crossing_steps.min(MAX_STEPS));
        let dt = FIXED_DT / steps as f32;
        let principal = Mat3::from_diagonal(shape.inverse_inertia());
        let mut supported = false;
        for _ in 0..steps {
            self.velocity.y -= 9.81 * dt;
            self.velocity *= 1. - 0.5 * dt;
            self.spin = self.spin.clamp_length_max(MAX_SPIN) * (1. - 0.1 * dt);
            self.center += self.velocity * dt;
            if let Some((lo, hi)) = bounds {
                for (i, axis) in [0, 2].into_iter().enumerate() {
                    let inset = thickness.min(0.1).min((hi[i] - lo[i]) * 0.25);
                    let p = self.center[axis];
                    let next = p.clamp(lo[i] + inset, hi[i] - inset);
                    if p != next {
                        self.center[axis] = next;
                        if self.velocity[axis] * (p - next) > 0. {
                            self.velocity[axis] = 0.;
                        }
                    }
                }
            }
            self.turn = (Quat::from_scaled_axis(self.spin * dt) * self.turn).normalize();
            let frame = Mat3::from_quat(self.turn * shape.orientation);
            let mut contacts = world.contacts_with_floor(self.center, frame, shape.half, flat);
            let points = contacts.all();
            if points.is_empty() {
                continue;
            }
            let inverse = frame * principal * frame.transpose();
            // Split positional correction from momentum. A deep initial
            // intersection must not launch the item into the air.
            let mut correction = Vec3::ZERO;
            for p in points.iter() {
                correction += p.normal * (p.depth - correction.dot(p.normal)).max(0.);
            }
            self.center += correction.clamp_length_max(MAX_SEPARATION_SPEED * dt);
            // Near a lip, a fast flat landing has to redistribute the load
            // across a short lever before angular velocity is integrated.
            let passes = if self.velocity.length_squared() > 0.25 && points.len() >= 3 {
                24
            } else {
                8
            };
            for _ in 0..passes {
                for p in points.iter_mut() {
                    self.resolve(inverse, p);
                }
            }
            supported |= points.iter().any(|p| p.impulse.y > 0.);
        }
        self.constrain_horizontal(shape, false);
        let quiet = supported && self.slow();
        self.quiet = if quiet { self.quiet + 1 } else { 0 };
        self.quiet >= QUIET_TICKS
    }

    fn resolve(&mut self, inverse: Mat3, p: &mut Contact) {
        let r = p.arm;
        let n = p.normal;
        let at_contact = |v: Vec3, w: Vec3| v + w.cross(r);
        let effective_mass = |axis: Vec3| {
            let torque = r.cross(axis);
            (1. + torque.dot(inverse * torque)).recip()
        };
        // Accumulated impulses can be reduced in later passes, but the
        // surface cannot pull a tipping box back onto a tabletop.
        let previous = p.impulse.dot(n);
        let approach = n.dot(at_contact(self.velocity, self.spin));
        let load = (previous - approach * effective_mass(n)).max(0.);
        let delta = n * (load - previous);
        self.velocity += delta;
        self.spin += inverse * r.cross(delta);

        let speed = at_contact(self.velocity, self.spin);
        let slip = speed - n * speed.dot(n);
        let old = p.impulse - n * previous;
        let friction = (old - slip * effective_mass(slip.normalize_or_zero()))
            .clamp_length_max(FRICTION * load);
        self.velocity += friction - old;
        self.spin += inverse * r.cross(friction - old);
        p.impulse = n * load + friction;
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
