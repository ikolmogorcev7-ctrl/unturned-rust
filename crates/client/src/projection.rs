//! Shared clearance budget for the player camera and its projection.
pub(crate) const EYE_CONTACT_MARGIN: f64 = 0.0001;
pub(crate) const EYE_SWEEP_RADIUS: f64 = 0.25;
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
