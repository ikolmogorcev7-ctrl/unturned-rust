//! Inventory Inspect projection in native model space (Unity Z reflected).
//! The caller owns stance, smoothing, animation time and UI occlusion.

use glam::{DMat3, Mat3, Mat4, Vec2, Vec3, Vec4};
use std::f32::consts::{SQRT_2, TAU};

// Inspect.prefab: vertical FOV 45 degrees. PlayerLook positions the camera
// relative to the character anchor, independently of the gameplay camera.
pub const NEAR: f32 = 0.01;
pub const FAR: f32 = 16.0;
const RADIUS: f32 = 3.5;
const FOCAL: f32 = 1.0 + SQRT_2; // cot(45 degrees / 2)
const DEPTH_RANGE: f64 = 1.0 - NEAR as f64 / FAR as f64;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    center: Vec2,
    side: f32,
    anchor: Vec3,
    rotation: Mat3,
}

#[derive(Clone, Copy, Debug)]
pub struct Projected {
    /// Continuous top-left pixel coordinates. Do not add a half-pixel offset.
    pub pixel: Vec2,
    /// Perspective depth in [0, 1], smaller is closer.
    pub depth: f32,
    /// Axial distance in metres, also clip W. Not the distance along a ray.
    pub view_z: f32,
}

impl Camera {
    /// Rect is [left, top, width, height] in physical pixels. At zero turns
    /// the eye is on the -Z side, at +1/4 on +X. Height is already smoothed.
    pub fn new(
        rect: [f32; 4],
        yaw_turns: f32,
        height_m: f32,
        supports_depth: bool,
    ) -> Option<Self> {
        let [x, y, w, h] = rect;
        if !rect.into_iter().all(f32::is_finite)
            || w <= 0.0
            || h <= 0.0
            || !yaw_turns.is_finite()
            || !height_m.is_finite()
        {
            return None;
        }
        let center = Vec2::new(x, y) + 0.5 * Vec2::new(w, h);
        let side = h.min(if supports_depth { 2.0 * w } else { w });
        let half = Vec2::splat(0.5 * side);
        if !(center - half).is_finite()
            || !(center + half).is_finite()
            || !(center - half).cmplt(center + half).all()
        {
            return None;
        }
        let rotation = Mat3::from_rotation_x(-20_f32.to_radians())
            * Mat3::from_rotation_y((yaw_turns % 1.0) * TAU);
        let camera = Self {
            center,
            side,
            anchor: Vec3::Y * height_m,
            rotation,
        };
        camera.vulkan_matrix().is_finite().then_some(camera)
    }

    /// The fitted square [left, top, width, height] before window clipping.
    /// SupportsDepth allows the image to extend beyond the panel on both sides.
    pub fn square(&self) -> [f32; 4] {
        let origin = self.center - Vec2::splat(0.5 * self.side);
        [origin.x, origin.y, self.side, self.side]
    }

    /// Raw Vulkan clip coordinates for a positive-height viewport at square().
    /// Use the entire square, even if the scissor clips a portion of it.
    /// Very close to FAR, f32 clip Z may round to W on either side of the
    /// plane. Use project() for point visibility, not rounded depth.
    pub fn vulkan_matrix(&self) -> Mat4 {
        let view = Mat4::from_mat3_translation(
            self.rotation,
            RADIUS * Vec3::Z - self.rotation * self.anchor,
        );
        let scale = (1.0 / DEPTH_RANGE) as f32;
        let clip = Mat4::from_cols(
            -FOCAL * Vec4::X,
            -FOCAL * Vec4::Y,
            Vec4::new(0.0, 0.0, scale, 1.0),
            -NEAR * scale * Vec4::Z,
        );
        clip * view
    }

