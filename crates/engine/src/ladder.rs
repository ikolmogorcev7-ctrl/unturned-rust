//! Vertical ladder geometry and movement baselines derived from U3 SDK
//! c8f74c43e229e0510f246b17c0650c050ae0d203. Sources under
//! Assets/Runtime/Assembly-CSharp/Unturned/:
//! Player/PlayerStance.cs:576-631 (automatic attach/detach),
//! Player/PlayerMovement.cs:305-307,1106-1132 (climb speed and exit impulse),
//! Player/PlayerLook.cs:79-80,654-657 (climbing pitch limits).
//! See repository LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! These volumes describe Ladder-layer colliders, which are interaction targets
//! rather than blocking solids (Utils/RayMasks.cs). Detection uses the feet+.5m
//! yaw ray, not overlap with the standing box. The Player integration must check
//! occlusion, a swept attachment path and destination clearance before attaching.
//! That integration's standing-box checks are not a claim of Unity capsule parity.

use std::{error::Error, fmt};

pub const ATTACH_RAY_HEIGHT: f32 = 0.5;
pub const ATTACH_DISTANCE: f32 = 0.75;
pub const ATTACH_STANDOFF: f32 = 0.5;
pub const CLIMB_SPEED: f32 = 4.5 * 0.5;
pub const EXIT_FORWARD_BOOST: f32 = 0.5;
const BOOST_INPUT: f32 = 0.1;
pub(crate) const BOOST_SPEED: f32 = BOOST_INPUT * CLIMB_SPEED;
pub const MAX_LADDERS: usize = 10_000;
/// Native pitch is positive upward, unlike SDK's 90-degree horizontal angle.
pub const MIN_CLIMB_PITCH: f32 = -10.0 * std::f32::consts::PI / 180.0;
pub const MAX_CLIMB_PITCH: f32 = 45.0 * std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug)]
pub struct LadderInput {
    /// Horizontal body yaw direction; camera pitch must not change detection.
    pub view_forward: [f32; 2],
    /// Local W/S input in [-1,1]. Strafe/sprint/jump do not change climb speed.
    pub forward: f32,
}
impl Default for LadderInput {
    fn default() -> Self {
        Self {
            view_forward: [0.0, -1.0],
            forward: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LadderError(&'static str);
impl fmt::Display for LadderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl Error for LadderError {}

/// Validated oriented box. Axes are local X/Y/Z in world coordinates; local Y
/// is the front/back normal used by SDK, not necessarily world up. Both frame
/// handednesses are allowed because the native scene mirrors SDK's world Z.
#[derive(Clone, Debug)]
pub struct LadderVolume {
    /// Collider Transform origin, deliberately separate from BoxCollider center.
    anchor: [f32; 3],
    center: [f32; 3],
    half_extents: [f32; 3],
    axes: [[f32; 3]; 3],
}

impl LadderVolume {
    pub fn new(
        anchor: [f32; 3],
        center: [f32; 3],
        half_extents: [f32; 3],
        axes: [[f32; 3]; 3],
    ) -> Result<Self, LadderError> {
        if anchor
            .iter()
            .chain(&center)
            .any(|v| !v.is_finite() || v.abs() > 8192.0)
            || half_extents
                .iter()
                .any(|v| !v.is_finite() || !(0.0001..=1024.0).contains(v))
            || axes.iter().flatten().any(|v| !v.is_finite())
        {
            return Err(LadderError("Invalid ladder coordinates or extents"));
        }
        for i in 0..3 {
            for j in i..3 {
                let expected = if i == j { 1.0 } else { 0.0 };
                if (dot(axes[i].map(f64::from), axes[j].map(f64::from)) - expected).abs() > 0.0001 {
                    return Err(LadderError(
                        "Ladder axes must be orthonormal; shear is unsupported",
                    ));
                }
            }
        }
        // The interact-to-climb SDK path rejects a slanted front/back plane.
        // This initial implementation explicitly covers vertical ladders only.
        if axes[1][1].abs() > 0.1 {
            return Err(LadderError(
                "Slanted ladders are not supported by this vertical ladder slice",
            ));
        }
        for (axis, coordinate) in center.iter().enumerate() {
            let radius = (0..3)
                .map(|local| f64::from(axes[local][axis]).abs() * f64::from(half_extents[local]))
                .sum::<f64>();
            if f64::from(*coordinate).abs() + radius > 8192.0 {
                return Err(LadderError("Ladder extent exceeds native scene bounds"));
            }
        }
        Ok(Self {
            anchor,
            center,
            half_extents,
            axes,
        })
    }

    pub fn is_climb_face(&self, normal: [f32; 3]) -> bool {
        dot(normal.map(f64::from), self.axes[1].map(f64::from)).abs() > 0.9
    }

    pub fn anchor(&self) -> [f32; 3] {
        self.anchor
    }
    pub fn center(&self) -> [f32; 3] {
        self.center
    }
    pub fn half_extents(&self) -> [f32; 3] {
        self.half_extents
    }
    pub fn axes(&self) -> [[f32; 3]; 3] {
        self.axes
    }

    /// Sphere contact along a segment ending at a face. In the box frame a
    /// sphere is still a sphere. Use the rounded sweep even at a thin edge.
    pub fn sphere_contact(&self, from: [f32; 3], to: [f32; 3], radius: f64) -> Option<f32> {
        use crate::{Aabb, Capsule, collision::sweep_capsule_aabb};
        let axes = self.axes.map(|a| a.map(f64::from));
        let offset = std::array::from_fn(|i| f64::from(from[i]) - f64::from(self.center[i]));
        let delta = std::array::from_fn(|i| f64::from(to[i]) - f64::from(from[i]));
        let length = dot(delta, delta).sqrt();
        if !length.is_finite() || length <= 0. {
            return None;
        }
        let mut feet = axes.map(|axis| dot(axis, offset));
        feet[1] -= radius;
        let sphere = Capsule::new(feet, 2. * radius, radius).ok()?;
        let bounds = Aabb {
            min: self.half_extents.map(|v| -v),
            max: self.half_extents,
        };
        if sphere.overlaps_aabb(&bounds) {
            return None;
        }
        let hit = sweep_capsule_aabb(&sphere, &bounds, axes.map(|axis| dot(axis, delta)))?;
        Some((hit.fraction * length) as f32)
    }

    pub(crate) fn attach_position(&self, normal: [f32; 3], feet_y: f32) -> [f32; 3] {
        [
            self.anchor[0] + normal[0] * ATTACH_STANDOFF,
            feet_y,
            self.anchor[2] + normal[2] * ATTACH_STANDOFF,
        ]
    }

    /// The previous horizontal ray must have reached this face before one
    /// vertical step. Only a first attachment may also snap to the anchor.
    /// This is a conservative bound, not a reconstruction of past input.
    pub(crate) fn reachable_on_last_step(
        &self,
        foot: [f32; 3],
        normal: [f32; 3],
        at_anchor: bool,
        travel: f32,
    ) -> bool {
        let axes = self.axes.map(|a| a.map(f64::from));
        let half = self.half_extents.map(f64::from);
        let side = if normal == self.axes[1] { 1. } else { -1. };
        let mut origin: [f64; 3] =
            std::array::from_fn(|i| f64::from(foot[i]) - f64::from(self.center[i]));
        origin[1] += f64::from(ATTACH_RAY_HEIGHT);
        // Positions are stored as f32. Allow rounding near the world edge.
        let dy = f64::from(travel) + 0.001;
        if at_anchor {
            // The authored transform can lie outside its trigger. The
            // horizontal snap never changes the ray height. Use the same
            // local basis as raycast, even for slightly rounded axes.
            let up = glam::DMat3::from_cols_array_2d(&axes).inverse().y_axis;
            let radius = half[0] * up.x.abs() + half[2] * up.z.abs();
            return (origin[1] - side * half[1] * up.y).abs() <= radius + dy;
        }
        // On consecutive ladder volumes the feet retain XZ. In local
        // coordinates project all possible incoming rays onto each slab.
        axes.iter().enumerate().all(|(i, &a)| {
            let value = dot(origin, a);
            let reach = f64::from(ATTACH_DISTANCE) * a[0].hypot(a[2]) + dy * a[1].abs() + 0.001;
            if i == 1 {
                (value - side * half[1]).abs() <= reach
            } else {
                value.abs() <= half[i] + reach
            }
        })
    }

    fn raycast(&self, origin: [f64; 3], direction: [f64; 3], range: f64) -> Option<FaceHit> {
        let relative = std::array::from_fn(|i| origin[i] - f64::from(self.center[i]));
        let local_origin = self.axes.map(|axis| dot(relative, axis.map(f64::from)));
        let local_direction = self.axes.map(|axis| dot(direction, axis.map(f64::from)));
        let half = self.half_extents.map(f64::from);
        // Like Physics.Raycast, an origin inside this collider does not hit it.
        if (0..3).all(|axis| local_origin[axis].abs() <= half[axis]) {
            return None;
        }
        let mut enter = f64::NEG_INFINITY;
        let mut exit = f64::INFINITY;
        let mut normal_axis = 0;
        let mut normal_sign = 0.0;
        for axis in 0..3 {
            if local_direction[axis].abs() < 1e-12 {
                if local_origin[axis].abs() > half[axis] {
                    return None;
                }
                continue;
            }
            let mut first = (-half[axis] - local_origin[axis]) / local_direction[axis];
            let mut last = (half[axis] - local_origin[axis]) / local_direction[axis];
            let sign = if first <= last { -1.0 } else { 1.0 };
            if first > last {
                std::mem::swap(&mut first, &mut last);
            }
            if first > enter {
                enter = first;
                normal_axis = axis;
                normal_sign = sign;
            }
            exit = exit.min(last);
            if enter > exit {
                return None;
            }
        }
        if !(0.0..=range).contains(&enter) {
            return None;
        }
        let point = std::array::from_fn(|axis| origin[axis] + direction[axis] * enter);
        let normal = self.axes[normal_axis].map(|v| f64::from(v) * normal_sign);
        Some(FaceHit {
            distance: enter,
            point,
            normal,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct FaceHit {
    distance: f64,
    point: [f64; 3],
    normal: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LadderHit {
    /// Stable index within the current immutable scene's ladder slice.
    pub ladder_index: usize,
    pub distance: f32,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    /// SDK places XZ relative to collider Transform origin, not its box center.
    pub attach_position: [f32; 3],
}

/// Nearest ladder-layer hit of the SDK feet+.5m, .75m horizontal yaw ray.
/// Side/edge hits reject attachment even if another front face lies farther on
/// the same ray. Invalid input or an over-budget slice cannot attach.
/// A separate blocking-scene check must reject a nearer non-ladder obstruction.
pub fn detect_ladder(
    ladders: &[LadderVolume],
    foot: [f32; 3],
    facing: [f32; 2],
) -> Option<LadderHit> {
    if ladders.len() > MAX_LADDERS || foot.iter().any(|v| !v.is_finite() || v.abs() > 8192.0) {
        return None;
    }
    let facing = normalized_facing(facing)?;
    let origin = [
        f64::from(foot[0]),
        f64::from(foot[1]) + f64::from(ATTACH_RAY_HEIGHT),
        f64::from(foot[2]),
    ];
    let direction = [f64::from(facing[0]), 0.0, f64::from(facing[1])];
    nearest_face(ladders, origin, direction, f64::from(ATTACH_DISTANCE))
        .filter(|hit| ladders[hit.ladder_index].is_climb_face(hit.normal))
}

/// First face under a pointing ray, including non-climbable edges. The camera and the player's
/// reach use different origins and ranges. Occlusion is tested by the caller.
pub fn target_ladder(
    ladders: &[LadderVolume],
    origin: [f32; 3],
    direction: [f32; 3],
    range: f32,
) -> Option<LadderHit> {
    if ladders.len() > MAX_LADDERS
        || origin.iter().any(|v| !v.is_finite() || v.abs() > 8192.)
        || !range.is_finite()
        || range <= 0.
    {
        return None;
    }
    let dir = direction.map(f64::from);
    let len = dot(dir, dir).sqrt();
    if !len.is_finite() || len <= f64::from(f32::EPSILON) {
        return None;
    }
    nearest_face(
        ladders,
        origin.map(f64::from),
        dir.map(|x| x / len),
        f64::from(range),
    )
}

fn nearest_face(
    ladders: &[LadderVolume],
    origin: [f64; 3],
    direction: [f64; 3],
    range: f64,
) -> Option<LadderHit> {
    let mut nearest: Option<(usize, FaceHit)> = None;
    for (index, ladder) in ladders.iter().enumerate() {
        if let Some(hit) = ladder.raycast(origin, direction, range)
            && nearest.is_none_or(|(_, old)| hit.distance < old.distance)
        {
            nearest = Some((index, hit));
        }
    }
    let (index, hit) = nearest?;
    let ladder = &ladders[index];
    let normal = hit.normal.map(|v| v as f32);
    Some(LadderHit {
        ladder_index: index,
        distance: hit.distance as f32,
        point: hit.point.map(|v| v as f32),
        normal,
        attach_position: ladder
            .attach_position(normal, (hit.point[1] - f64::from(ATTACH_RAY_HEIGHT)) as f32),
    })
}

/// Baseline only: SDK exercise/equipment/plugin speed multipliers are not yet
/// reproduced. The standing-climb branch ignores jump and horizontal strafe.
pub fn climb_velocity(forward: f32) -> [f32; 3] {
    let forward = if forward.is_finite() {
        forward.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    [0.0, forward * CLIMB_SPEED, 0.0]
}

/// Queue while climbing, consume once on returning to ordinary movement.
/// SDK uses a fixed .5m/s forward impulse, not a displacement or a teleport.
pub fn exit_boost(forward: f32, facing: [f32; 2]) -> [f32; 2] {
    if !forward.is_finite() || forward <= BOOST_INPUT {
        return [0.0; 2];
    }
    normalized_facing(facing).map_or([0.0; 2], |direction| {
        direction.map(|v| v * EXIT_FORWARD_BOOST)
    })
}

fn normalized_facing(facing: [f32; 2]) -> Option<[f32; 2]> {
    if facing.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let length = f64::from(facing[0]).hypot(f64::from(facing[1]));
    if length <= f64::from(f32::EPSILON) {
        return None;
    }
    Some(facing.map(|v| (f64::from(v) / length) as f32))
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ladder() -> LadderVolume {
        LadderVolume::new(
            [3.0, 5.0, 0.0],
            [3.0, 8.375, 0.1],
            [0.575, 0.075, 3.375],
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
        )
        .unwrap()
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.00001, "{a} != {b}");
    }

    #[test]
    fn fronts_and_backs_attach_relative_to_transform_anchor_not_box_center() {
        let volumes = [ladder()];
        let front = detect_ladder(&volumes, [3.0, 5.0, 0.65], [0.0, -1.0]).unwrap();
        near(front.distance, 0.475);
        assert_eq!(front.normal, [0.0, 0.0, 1.0]);
        assert_eq!(front.attach_position, [3.0, 5.0, 0.5]);
        near(front.point[2], 0.175);
        let back = detect_ladder(&volumes, [3.0, 5.0, -0.65], [0.0, 1.0]).unwrap();
        near(back.distance, 0.675);
        assert_eq!(back.normal, [-0.0, -0.0, -1.0]);
        assert_eq!(back.attach_position, [3.0, 5.0, -0.5]);
    }

    #[test]
    fn ray_uses_feet_height_and_yaw_not_player_box_or_camera_pitch() {
        let volumes = [ladder()];
        assert!(detect_ladder(&volumes, [3.0, 4.4, 0.6], [0.0, -1.0]).is_none());
        assert!(detect_ladder(&volumes, [3.0, 4.6, 0.6], [0.0, -1.0]).is_some());
        assert!(detect_ladder(&volumes, [3.0, 11.0, 0.6], [0.0, -1.0]).is_some());
        assert!(detect_ladder(&volumes, [3.0, 11.3, 0.6], [0.0, -1.0]).is_none());
        assert!(detect_ladder(&volumes, [3.0, 5.0, 0.926], [0.0, -1.0]).is_none());
        assert!(detect_ladder(&volumes, [3.0, 5.0, 0.6], [0.0, 1.0]).is_none());
        assert!(detect_ladder(&volumes, [3.0, 5.0, 0.1], [0.0, -1.0]).is_none());
        assert!(detect_ladder(&volumes, [3.7, 5.0, 0.1], [-1.0, 0.0]).is_none());
    }

    #[test]
    fn rotated_and_mirrored_map_placements_keep_face_and_anchor_semantics() {
        for angle in [0.0_f32, 90.0, 180.0, 270.0, 37.0] {
            let (s, c) = angle.to_radians().sin_cos();
            let normal = [s, 0.0, c];
            let anchor = [-3000.0, 30.0, 2000.0];
            let center = [anchor[0], 33.375, anchor[2]];
            let volume = LadderVolume::new(
                anchor,
                center,
                [0.575, 0.075, 3.375],
                [[c, 0.0, -s], normal, [0.0, 1.0, 0.0]],
            )
            .unwrap();
            let foot = [anchor[0] + s * 0.6, 30.0, anchor[2] + c * 0.6];
            let hit = detect_ladder(&[volume], foot, [-s, -c]).unwrap();
            assert!((hit.attach_position[0] - (anchor[0] + s * 0.5)).abs() < 0.001);
            assert!((hit.attach_position[2] - (anchor[2] + c * 0.5)).abs() < 0.001);
        }
    }

    #[test]
    fn nearest_hit_is_stable_and_side_cannot_attach_through_to_another_ladder() {
        let first = ladder();
        let mut second = ladder();
        second.center[2] -= 0.1;
        second.anchor[2] -= 0.1;
        let hit = detect_ladder(&[first, second], [3.0, 5.0, 0.65], [0.0, -1.0]).unwrap();
        assert_eq!(hit.ladder_index, 0);
        let side = LadderVolume::new(
            [3.0, 5.0, 0.5],
            [3.0, 8.375, 0.5],
            [0.1, 0.075, 3.375],
            [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        )
        .unwrap();
        assert!(detect_ladder(&[side, ladder()], [3.0, 5.0, 0.65], [0.0, -1.0]).is_none());
    }

    #[test]
    fn malformed_volume_and_query_inputs_cannot_produce_nonfinite_motion() {
        let source = ladder();
        for half in [
            [0.0, 0.1, 1.0],
            [-1.0, 0.1, 1.0],
            [1.0, 0.1, 1025.0],
            [f32::NAN, 0.1, 1.0],
        ] {
            assert!(LadderVolume::new(source.anchor, source.center, half, source.axes).is_err());
        }
        let mut axes = source.axes;
        axes[0][0] = 2.0;
        assert!(
            LadderVolume::new(source.anchor, source.center, source.half_extents, axes).is_err()
        );
        axes = source.axes;
        axes[1] = axes[2];
        assert!(
            LadderVolume::new(source.anchor, source.center, source.half_extents, axes).is_err()
        );
        assert!(
            LadderVolume::new(
                source.anchor,
                [8192.0, 8.0, 0.0],
                source.half_extents,
                source.axes
            )
            .is_err()
        );
        for facing in [[0.0, 0.0], [f32::NAN, 0.0], [1.0, f32::INFINITY]] {
            assert!(
                detect_ladder(std::slice::from_ref(&source), [3.0, 5.0, 0.6], facing).is_none()
            );
            assert_eq!(exit_boost(1.0, facing), [0.0; 2]);
        }
        assert!(detect_ladder(&[source], [f32::NAN, 5.0, 0.6], [0.0, -1.0]).is_none());
        assert_eq!(climb_velocity(f32::NAN), [0.0; 3]);
    }

    #[test]
    fn climb_and_departure_speed_match_sdk_branch_without_sprint_or_jump_boost() {
        assert_eq!(climb_velocity(1.0), [0.0, 2.25, 0.0]);
        assert_eq!(climb_velocity(-1.0), [0.0, -2.25, 0.0]);
        assert_eq!(climb_velocity(0.0), [0.0; 3]);
        assert_eq!(climb_velocity(2.0), climb_velocity(1.0));
        assert_eq!(exit_boost(1.0, [0.0, -1.0]), [0.0, -0.5]);
        assert_eq!(exit_boost(-1.0, [0.0, -1.0]), [0.0; 2]);
        assert_eq!(exit_boost(0.1, [0.0, -1.0]), [0.0; 2]);
        assert_eq!(exit_boost(f32::NAN, [0.0, -1.0]), [0.0; 2]);
    }
}
