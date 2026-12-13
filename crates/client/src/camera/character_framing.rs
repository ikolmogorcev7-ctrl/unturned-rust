//! One-shot native diagnostic framing, viewed from +Z with native upY.
//!
//! Three position passes, O(N) time and O(1) auxiliary storage: validated f64
//! world bounds; point-correlated distance constraints; actual returned f32
//! `(VP * model) * local` verification. No source/frame inference or mutation.
use glam::{DVec3, Mat4, Vec3};
use native_engine::rig::Affine;
use std::fmt;

const MAX_COMPONENT: f32 = 1_000_000.0;
const NEAR: f32 = 0.05;
const FAR: f32 = 300.0;
const NDC_LIMIT: f64 = 0.90;
const PREFERRED_NDC: f64 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FramingError {
    Extent,
    MeshCount,
    ModelCount,
    PositionCount { mesh: usize },
    PositionBudget,
    PositionDomain { mesh: usize, vertex: usize },
    ModelDomain { mesh: usize },
    WorldBounds,
    DegenerateBounds,
    CannotFit,
    CameraPrecision,
    ViewProjection,
    ModelViewProjection { mesh: usize },
    Projection { mesh: usize, vertex: usize },
}
impl fmt::Display for FramingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Extent => f.write_str("character framing needs a positive viewport extent"),
            Self::MeshCount => f.write_str("character framing needs one or two meshes"),
            Self::ModelCount => f.write_str("character framing needs one explicit model per mesh"),
            Self::PositionCount { mesh } => {
                write!(f, "character framing mesh {mesh} needs 1..50000 positions")
            }
            Self::PositionBudget => f.write_str("character framing exceeds 100000 positions"),
            Self::PositionDomain { mesh, vertex } => write!(
                f,
                "character framing mesh {mesh} position {vertex} must be finite abs<=1e6"
            ),
            Self::ModelDomain { mesh } => write!(
                f,
                "character framing mesh {mesh} model must be finite abs<=1e6"
            ),
            Self::WorldBounds => {
                f.write_str("character framing world bounds are not representable")
            }
            Self::DegenerateBounds => {
                f.write_str("character framing world bounds collapse in all three axes")
            }
            Self::CannotFit => {
                f.write_str("character framing volume does not fit the perspective/depth range")
            }
            Self::CameraPrecision => f.write_str(
                "character framing camera loses its finite +Z direction after f32 rounding",
            ),
            Self::ViewProjection => {
                f.write_str("character framing view-projection must be finite abs<=1e6")
            }
            Self::ModelViewProjection { mesh } => {
                write!(f, "character framing mesh {mesh} MVP is nonfinite")
            }
            Self::Projection { mesh, vertex } => write!(
                f,
                "character framing mesh {mesh} position {vertex} fails the rounded f32 clip bounds"
            ),
        }
    }
}
impl std::error::Error for FramingError {}