    /// Use this matrix instead when build.rs compiles WGSL with Naga's
    /// ADJUST_COORDINATE_SPACE. The writer negates clip Y once.
    pub fn wgsl_matrix(&self) -> Mat4 {
        Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0)) * self.vulkan_matrix()
    }

    /// Point visibility in the closed frustum. Submit crossing triangles
    /// with the homogeneous matrix so clipping can generate new vertices.
    pub fn project(&self, point: Vec3) -> Option<Projected> {
        let p = self.rotation * (point - self.anchor);
        // Compare before adding the radius: (NEAR - RADIUS) + RADIUS
        // rounds just below NEAR in f32.
        if !p.is_finite() || !(NEAR - RADIUS..=FAR - RADIUS).contains(&p.z) {
            return None;
        }
        let view_z = (p.z + RADIUS).max(NEAR);
        let ndc = -p.truncate() * FOCAL / view_z;
        if ndc.abs().max_element() > 1.0 {
            return None;
        }
        Some(Projected {
            pixel: self.center + ndc * (0.5 * self.side),
            // Round once. Dividing two rounded f32 differences can reverse
            // the order of neighbours, e.g. around view Z = 8.005 m.
            depth: ((1.0 - f64::from(NEAR) / f64::from(view_z)) / DEPTH_RANGE) as f32,
            view_z,
        })
    }

    /// The pointer belongs to the half-open image rectangle. The caller
    /// checks the window and any controls drawn over the image first.
    pub fn ray(&self, pixel: Vec2) -> Option<Ray> {
        let [x, y, w, h] = self.square();
        if !(x..x + w).contains(&pixel.x) || !(y..y + h).contains(&pixel.y) {
            return None;
        }
        let xy = (self.center - pixel) / (0.5 * self.side) / FOCAL;
        let to_model = self.rotation.transpose();
        let delta = to_model * xy.extend(1.0);
        let origin = self.anchor + to_model * (NEAR * xy.extend(1.0) - RADIUS * Vec3::Z);
        Some(Ray {
            origin,
            direction: delta.try_normalize()?,
            limit: (FAR - NEAR) * delta.length(),
        })
    }
}

/// A pointer ray starts on the near plane, as in ViewportPointToRay.
#[derive(Clone, Copy, Debug)]
pub struct Ray {
    origin: Vec3,
    direction: Vec3,
    limit: f32,
}

impl Ray {
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    pub fn direction(&self) -> Vec3 {
        self.direction
    }

    /// Entry distance in metres from origin(), capped by the far plane and
    /// max_distance. Box centre is the local origin. Compose any local centre
    /// offset into local_to_world. An origin strictly inside has no entry hit.
    pub fn intersect_box(
        &self,
        local_to_world: Mat4,
        half_extents: Vec3,
        max_distance: f32,
    ) -> Option<f32> {
        if !max_distance.is_finite()
            || max_distance < 0.0
            || !half_extents.is_finite()
            || half_extents.min_element() <= 0.0
            || !local_to_world.is_finite()
            || local_to_world.row(3) != Vec4::W
        {
            return None;
        }
        // Invert the linear part in f64. A hook can be mirrored or almost
        // collapsed. Test relative volume, not a fixed cut-off on scale.
        let basis = DMat3::from_cols(
            local_to_world.x_axis.truncate().as_dvec3(),
            local_to_world.y_axis.truncate().as_dvec3(),
            local_to_world.z_axis.truncate().as_dvec3(),
        );
        let volume = basis.x_axis.length() * basis.y_axis.length() * basis.z_axis.length();
        if basis.determinant().abs() <= 16.0 * f64::EPSILON * volume {
            return None;
        }
        let inverse = basis.inverse();
        let center = local_to_world.w_axis.truncate().as_dvec3();
        let origin = inverse * (self.origin.as_dvec3() - center);
        // Preserve the world-distance parameter under non-uniform scale.
        let dir = inverse * self.direction.as_dvec3();
        let half = half_extents.as_dvec3();
        if origin.abs().cmplt(half).all() {
            return None;
        }
        let mut enter = 0.0_f64;
        let mut exit = f64::from(max_distance.min(self.limit));
        for axis in 0..3 {
            if dir[axis] == 0.0 {
                if origin[axis].abs() > half[axis] {
                    return None;
                }
                continue;
            }
            let a = (-half[axis] - origin[axis]) / dir[axis];
            let b = (half[axis] - origin[axis]) / dir[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return None;
            }
        }
        Some(enter as f32)
    }
}
