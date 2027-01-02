//! Manual ladder targeting, swept clearance and attachment in both drivers.
use crate::{
    Capsule, PLAYER_HALF_WIDTH, PLAYER_HEIGHT, Player, PlayerInput,
    collision::StaticTriangleScene,
    ground::sphere_distance,
    ladder::{LadderHit, LadderInput, LadderVolume, target_ladder},
    terrain::HeightField,
};
use glam::Vec3;
pub struct Reach<'a> {
    pub ladders: &'a [LadderVolume],
    pub sight: &'a dyn crate::BoxSource,
    pub boxes: &'a dyn crate::BoxSource,
    pub triangles: &'a StaticTriangleScene,
    pub terrain: &'a HeightField,
}
pub struct Entry {
    pub index: usize,
    pub feet: [f32; 3],
    pub yaw: f32,
}
const RAY_RADIUS: f64 = 0.00001;
use crate::ground::{InteractionRay, REACH, RayTarget};
const RADIUS: f64 = PLAYER_HALF_WIDTH as f64;

impl Reach<'_> {
    fn clear(&self, from: Vec3, to: Vec3, radius: f64) -> bool {
        let path = to - from;
        let Some(dir) = path.try_normalize() else {
            return false;
        };
        sphere_distance(
            from,
            dir,
            path.length(),
            self.boxes,
            Some(self.triangles),
            Some(self.terrain),
            radius,
        ) >= path.length()
    }

    fn sight_world(&self) -> crate::ground::DropWorld<'_> {
        crate::ground::DropWorld {
            boxes: self.sight,
            terrain: Some(self.terrain),
            triangles: Some(self.triangles),
        }
    }

    pub fn target<'a>(
        &self,
        player: &Player,
        view: InteractionRay,
        drops: impl Iterator<Item = &'a crate::ground::Body>,
    ) -> Option<RayTarget> {
        view.target(player, self.ladders, self.sight_world(), drops)
    }

    pub fn hover(&self, player: &Player, view: InteractionRay) -> Option<LadderHit> {
        view.ladder(player, self.ladders, self.sight_world())
    }

    pub fn entry(&self, player: &Player, view: InteractionRay) -> Option<Entry> {
        self.approach(
            player,
            self.hover(player, view)?,
            InteractionRay::eyes(player),
        )
    }

    pub fn approach(&self, player: &Player, focus: LadderHit, eye: Vec3) -> Option<Entry> {
        if !player.stance().can_enter_ladder() {
            return None;
        }
        let point = Vec3::from_array(focus.point);
        let hit = target_ladder(
            self.ladders,
            eye.to_array(),
            (point - eye).to_array(),
            REACH,
        )?;
        if hit.ladder_index != focus.ladder_index
            || !self.ladders[hit.ladder_index].is_climb_face(hit.normal)
        {
            return None;
        }
        let ladder = &self.ladders[hit.ladder_index];
        let contact = ladder.sphere_contact(eye.to_array(), hit.point, RADIUS)?;
        let target = Vec3::from_array(hit.point);
        let swept = eye + (target - eye).try_normalize()? * contact;
        if !self.clear(eye, target, RAY_RADIUS) || !self.clear(eye, swept, RADIUS) {
            return None;
        }

        // Check the whole arrival volume, including the 0.5 m raised start.
        // Leave the usual feet ray to centre the player and enter climb mode.
        let normal = Vec3::from_array(hit.normal);
        let base = Vec3::from_array(ladder.anchor()).with_y(target.y - 1.1) + normal * 0.65;
        let height = PLAYER_HEIGHT + 0.6;
        let feet = base + Vec3::Y * 0.5;
        let clearance = Capsule::new(
            (base + Vec3::Y * 0.01).as_dvec3().to_array(),
            f64::from(height - 0.01),
            RADIUS,
        )
        .ok()?;
        if self.terrain.height_at(base.x, base.z)? > base.y + 0.01
            || clearance
                .sweep_candidates(self.boxes, [0.; 3])
                .any(|(_, b)| clearance.overlaps_aabb(b))
            || self.triangles.first_overlap_capsule(&clearance).is_some()
            || !self.clear(target, base + Vec3::Y * (0.5 * height), RAY_RADIUS)
        {
            return None;
        }
        let yaw = (-normal.x).atan2(normal.z);
        let attach =
            crate::ladder::detect_ladder(self.ladders, feet.to_array(), [yaw.sin(), -yaw.cos()])?;
        (attach.ladder_index == hit.ladder_index).then_some(Entry {
            index: hit.ladder_index,
            feet: feet.to_array(),
            yaw,
        })
    }

    pub fn activate<'a, I: Iterator<Item = &'a crate::ground::Body>>(
        &self,
        player: &mut Player,
        controls: super::AimInput<'_>,
        index: usize,
        candidates: impl FnOnce(Vec3) -> I,
    ) -> Option<f32> {
        // Derive both eyes from this player, then sample the current scene.
        let sight = controls.sight(player);
        let forward = controls.forward();
        let drops = candidates(sight.view.eye);
        let RayTarget::Ladder(hit) = self.target(player, sight.view, drops)? else {
            return None;
        };
        if hit.ladder_index != index {
            return None;
        }
        let entry = self.approach(player, hit, sight.personal.eye)?;
        if entry.index != index {
            return None;
        }
        let mut candidate = player.clone();
        candidate.position = entry.feet;
        let facing = [entry.yaw.sin(), -entry.yaw.cos()];
        candidate.step_on_scene_with_ladders(
            PlayerInput {
                wish_direction: facing.map(|v| v * forward),
                ..Default::default()
            },
            LadderInput {
                view_forward: facing,
                forward,
            },
            self.boxes,
            self.terrain,
            self.triangles,
            self.ladders,
        );
        // No partial teleport or turn on a failed automatic attachment.
        if candidate.climbing_ladder_index() != Some(entry.index) {
            return None;
        }
        *player = candidate;
        Some(entry.yaw)
    }
}