/// Fit every supplied mesh-local point, including unindexed points. Models are
/// explicit native placement, applied once, with no additional basis conversion.
/// The returned camera is validated with the renderer's exact f32 association;
/// GPU multiply/fusion is not claimed bit-identical, especially at large offsets.
pub(crate) fn frame_character(
    extent: [u32; 2],
    positions: &[&[[f32; 3]]],
    models: &[Affine],
) -> Result<(Vec3, Vec3), FramingError> {
    if extent.contains(&0) {
        return Err(FramingError::Extent);
    }
    if !(1..=2).contains(&positions.len()) {
        return Err(FramingError::MeshCount);
    }
    if models.len() != positions.len() {
        return Err(FramingError::ModelCount);
    }
    // All slice/count bounds precede the first coordinate inspection.
    let mut total = 0usize;
    for (mesh, points) in positions.iter().enumerate() {
        if points.is_empty() || points.len() > 50_000 {
            return Err(FramingError::PositionCount { mesh });
        }
        total = total
            .checked_add(points.len())
            .ok_or(FramingError::PositionBudget)?;
    }
    if total > 100_000 {
        return Err(FramingError::PositionBudget);
    }
    for (mesh, model) in models.iter().enumerate() {
        if model
            .to_cols()
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
        {
            return Err(FramingError::ModelDomain { mesh });
        }
    }
    let projection = Mat4::perspective_rh(
        65_f32.to_radians(),
        extent[0] as f32 / extent[1] as f32,
        NEAR,
        FAR,
    );
    let fx = f64::from(projection.x_axis.x);
    let fy = f64::from(projection.y_axis.y);

    let mut minimum = DVec3::splat(f64::INFINITY);
    let mut maximum = DVec3::splat(f64::NEG_INFINITY);
    for (mesh, (points, model)) in positions.iter().zip(models).enumerate() {
        let columns = model.to_cols();
        for (vertex, point) in points.iter().enumerate() {
            if point
                .iter()
                .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
            {
                return Err(FramingError::PositionDomain { mesh, vertex });
            }
            let world = world_position(&columns, point);
            if !world.is_finite() {
                return Err(FramingError::WorldBounds);
            }
            minimum = minimum.min(world);
            maximum = maximum.max(world);
        }
    }
    let span = maximum - minimum;
    if !span.is_finite() {
        return Err(FramingError::WorldBounds);
    }
    if span.x == 0.0 && span.y == 0.0 && span.z == 0.0 {
        return Err(FramingError::DegenerateBounds);
    }
    let center = minimum + span * 0.5;
    let target = center.as_vec3();
    if !center.is_finite() || !target.is_finite() {
        return Err(FramingError::WorldBounds);
    }
    let rounded_center = target.as_dvec3();

    let mut lower = f64::NEG_INFINITY;
    let mut preferred = f64::NEG_INFINITY;
    let mut upper = f64::INFINITY;
    for (points, model) in positions.iter().zip(models) {
        let columns = model.to_cols();
        for point in *points {
            let delta = world_position(&columns, point) - rounded_center;
            let screen = (fx * delta.x.abs()).max(fy * delta.y.abs());
            // Per-point xy/depth correlation avoids combining unrelated AABB
            // extremes into an unnecessarily distant camera or a false far fail.
            lower = lower.max(delta.z + (screen / NDC_LIMIT).max(f64::from(NEAR)));
            preferred = preferred.max(delta.z + (screen / PREFERRED_NDC).max(0.10));
            upper = upper.min(delta.z + f64::from(FAR));
        }
    }
    if !lower.is_finite() || !preferred.is_finite() || !upper.is_finite() || lower >= upper {
        return Err(FramingError::CannotFit);
    }
    let padded = preferred + 0.001 * preferred.abs().max(1.0);
    let distance = if padded < upper {
        padded
    } else {
        lower + (upper - lower) * 0.5
    };
    if !distance.is_finite() || distance <= 0.0 {
        return Err(FramingError::CameraPrecision);
    }
    let eye = Vec3::new(target.x, target.y, (f64::from(target.z) + distance) as f32);
    let vp = checked_view_projection(eye, target, extent)?;

    for (mesh, (points, model)) in positions.iter().zip(models).enumerate() {
        // Match CharacterFrame::mvp: multiply the two f32 matrices BEFORE the
        // f32 vector. VP * (model * local) is not an equivalent rounding check.
        let mvp = vp * Mat4::from_cols_array(&model.to_cols());
        if !mvp.is_finite() {
            return Err(FramingError::ModelViewProjection { mesh });
        }
        for (vertex, point) in points.iter().enumerate() {
            let clip = mvp * Vec3::from_array(*point).extend(1.0);
            if !clip.is_finite() || clip.w <= 0.0 {
                return Err(FramingError::Projection { mesh, vertex });
            }
            let ndc = clip.truncate() / clip.w;
            if !ndc.is_finite()
                || f64::from(ndc.x.abs()) > NDC_LIMIT
                || f64::from(ndc.y.abs()) > NDC_LIMIT
                || ndc.z <= 0.0
                || ndc.z >= 1.0
            {
                return Err(FramingError::Projection { mesh, vertex });
            }
        }
    }
    Ok((eye, target))
}

/// f64 planning bounds from native f32 inputs; not a substitute for the final
/// f32 renderer-associated projection pass and not retained point storage.
fn world_position(columns: &[f32; 16], point: &[f32; 3]) -> DVec3 {
    let [x, y, z] = point.map(f64::from);
    let component = |row: usize| {
        ((f64::from(columns[row]) * x + f64::from(columns[4 + row]) * y)
            + f64::from(columns[8 + row]) * z)
            + f64::from(columns[12 + row])
    };
    DVec3::new(component(0), component(1), component(2))
}

/// Repeat the existing validate_camera policy on the actually returned f32
/// values; preserve its component cap, near/far/FOV and native upY convention.
fn checked_view_projection(
    eye: Vec3,
    target: Vec3,
    extent: [u32; 2],
) -> Result<Mat4, FramingError> {
    if extent.contains(&0) {
        return Err(FramingError::Extent);
    }
    if !eye.is_finite() || !target.is_finite() || eye.z <= target.z {
        return Err(FramingError::CameraPrecision);
    }
    let direction = target - eye;
    let length = direction.length_squared();
    let side = direction.cross(Vec3::Y).length_squared();
    if !length.is_finite() || length <= 0.0 || !side.is_finite() || side <= 0.0 {
        return Err(FramingError::CameraPrecision);
    }
    let vp = Mat4::perspective_rh(
        65_f32.to_radians(),
        extent[0] as f32 / extent[1] as f32,
        NEAR,
        FAR,
    ) * Mat4::look_at_rh(eye, target, Vec3::Y);
    if vp
        .to_cols_array()
        .iter()
        .any(|v| !v.is_finite() || v.abs() > MAX_COMPONENT)
    {
        return Err(FramingError::ViewProjection);
    }
    Ok(vp)
}

#[cfg(test)]
mod gpu_tests;
#[cfg(test)]
mod tests;
