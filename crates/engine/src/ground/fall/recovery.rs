//! A supported spawn can slide off an island. Return it only when no
//! lower landing is possible, without inserting a second instance.
use super::{DropWorld, Fall, Mat3, Shape, Vec3};
use crate::terrain::HeightField;

#[derive(Clone, Copy)]
pub(in crate::ground) struct Floor<'a> {
    world: DropWorld<'a>,
    terrain: &'a HeightField,
    lowest: f32,
    spawn: Option<Vec3>,
}

impl<'a> DropWorld<'a> {
    pub(in crate::ground) fn recovery_floor(self, spawn: Option<Vec3>) -> Option<Floor<'a>> {
        let terrain = self.terrain?;
        let mut lowest = terrain.minimum_height().min(self.boxes.view().minimum_y());
        if let Some(bounds) = self.triangles.and_then(|scene| scene.bounds()) {
            lowest = lowest.min(bounds.min[1]);
        }
        Some(Floor {
            world: self,
            terrain,
            lowest,
            spawn,
        })
    }
}

impl Floor<'_> {
    pub(in crate::ground) fn return_if_lost(
        self,
        id: crate::inventory::ItemId,
        fall: &mut Fall,
        shape: Shape,
    ) -> bool {
        if fall.center.y >= self.lowest || fall.center.y + fall.extent_y(shape) >= self.lowest {
            return false;
        }
        let (lo, hi) = self.terrain.bounds();
        let frame = Mat3::from_quat(fall.turn * shape.orientation);
        let extent = frame.abs() * shape.half;
        let margin = extent.x.max(extent.z).max(0.1) + 0.01;
        // Move only towards the original point on the field. Try a short,
        // bounded set of insets to clear walls on the border. No player's
        // position or draw frequency participates in the choice.
        let rim = [margin, margin + 0.5, margin + 1., margin + 2., margin + 4.]
            .into_iter()
            .map(|inset| self.surface(fall.anchor, extent, (lo, hi), inset));
        // A wide wall can block the whole search strip, leaving only
        // a pocket behind it. Try the authored start on the same terms.
        for point in rim.chain(self.spawn) {
            let center = point + Vec3::Y * (extent.y + 0.01);
            let mut probe = *fall;
            probe.restart_at(shape, point, center);
            // The object can fit in a gap narrower than the player. A
            // candidate also needs room for a standing player on this
            // side and a clear, in-range pickup ray from that position.
            let player = crate::Player::spawn_on_terrain(point.into(), self.terrain);
            let eyes = crate::ground::InteractionRay::eyes(&player);
            if player.valid_in_scene(self.world)
                && probe
                    .body(id, shape)
                    .nearby(eyes, |a, b| self.world.visible(a, b))
                && !probe.enclosed(shape, self.world)
                && self
                    .world
                    .contacts_with_floor(probe.center, frame, shape.half, false)
                    .all()
                    .is_empty()
            {
                *fall = probe;
                return true;
            }
        }
        // Even the spawn can be too small for a large item. Preserve
        // the instance above the local column and let it settle. This
        // last resort promises support, not a walkable path.
        let mut point = self.surface(fall.anchor, extent, (lo, hi), margin);
        let min = point - extent.with_y(0.);
        let max = (point + extent).with_y(crate::POSITION_LIMITS[1]);
        for (_, b) in self
            .world
            .boxes
            .view()
            .query(min.as_dvec3().to_array(), max.as_dvec3().to_array())
        {
            point.y = point.y.max(b.max[1]);
        }
        if let Some(scene) = self.world.triangles {
            scene.visit_bounds(min.to_array(), max.to_array(), |tri| {
                for p in tri {
                    point.y = point.y.max(p[1]);
                }
            });
        }
        fall.restart_at(shape, point, point + Vec3::Y * (extent.y + 0.01));
        true
    }

    fn surface(
        self,
        anchor: Vec3,
        extent: Vec3,
        (lo, hi): ([f32; 2], [f32; 2]),
        inset: f32,
    ) -> Vec3 {
        let clamp = |i: usize, x: f32| {
            let margin = inset.min((hi[i] - lo[i]) * 0.25);
            x.clamp(lo[i] + margin, hi[i] - margin)
        };
        let x = clamp(0, anchor.x);
        let z = clamp(1, anchor.z);
        let min = [(x - extent.x).max(lo[0]), (z - extent.z).max(lo[1])];
        let max = [(x + extent.x).min(hi[0]), (z + extent.z).min(hi[1])];
        let height = self
            .terrain
            .max_height_in_rect(min, max)
            .or_else(|| self.terrain.height_at(x, z))
            .unwrap_or(self.terrain.minimum_height());
        Vec3::new(x, height, z)
    }
}

impl Fall {
    fn restart_at(&mut self, shape: Shape, anchor: Vec3, center: Vec3) {
        self.anchor = anchor;
        self.center = center;
        self.velocity = Vec3::ZERO;
        self.spin = Vec3::ZERO;
        self.quiet = 0;
        self.constrain_horizontal(shape, true);
    }
}
