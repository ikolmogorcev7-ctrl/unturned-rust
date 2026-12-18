//! World prompts share placement and presentation independently of the action.
//! Only the camera projection changes between focus samples.
use crate::camera::third::View;
use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Label {
    pub id: &'static str,
    pub text: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hint {
    pub label: Label,
    pub item: Option<native_engine::inventory::Item>,
    pub center_px: [f32; 2],
}

/// World-space span of a target. Its model pivot can be anywhere.
pub(super) struct Target {
    center: Vec3,
    half_height: f32,
}

impl Target {
    pub fn from_box(center: [f32; 3], axes: [[f32; 3]; 3], half_extents: [f32; 3]) -> Self {
        let half_height = axes
            .into_iter()
            .zip(half_extents)
            .map(|(axis, radius)| axis[1].abs() * radius)
            .sum();
        Self {
            center: Vec3::from_array(center),
            half_height,
        }
    }

    /// Probe the middle of the selected face, in the part reached by the ray.
    /// The hit selects a floor interval, never the horizontal or vertical pivot.
    /// The caller queries only the surroundings, excluding the target itself.
    pub fn exposed_center(
        &self,
        point: Vec3,
        normal: Vec3,
        free: impl Fn(Vec3, Vec3, f32) -> f32,
    ) -> Vec3 {
        let face = self.center + normal * (point - self.center).dot(normal);
        let offset = (point.y - self.center.y).clamp(-self.half_height, self.half_height);
        let origin = face.with_y(self.center.y + offset);
        let down = free(origin, -Vec3::Y, self.half_height + offset);
        let up = free(origin, Vec3::Y, self.half_height - offset);
        if up + down <= 0. {
            return self.center;
        }
        self.center.with_y(origin.y + (up - down) * 0.5)
    }
}

impl Hint {
    pub fn project(label: Label, center: Vec3, camera: View, size: [u32; 2]) -> Option<Self> {
        let vp =
            crate::renderer::validate_player_camera(camera.eye, camera.target, camera.up, size)
                .ok()?;
        let clip = vp * center.extend(1.);
        if !clip.is_finite() || clip.w <= 0. || clip.z < 0. || clip.z > clip.w {
            return None;
        }
        let [w, h] = size.map(|n| n as f32);
        let center_px = [
            (1. + clip.x / clip.w) * w * 0.5,
            (1. - clip.y / clip.w) * h * 0.5,
        ];
        Some(Self {
            label,
            center_px,
            item: None,
        })
    }
}
