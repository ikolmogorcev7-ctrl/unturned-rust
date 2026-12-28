//! Shared clearance budget for the player camera and its projection.
use glam::{Mat4, Vec3};

/// Keep a player's direction relative all the way to the view matrix.
/// Adding a metre to a distant eye and subtracting it again destroys
/// small horizontal components at steep pitch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CameraPose {
    pub eye: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
}

impl CameraPose {
    /// The fixed observer takes a genuine world-space target.
    pub fn observer(eye: Vec3, target: Vec3) -> Self {
        Self {
            eye,
            forward: target - eye,
            up: Vec3::Y,
        }
    }

    pub fn view(self) -> Mat4 {
        Mat4::look_to_rh(self.eye, self.forward.normalize(), self.up)
    }

    pub fn scene(self, extent: [u32; 2]) -> Mat4 {
        Mat4::perspective_rh(
            65_f32.to_radians(),
            extent[0] as f32 / extent[1] as f32,
            0.05,
            300.,
        ) * self.view()
    }
}

pub(crate) use native_engine::camera::{EYE_CONTACT_MARGIN, EYE_SWEEP_RADIUS};
/// Bound the entire near rectangle by the eye sweep's inscribed sphere.
/// Rotating the view cannot change the distance from the eye to a corner.
/// This does not resolve an initial overlap or move the audio listener.
pub(crate) fn player_near(extent: [u32; 2], vertical_degrees: f32) -> Option<f32> {
    if extent.contains(&0) || !(vertical_degrees > 0. && vertical_degrees < 180.) {
        return None;
    }
    let aspect = f64::from(extent[0]) / f64::from(extent[1]);
    let slope = (f64::from(vertical_degrees).to_radians() * 0.5).tan();
    let corner_scale = (1. + slope * slope * (1. + aspect * aspect)).sqrt();
    // Keep the original depth precision whenever clearance permits.
    Some(((EYE_SWEEP_RADIUS - EYE_CONTACT_MARGIN) / corner_scale).min(0.08) as f32)
}
