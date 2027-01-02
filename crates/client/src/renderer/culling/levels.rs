//! Optional LOD arithmetic. These helpers never change the selected geometry.
use super::Frustum;
use glam::{DVec3, Mat4};

/// Full vertical span of the projected box divided by viewport height. Do not
/// crop it at the screen edges. A box touching/crossing the near plane or eye
/// has no trustworthy projected size for reducing detail.
pub(crate) fn projected_height(matrix: Mat4, bounds: [[f32; 3]; 2]) -> Option<f64> {
    Frustum::new(matrix)?;
    let min = DVec3::from_array(bounds[0].map(f64::from));
    let max = DVec3::from_array(bounds[1].map(f64::from));
    if !min.is_finite() || !max.is_finite() || !min.cmple(max).all() {
        return None;
    }
    let matrix = matrix.as_dmat4();
    let mut bottom = f64::INFINITY;
    let mut top = f64::NEG_INFINITY;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let p = matrix * DVec3::new(x, y, z).extend(1.);
                if !p.is_finite() || p.w <= 0. || p.z <= 0. {
                    return None;
                }
                let y = p.y / p.w;
                bottom = bottom.min(y);
                top = top.max(y);
            }
        }
    }
    let height = (top - bottom) * 0.5;
    (height.is_finite() && height > 0.).then_some(height)
}

/// Zero is the finest level, never a request to hide the object. Supply one
/// strictly descending positive transition per pair of available levels, in
/// viewport-height units. Equality retains the finer of the adjacent levels.
pub(crate) fn select_lod(
    projected: Option<f64>,
    available_levels: usize,
    transitions: &[f64],
) -> usize {
    let Some(height) = projected.filter(|v| v.is_finite() && *v > 0.) else {
        return 0;
    };
    if available_levels.checked_sub(1) != Some(transitions.len())
        || transitions.iter().any(|v| !v.is_finite() || *v <= 0.)
        || transitions.windows(2).any(|p| p[0] <= p[1])
    {
        return 0;
    }
    transitions.partition_point(|&threshold| height < threshold)
}
