//! A fixed-tick interaction query. No mesh, visible-instance list or frame is required.
use super::{Body, REACH, THIRD_PERSON_REACH};
use crate::inventory::ItemId;
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct InteractionRay {
    pub eye: Vec3,
    pub direction: Vec3,
    pub third_person: bool,
}

/// The same nearest visible target for hover, a pickup and a ladder entry.
/// A stored intention still has to name this exact item or ladder.
pub enum RayTarget {
    Item(ItemId),
    Ladder(crate::ladder::LadderHit),
}

impl InteractionRay {
    /// Fixed eye position shared by aim, ladder checks and Nearby.
    pub fn eyes(player: &crate::Player) -> Vec3 {
        Vec3::from_array(player.position) + Vec3::Y * player.eye_height()
    }

    pub fn target<'a>(
        self,
        player: &crate::Player,
        ladders: &[crate::ladder::LadderVolume],
        sight: super::DropWorld<'_>,
        drops: impl IntoIterator<Item = &'a Body>,
    ) -> Option<RayTarget> {
        let ladder = self.ladder(player, ladders, sight);
        let limit = ladder.as_ref().map(|hit| hit.distance);
        self.item(drops, limit, |from, to| sight.visible(from, to))
            .map(RayTarget::Item)
            .or_else(|| ladder.map(RayTarget::Ladder))
    }

    /// Original eyes-only ray. Used by old recorded commands, which did
    /// not identify a shoulder. Current aimed actions use TurnInput::sight.
    pub fn from_player(player: &crate::Player, direction: Vec3, third_person: bool) -> Self {
        Self {
            eye: Self::eyes(player),
            direction,
            third_person,
        }
    }

    /// Test the solid world with exactly the same origin and reach used for items.
    pub fn ladder(
        self,
        player: &crate::Player,
        ladders: &[crate::ladder::LadderVolume],
        world: super::DropWorld<'_>,
    ) -> Option<crate::ladder::LadderHit> {
        if ladders.is_empty() || player.is_climbing() {
            return None;
        }
        crate::ladder::target_ladder(
            ladders,
            self.eye.to_array(),
            self.direction.to_array(),
            self.reach(),
        )
        .filter(|hit| world.visible(self.eye, hit.point.into()))
    }

    pub fn reach(self) -> f32 {
        if self.third_person {
            THIRD_PERSON_REACH
        } else {
            REACH
        }
    }

    /// The nearest usable ladder limits the ray. Items win ties with a
    /// trigger. Equal item distances use stable IDs regardless of iteration.
    pub fn item<'a>(
        self,
        drops: impl IntoIterator<Item = &'a Body>,
        trigger: Option<f32>,
        clear: impl FnOnce(Vec3, Vec3) -> bool,
    ) -> Option<ItemId> {
        let direction = self.direction.try_normalize()?;
        let mut nearest = trigger.unwrap_or_else(|| self.reach());
        if !self.eye.is_finite() || !(0.0..=self.reach()).contains(&nearest) {
            return None;
        }
        let mut selected = None;
        for body in drops {
            if let Some(distance) = body.hit(self.eye, direction, nearest)
                && (distance < nearest || selected.is_none_or(|id| body.id < id))
            {
                nearest = distance;
                selected = Some(body.id);
            }
        }
        selected.filter(|_| clear(self.eye, self.eye + direction * nearest))
    }
}

impl Body {
    /// Final range guard, independent of the client camera or art being resident.
    pub fn within_pickup_range(&self, feet: Vec3) -> bool {
        self.visual.distance_squared(feet) <= 20. * 20.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ground::Shape;
    use glam::Quat;

    fn body(id: ItemId, z: f32) -> Body {
        Shape {
            half: Vec3::splat(0.5),
            orientation: Quat::IDENTITY,
            center: Vec3::ZERO,
            pivot: Vec3::ZERO,
            height: 0.,
        }
        .at(id, Vec3::Z * z, 0.)
    }

    #[test]
    fn headless_query_checks_obstructions_ties_and_release() {
        let a = body(42, 3.);
        let b = body(7, 3.);
        let ray = InteractionRay {
            eye: Vec3::ZERO,
            direction: Vec3::Z * 5.,
            third_person: false,
        };
        for order in [[a, b], [b, a]] {
            assert_eq!(ray.item(&order, Some(2.5), |_, p| p.z == 2.5), Some(7));
            assert_eq!(ray.item(&order, Some(2.49), |_, _| true), None);
            assert_eq!(ray.item(&order, None, |_, _| false), None);
        }
        assert!(a.within_pickup_range(Vec3::Z * 23.));
        assert!(!a.within_pickup_range(Vec3::Z * 23.01));
        assert!(!a.within_pickup_range(Vec3::NAN));
        assert!(
            InteractionRay {
                direction: Vec3::ZERO,
                ..ray
            }
            .item(&[a], None, |_, _| true)
            .is_none()
        );
    }

    #[test]
    fn distance_depends_only_on_simulated_perspective() {
        for (third_person, limit) in [(false, 4.), (true, 6.)] {
            let ray = InteractionRay {
                eye: Vec3::ZERO,
                direction: Vec3::Z,
                third_person,
            };
            assert_eq!(
                ray.item(&[body(1, limit + 0.5)], None, |_, _| true),
                Some(1)
            );
            assert_eq!(ray.item(&[body(1, limit + 0.501)], None, |_, _| true), None);
        }
    }
}
