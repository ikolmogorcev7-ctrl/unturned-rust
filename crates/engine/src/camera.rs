//! Occlusion and the geometric centre of an on-foot view.
//! PlayerLook.cs (SDK c8f74c43), on-foot perspective and sphere casts.
//! Only the renderer smooths changes in stance, shoulder and boom length.
use crate::{
    Aabb, PLAYER_EYE_HEIGHT, PlayerStance, collision::StaticTriangleScene, ground::sphere_distance,
    terrain::HeightField,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shoulder {
    Left,
    #[default]
    Right,
}

impl Shoulder {
    pub fn side(self) -> f32 {
        match self {
            Self::Left => -1.,
            Self::Right => 1.,
        }
    }
}

pub const BOOM_LENGTH: f32 = 2.;
const MIN_PIVOT: f32 = 0.395;

pub fn pivot_height(stance: PlayerStance) -> f32 {
    stance
        .eye_height()
        .clamp(MIN_PIVOT, stance.source_height() - MIN_PIVOT)
}

/// The camera looks along one axis and sits on another. Share both
/// vectors with presentation so the shoulder yaw never affects walking.
pub struct Boom {
    pub look: Vec3,
    pub direction: Vec3,
}

impl Boom {
    pub fn new(yaw: f32, pitch: f32, side: f32) -> Self {
        let yaw = yaw - side * 5_f32.to_radians();
        let look = Vec3::new(
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        );
        let right = Vec3::new(yaw.cos(), 0., yaw.sin());
        let up = right.cross(look);
        let direction = (-1.5 * look + 0.25 * up + side * right).normalize();
        Self { look, direction }
    }
}

pub const EYE_CONTACT_MARGIN: f64 = 0.0001;
pub const EYE_SWEEP_RADIUS: f64 = 0.25;
const EYE_SWEEP_START: f64 = 0.1;
const EYE_SWEEP_LENGTH: f64 = 1.4;

pub fn valid_eye_height(height: f32) -> Option<f32> {
    (height.is_finite() && height >= 0.0).then_some(height)
}

/// Prevents the smoothed first-person eye from passing through a low ceiling
/// immediately after the body shrinks. U3 SDK PlayerLook.cs:1776-1792 sweeps a
/// radius .25 sphere upward from feet+.1 by 1.4m, ignoring initial overlaps.
/// Here a swept .25 AABB conservatively approximates that sphere on the native
/// blocking geometry; separate SDK camera layer masks are not yet imported.
/// Triangle winding does not affect the native two-sided sweep. The result is
/// (world eye position, whether a ceiling constrained the requested height).
pub fn eye_position(
    feet: Vec3,
    height: f32,
    obstacles: &(impl crate::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
) -> (Vec3, bool) {
    #[cfg(test)]
    CAMERA_CHECKS.set(CAMERA_CHECKS.get() + 1);
    let height = valid_eye_height(height).unwrap_or(PLAYER_EYE_HEIGHT);
    let origin = [
        f64::from(feet.x),
        f64::from(feet.y) + EYE_SWEEP_START,
        f64::from(feet.z),
    ];
    let mut first = triangles.and_then(|scene| {
        scene
            .sweep_box(origin, [EYE_SWEEP_RADIUS; 3], [0.0, EYE_SWEEP_LENGTH, 0.0])
            .map(|hit| hit.fraction)
    });
    for (_, obstacle) in
        obstacles
            .view()
            .sweep(origin, [EYE_SWEEP_RADIUS; 3], [0., EYE_SWEEP_LENGTH, 0.])
    {
        if let Some(fraction) = upward_box_contact(origin, obstacle) {
            first = Some(first.map_or(fraction, |previous| previous.min(fraction)));
        }
    }
    let capped = first.map_or(height, |fraction| {
        // The swept box center at contact already equals surfaceY - radius
        // on a flat ceiling. Subtracting the radius again would lower the eye
        // by an extra .25m. A tiny native contact margin avoids f32 overlap.
        let cap = EYE_SWEEP_START + fraction * EYE_SWEEP_LENGTH - EYE_CONTACT_MARGIN;
        height.min(cap.max(0.0) as f32)
    });
    (feet + Vec3::Y * capped, capped < height)
}

/// Upward sweep against a Minkowski-expanded obstacle. Initial overlap is
/// ignored, just like SphereCast: the initial cast volume intersects the floor
/// below the feet and must still be able to discover a ceiling above it.
fn upward_box_contact(origin: [f64; 3], obstacle: &Aabb) -> Option<f64> {
    if obstacle
        .min
        .iter()
        .zip(&obstacle.max)
        .any(|(&min, &max)| !min.is_finite() || !max.is_finite() || min >= max)
    {
        return None;
    }
    let min: [f64; 3] = obstacle
        .min
        .map(|value| f64::from(value) - EYE_SWEEP_RADIUS);
    let max: [f64; 3] = obstacle
        .max
        .map(|value| f64::from(value) + EYE_SWEEP_RADIUS);
    if [0, 2]
        .into_iter()
        .any(|axis| origin[axis] < min[axis] || origin[axis] > max[axis])
    {
        return None;
    }
    let entry = (min[1] - origin[1]) / EYE_SWEEP_LENGTH;
    let exit = (max[1] - origin[1]) / EYE_SWEEP_LENGTH;
    ((0.0..=1.0).contains(&entry) && exit > 0.0).then_some(entry)
}

// Keep the f32 radius exact when the simulation puts an eye one radius above a floor.
const RADIUS: f64 = 0.39_f32 as f64;
const MARGIN: f64 = 0.002;

pub fn safe_distance(
    origin: Vec3,
    direction: Vec3,
    length: f32,
    obstacles: &(impl crate::BoxSource + ?Sized),
    triangles: Option<&StaticTriangleScene>,
    terrain: Option<&HeightField>,
) -> f32 {
    let free = sphere_distance(
        origin, direction, length, obstacles, triangles, terrain, RADIUS,
    );
    // Player::step uses a flat floor only in the absence of a heightfield.
    // The demo floor has no AABB. A terrain scene may extend below zero.
    if terrain.is_none() && direction.y < 0. {
        let hit = (f64::from(origin.y) - RADIUS) / -f64::from(direction.y);
        if hit <= f64::from(length) {
            return free.min((hit - MARGIN).max(0.) as f32);
        }
    }
    free
}

/// PlayerAnimator.cs:1068–1142 and PlayerLook.cs:738–748.
/// Return the applied roll (zero if blocked), centre and local up vector.
/// The renderer supplies an eased roll. The tick uses the held side only.
pub const LEAN_RADIANS: f32 = 20_f32.to_radians();

pub fn lean(
    roll: f32,
    eye: Vec3,
    feet_y: f32,
    right: Vec3,
    world: crate::ground::DropWorld<'_>,
) -> (f32, Vec3, Vec3) {
    if roll == 0. {
        return (0., eye, Vec3::Y);
    }
    let side = -roll.signum() * right;
    let height = eye.y - feet_y;
    let (sin, cos) = roll.sin_cos();
    let up = Vec3::Y * cos - right * sin;
    let offset = (up - Vec3::Y) * height;
    let radius = crate::PLAYER_HALF_WIDTH;
    let reach = 1.2 - radius;
    // A prone eye can be lower than the standing clearance radius.
    let sweep = |dir, len, r| {
        sphere_distance(
            eye,
            dir,
            len,
            world.boxes,
            world.triangles,
            world.terrain,
            r,
        )
    };
    let length = offset.length();
    if height <= 0.
        || sweep(side, reach, f64::from(radius.min(height))) < reach
        || (length > 0. && sweep(offset / length, length, EYE_SWEEP_RADIUS) < length)
    {
        return (0., eye, Vec3::Y);
    }
    (roll, eye + offset, up)
}

/// Two distinct rays in the SDK. Pickup uses the centre of the selected
/// camera. Refill and ladder approach use the player's personal aim.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub view: crate::ground::InteractionRay,
    pub personal: crate::ground::InteractionRay,
}

impl Sight {
    pub(crate) fn from_eyes(player: &crate::Player, direction: Vec3, third_person: bool) -> Self {
        let view = crate::ground::InteractionRay::from_player(player, direction, third_person);
        Self {
            view,
            personal: crate::ground::InteractionRay {
                third_person: false,
                ..view
            },
        }
    }
}

/// PlayerLook.cs:730–748 and 1776–1792. The ceiling caps only the
/// camera. Both rays use the tilt allowed by the local obstructions.
pub(crate) fn first_person(
    player: &crate::Player,
    direction: Vec3,
    right: Vec3,
    held: Option<Shoulder>,
    world: crate::ground::DropWorld<'_>,
) -> Sight {
    let feet = Vec3::from_array(player.position);
    let (eye, _) = eye_position(feet, player.eye_height(), world.boxes, world.triangles);
    let roll = held.map_or(0., |s| -s.side() * LEAN_RADIANS);
    let (_, eye, up) = lean(roll, eye, feet.y, right, world);
    let direction = direction + (up - Vec3::Y) * direction.y;
    let view = crate::ground::InteractionRay {
        eye,
        direction,
        third_person: false,
    };
    let personal = crate::ground::InteractionRay {
        eye: feet + up * player.eye_height(),
        ..view
    };
    Sight { view, personal }
}

#[cfg(test)]
thread_local! { static CAMERA_CHECKS: std::cell::Cell<u64> = const {std::cell::Cell::new(0)}; }

#[cfg(test)]
mod tests;
