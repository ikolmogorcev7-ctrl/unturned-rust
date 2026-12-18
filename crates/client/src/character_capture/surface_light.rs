//! One world-space light for the optional flat-shaded character preview.
use glam::{DVec3, Vec3};

#[derive(Clone, Copy, Debug)]
pub(crate) struct SurfaceLight {
    toward_world: Vec3,
    ambient: f32,
}

impl std::str::FromStr for SurfaceLight {
    type Err = &'static str;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        const INVALID: &str = "Expected light direction X,Y,Z and ambient in [0,1]";
        let mut tokens = raw.split(',');
        let mut values = [0_f32; 4];
        for value in &mut values {
            *value = tokens.next().ok_or(INVALID)?.parse().map_err(|_| INVALID)?;
        }
        if tokens.next().is_some() {
            return Err(INVALID);
        }
        let [x, y, z, ambient] = values;
        Self::new([x, y, z], ambient)
    }
}

impl SurfaceLight {
    /// Direction points from the surface toward the source, in world space.
    pub(super) fn new(toward_world: [f32; 3], ambient: f32) -> Result<Self, &'static str> {
        if !(0.0..=1.0).contains(&ambient) {
            return Err("Surface ambient must be finite and in [0, 1]");
        }
        // Every finite nonzero f32 vector has a normal, finite squared length
        // in f64, including subnormal inputs and components near f32::MAX.
        let direction = DVec3::from_array(toward_world.map(f64::from));
        let unit = direction
            .try_normalize()
            .ok_or("Surface light needs a finite nonzero direction")?;
        Ok(Self {
            toward_world: unit.as_vec3(),
            ambient,
        })
    }

    /// Floats 16..20 of the lit shader's push block. Use the same yaw in
    /// radians as world::placement, sampled once for the current draw.
    pub(crate) fn for_yaw(self, yaw: f32) -> Result<[f32; 4], &'static str> {
        if !yaw.is_finite() {
            return Err("Surface light needs a finite model yaw");
        }
        // Placement is T(feet) * Ry(-yaw). A direction ignores translation.
        // Its inverse rotation into the deformed local frame is Ry(+yaw).
        let (s, c) = yaw.sin_cos();
        let Vec3 { x, y, z } = self.toward_world;
        Ok([c * x + s * z, y, c * z - s * x, self.ambient])
    }
}

#[cfg(test)]
mod tests;
