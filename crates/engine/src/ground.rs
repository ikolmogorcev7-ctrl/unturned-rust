//! Spatial rules for loose items. Inventory owns identity and contents.
//! PlayerInteract.cs:174-195 and ItemManager.cs:118-135,157-212 (SDK c8f74c43).
use crate::inventory::ItemId;
use glam::{Quat, Vec3};

pub const REACH: f32 = 4.;
pub const THIRD_PERSON_REACH: f32 = 6.;

/// Offsets are relative to the resting point directly under the mesh centre.
/// The model pivot, collider centre and renderer bounds need not coincide.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Shape {
    pub half: Vec3,
    pub orientation: Quat,
    pub center: Vec3,
    pub pivot: Vec3,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub id: ItemId,
    /// Tick of this particular release in the current world. Map items
    /// and existing bodies on opening a save start at zero. A new
    /// connection never accepts gestures from the previous world.
    pub(crate) appeared: u64,
    pub base: Vec3,
    /// Immutable spawn anchor used by world audio, independent of the moving mesh.
    pub anchor: Vec3,
    pub rotation: Quat,
    pub pivot: Vec3,
    pub visual: Vec3,
    center: Vec3,
    inverse: Quat,
    half: Vec3,
}

impl Shape {
    pub fn at(self, id: ItemId, base: Vec3, yaw: f32) -> Body {
        self.placed(id, base, Quat::from_rotation_y(yaw))
    }

    pub(crate) fn placed(self, id: ItemId, base: Vec3, turn: Quat) -> Body {
        Body {
            id,
            appeared: 0,
            base,
            anchor: base,
            rotation: turn,
            pivot: base + turn * self.pivot,
            visual: base + turn * Vec3::Y * self.height,
            center: base + turn * self.center,
            inverse: (turn * self.orientation).conjugate(),
            half: self.half,
        }
    }
}

mod contact;
mod quality;
pub use ownership::MapSpawn;
pub use quality::WorldQuality;
mod water;
pub use water::{Aim, WaterVolume};
mod dynamics;
mod fall;
pub(crate) use dynamics::MotionSave;
pub use dynamics::{Dynamics, InsertError, Origin, VisibleBodies};
mod clearance;
mod interaction;
mod ownership;
pub use clearance::sphere_distance;
pub(crate) use ownership::ReleaseScene;
pub use ownership::{GroundAction, GroundRequest, LooseSpawn, PickupTarget, Release};
mod ray;
pub use contact::DropWorld;
pub use fall::Fall;
pub use interaction::{InteractionRay, RayTarget};

impl Body {
    /// Interaction and motion use the collider centre even if the sound
    /// anchor and the model origin lie across the regional seam.
    pub(crate) fn covered_by(&self, window: &crate::regions::Window) -> bool {
        window.supports_item(self.center.to_array())
    }

    pub fn nearby(self, eyes: Vec3, clear: impl FnOnce(Vec3, Vec3) -> bool) -> bool {
        eyes.distance_squared(self.pivot) <= REACH * REACH && clear(eyes, self.visual)
    }

    /// Intersect a unit world ray with the original oriented BoxCollider.
    /// Like a Unity raycast, ignore a collider enclosing the ray origin.
    pub fn hit(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        let p = self.inverse * (from - self.center);
        let d = self.inverse * dir;
        let mut enter = 0_f32;
        let mut exit = reach;
        for axis in 0..3 {
            let (o, v, h) = (p[axis], d[axis], self.half[axis]);
            if v.abs() < 1e-7 {
                if o.abs() > h {
                    return None;
                }
                continue;
            }
            let a = (-h - o) / v;
            let b = (h - o) / v;
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return None;
            }
        }
        (enter > 0.).then_some(enter)
    }
}

/// A reproducible scatter for one release. The support query is external, so
/// server and client can share this policy without depending on a renderer.
pub fn scatter(id: ItemId, revision: u64, yaw: f32, overflow: bool) -> (Vec3, f32) {
    let mut bits = (u64::from(id) ^ revision.rotate_left(32)).wrapping_mul(0x9E3779B97F4A7C15);
    bits ^= bits >> 29;
    let forward = Vec3::new(yaw.sin(), 0., -yaw.cos());
    let (offset, radius) = if overflow { (0., 0.75) } else { (0.5, 0.125) };
    // Share support samples in large batches. One slot per 12.5 cm.
    let sample = |n: u64| ((n % 13) as f32 - 6.) * (radius / 6.);
    let angle = (((bits >> 32) % 360) as f32).to_radians();
    (
        forward * offset + Vec3::new(sample(bits), 0., sample(bits >> 16)),
        angle,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shape() -> Shape {
        Shape {
            half: Vec3::new(0.5, 0.12, 0.1),
            orientation: Quat::IDENTITY,
            center: Vec3::ZERO,
            pivot: Vec3::ZERO,
            height: 0.1,
        }
    }

    #[test]
    fn oriented_faces_range_and_parallel_rays() {
        let b = shape().at(8, Vec3::new(0., 0., -4.5), std::f32::consts::FRAC_PI_2);
        assert!((b.hit(Vec3::ZERO, -Vec3::Z, 4.).unwrap() - 4.).abs() < 1e-6);
        assert_eq!(b.hit(Vec3::ZERO, -Vec3::Z, 3.99), None);
        assert_eq!(b.hit(Vec3::X * 0.2, -Vec3::Z, 6.), None);
        assert_eq!(b.hit(b.base, -Vec3::Z, 6.), None);
        let a = shape().at(9, b.base, 0.);
        assert_eq!(a.hit(Vec3::ZERO, -Vec3::Z, 4.), None);
        assert!(a.hit(Vec3::ZERO, -Vec3::Z, 6.).is_some());
    }

    #[test]
    fn nearby_uses_eye_to_pivot_distance_but_checks_the_visual_center() {
        let mut s = shape();
        s.pivot = Vec3::X;
        let b = s.at(3, 3. * Vec3::X, 0.);
        assert!(b.nearby(Vec3::ZERO, |_, to| to == b.visual));
        assert!(!b.nearby(Vec3::ZERO, |_, _| false));
        assert!(!b.nearby(-Vec3::X * 0.001, |_, _| true));
    }

    #[test]
    fn observation_buckets_follow_both_offsets_without_duplicating_a_hit() {
        let mut published = VisibleBodies::default();
        for edge in [-128., -16., 0., 16., 128.] {
            for sign in [-1., 1.] {
                // The centre and pivot can be across two 16 m cell edges.
                let origin = Vec3::new(edge + sign * 10., 1., 0.);
                let mut s = shape();
                s.pivot = -sign * Vec3::X * 12.;
                s.center = sign * Vec3::X * 16.;
                let b = s.at(5, origin, 0.);
                let prior = published.get(5).map(|p| p.pivot);
                published.put(b);
                published.put(b);
                assert_eq!(published.values().len(), 1);
                for eye in [b.center, b.pivot, b.base] {
                    let selected: Vec<_> = published
                        .candidates(eye)
                        .map(|p| (p.id, p.center, p.pivot))
                        .collect();
                    assert_eq!(selected, [(5, b.center, b.pivot)]);
                }
                if let Some(old) = prior {
                    let eye = old + Vec3::Z;
                    let nearby = published.nearby(eye, |_, _| true);
                    assert_eq!(nearby.contains(&5), b.nearby(eye, |_, _| true));
                }
                let near = b.pivot + 4. * Vec3::Y;
                assert_eq!(
                    published.nearby(near, |a, z| {
                        assert_eq!((a, z), (near, b.visual));
                        true
                    }),
                    [5].into()
                );
                assert!(
                    published
                        .nearby(b.center, |_, _| panic!("distant pivot"))
                        .is_empty()
                );
                let ray = InteractionRay {
                    eye: b.center + Vec3::Z * 2.,
                    direction: -Vec3::Z,
                    third_person: false,
                };
                assert_eq!(
                    ray.item(published.candidates(ray.eye), None, |_, _| true),
                    Some(5)
                );
            }
        }
        let last = *published.get(5).unwrap();
        published.remove(5);
        published.remove(5);
        assert!(published.get(5).is_none());
        for eye in [last.center, last.pivot] {
            assert_eq!(published.candidates(eye).count(), 0);
        }
    }

    #[test]
    fn an_observed_body_and_a_local_body_use_the_same_solid_wall_and_four_metres() {
        let mut published = VisibleBodies::default();
        let eye = Vec3::Y;
        let ray = InteractionRay {
            eye,
            direction: -Vec3::Z,
            third_person: false,
        };
        let wall = [crate::Aabb {
            min: [-1., 0., -1.1],
            max: [1., 2., -1.],
        }];
        for distance in [2., 4.01, 4., 3.99, 2.] {
            let b = shape().at(42, eye - distance * Vec3::Z, 0.);
            published.put(b);
            for blocked in [true, false] {
                let world = if blocked {
                    DropWorld {
                        boxes: &wall,
                        ..Default::default()
                    }
                } else {
                    DropWorld::default()
                };
                let ids = published.nearby(eye, |p, q| world.visible(p, q));
                assert_eq!(ids.contains(&42), b.nearby(eye, |p, q| world.visible(p, q)));
                assert_eq!(ids.contains(&42), distance <= 4. && !blocked);
                // The front face of the box is closer than its pivot.
                let target = ray.item(published.candidates(eye), None, |p, q| world.visible(p, q));
                assert_eq!(target, (!blocked).then_some(42));
            }
        }
    }

    #[test]
    fn spill_and_manual_drop_have_distinct_footprints() {
        for id in 1..=16_384 {
            let (p, a) = scatter(id, 12, 0., false);
            assert!((p + Vec3::Z * 0.5).abs().max_element() <= 0.125);
            let degrees = a.to_degrees();
            assert!((0.0..360.).contains(&degrees) && (degrees.round() - degrees).abs() < 0.001);
            let (p, _) = scatter(id, 12, 0., true);
            assert!(p.abs().max_element() <= 0.75);
        }
    }
}
