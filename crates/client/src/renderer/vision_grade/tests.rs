use crate::vision_grade::{Camera::*, Error, VisionGrade, hue_linear, logc_coord, lut_point};

fn near(got: f32, expected: f32, tolerance: f32) {
    assert!((got - expected).abs() <= tolerance, "{got} vs {expected}");
}

fn rgb(got: [f32; 3], expected: [f32; 3]) {
    for (x, y) in got.into_iter().zip(expected) {
        near(x, y, 2e-6 + y.abs() * 1e-7);
    }
}

fn stored(v: VisionGrade) -> [f32; 3] {
    [Base, Viewmodel, Scope].map(|camera| v.profile(camera).degrees)
}

#[test]
fn repeat_even_when_the_remaining_count_does_not_change() {
    // CONTENT-058 repeat. Life keeps 37 on a lower dose. Only the
    // notification and the three externally selected angles are inputs.
    let mut v = VisionGrade::default();
    v.notify(true, [170., -120., 70.]).unwrap();
    for _ in 0..32 {
        v.advance(0.125).unwrap();
    }
    assert_eq!(stored(v), [180., -110., 80.]);
    near(v.stored_intensity(), 0.28020984, 5e-8);
    let intensity = v.stored_intensity();
    v.notify(true, [35., 110., -12.]).unwrap();
    assert_eq!(stored(v), [35., 110., -12.]);
    assert_eq!(v.phase_s(), 4.);
    assert_eq!(v.profile(Base).vignette, intensity);
    assert_eq!(v.profile(Scope).turns, -12. / 360.);
    v.advance(0.08).unwrap();
    assert_eq!(stored(v), [35.2, 110.2, -11.8]);
}

#[test]
fn strict_positive_limit_and_cameras_not_drawn_this_frame() {
    let mut v = VisionGrade::default();
    v.notify(true, [179.6875, 180., -180.]).unwrap();
    assert_eq!(v.profile(Viewmodel).turns, 0.5);
    assert_eq!(v.profile(Scope).turns, -0.5);
    v.advance(0.125).unwrap();
    assert_eq!(stored(v), [180., -179.6875, -179.6875]);
    v.advance(0.125).unwrap();
    assert_eq!(stored(v), [-179.6875, -179.375, -179.375]);
    v.advance(144.).unwrap();
    assert_eq!(stored(v), [-179.6875, -179.375, -179.375]);
}

#[test]
fn pause_inventory_and_repeated_frame_rounding() {
    let mut v = VisionGrade::default();
    v.notify(true, [175., -150., 20.]).unwrap();
    for _ in 0..60 {
        v.advance(1. / 60.).unwrap();
    }
    let paused = v;
    for _ in 0..40 {
        v.advance(0.).unwrap();
    }
    assert_eq!(v, paused);
    // Inventory or a remote client menu continues to receive scaled dt.
    for _ in 60..2400 {
        v.advance(1. / 60.).unwrap();
    }
    assert_eq!(v.phase_s(), 39.99956);
    assert_eq!(stored(v), [-84.995674, -50.0008, 119.997375]);
}

#[test]
fn disable_replaces_angles_but_only_resets_phase_until_update() {
    let mut v = VisionGrade::default();
    v.advance(1.).unwrap();
    assert_eq!(v, VisionGrade::default());
    v.notify(true, [0.; 3]).unwrap();
    v.advance(1.).unwrap();
    let saved = v.stored_intensity();
    assert!(saved > 0.);
    v.notify(false, [-9., 27., 42.]).unwrap();
    let off = v;
    v.advance(1.).unwrap();
    assert_eq!(v, off);
    assert_eq!(v.phase_s(), 0.);
    assert_eq!(v.stored_intensity(), saved);
    assert_eq!(stored(v), [-9., 27., 42.]);
    for camera in [Base, Viewmodel, Scope] {
        let p = v.profile(camera);
        assert!(!p.enabled);
        assert_eq!((p.turns, p.vignette), (0., 0.));
        assert_eq!(p.rgb_factor([0.; 2], 3.), Ok(1.));
    }
    v.notify(false, [0., 2., 4.]).unwrap();
    assert_eq!(stored(v), [0., 2., 4.]);
    v.notify(true, [-40., 40., 0.]).unwrap();
    assert_eq!(v.profile(Base).vignette, saved);
    v.advance(0.).unwrap();
    assert_eq!(v.profile(Base).vignette, 0.);
    assert_eq!(stored(v), [-40., 40., 0.]);
}

#[test]
fn rounded_base_only_at_peak_and_period() {
    let mut v = VisionGrade::default();
    v.notify(true, [10., 20., 30.]).unwrap();
    v.advance(std::f32::consts::TAU).unwrap();
    let p = v.profile(Base);
    assert_eq!(p.vignette, 0.333);
    for aspect in [16. / 9., 43. / 18.] {
        for camera in [Scope, Viewmodel] {
            let other = v.profile(camera);
            assert!(other.enabled);
            assert_eq!(other.vignette, 0.);
            assert_eq!(other.rgb_factor([1., 1.], aspect), Ok(1.));
        }
        assert_eq!(p.rgb_factor([0.5; 2], aspect), Ok(1.));
        assert_eq!(p.rgb_factor([1., 0.], aspect), Ok(0.));
        near(p.rgb_factor([0.5, 1.], aspect).unwrap(), 0.7504997, 3e-7);
        let x = 0.25 * 0.999 * f64::from(aspect);
        let expected = 1. - x * x - (0.25 * 0.999_f64).powi(2);
        for uv in [[0.25, 0.25], [0.75, 0.75]] {
            near(p.rgb_factor(uv, aspect).unwrap(), expected as f32, 3e-7);
        }
    }
    near(p.rgb_factor([0., 0.5], 16. / 9.).unwrap(), 0.211456, 3e-7);
    assert_eq!(p.rgb_factor([0., 0.5], 43. / 18.), Ok(0.));
    v.advance(std::f32::consts::TAU).unwrap();
    near(v.profile(Base).vignette, 0., 5e-8);
}

#[test]
fn invalid_inputs_leave_all_profiles_unchanged() {
    let mut v = VisionGrade::default();
    v.notify(true, [0., 1., 179.]).unwrap();
    v.advance(0.2).unwrap();
    let valid = v;
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 180.01, -180.01] {
        for enabled in [true, false] {
            assert_eq!(v.notify(enabled, [0., 0., bad]), Err(Error::Degrees));
        }
        assert_eq!(hue_linear([0.; 3], bad), Err(Error::Degrees));
        assert_eq!(lut_point([0.; 3], bad), Err(Error::Degrees));
        assert_eq!(v.advance(bad), Err(Error::TimeStep));
        assert_eq!(v, valid);
    }
    assert_eq!(v.advance(-0.1), Err(Error::TimeStep));
    assert_eq!(v.advance(f32::MAX), Err(Error::TimeStep));
    assert_eq!(v, valid);
    let p = v.profile(Base);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01] {
        assert_eq!(p.rgb_factor([0.; 2], bad), Err(Error::Screen));
        assert_eq!(p.rgb_factor([bad, 0.], 1.), Err(Error::Screen));
        assert_eq!(lut_point([0., bad, 0.], 0.), Err(Error::LutCoordinate));
        assert_eq!(hue_linear([0., bad, 0.], 0.), Err(Error::LinearRgb));
        assert_eq!(logc_coord([0., bad, 0.]), Err(Error::LinearRgb));
    }
    assert_eq!(p.rgb_factor([0.; 2], 0.), Err(Error::Screen));
    assert_eq!(p.rgb_factor([0., 1.01], 1.), Err(Error::Screen));
    assert_eq!(lut_point([0., 1.01, 0.], 0.), Err(Error::LutCoordinate));
}

#[test]
fn achromatic_primaries_and_hue_boundaries() {
    let floor = 0.0001 / 1.0001;
    for deg in [-180., -120., 0., 120., 180.] {
        for gray in [0., 0.18, 1., 4.] {
            assert_eq!(hue_linear([gray; 3], deg), Ok([gray; 3]));
        }
    }
    for i in 0..3 {
        let mut primary = [0.; 3];
        primary[i] = 1.;
        for (deg, offset) in [(0., 0), (120., 1), (-120., 2)] {
            let mut expected = [floor; 3];
            expected[(i + offset) % 3] = 1.;
            rgb(hue_linear(primary, deg).unwrap(), expected);
        }
        let mut complement = [1.; 3];
        complement[i] = floor;
        for deg in [-180., 180.] {
            rgb(hue_linear(primary, deg).unwrap(), complement);
        }
    }
    // A non-primary HDR input and a wrap across the red sector.
    rgb(
        hue_linear([4., 1., 0.25], -30.).unwrap(),
        [4., 0.25009376, 1.375069],
    );
    rgb(
        hue_linear([0.5, 0.2, 0.1], 35.).unwrap(),
        [0.5, 0.4333425, 0.10007999],
    );
}

#[test]
fn fast_logc_and_hdr_nodes_before_filtering() {
    rgb(
        logc_coord([0., 1., 4.]).unwrap(),
        [0.0640377, 0.56878155, 0.7150978],
    );
    assert_eq!(logc_coord([59., 100., f32::MAX]), Ok([1.; 3]));
    assert_eq!(lut_point([0.; 3], -180.), Ok([0.; 3]));
    // Independent double precision samples, separate D65 and LMS stages.
    rgb(
        lut_point([0.5, 0.25, 0.75], 35.).unwrap(),
        [3.7394068, 0.04136168, 5.562546],
    );
    rgb(
        lut_point([1., 0., 0.], 120.).unwrap(),
        [0.0001, 58.856644, 0.0001],
    );
    rgb(
        lut_point([1.; 3], 0.).unwrap(),
        [58.85664, 58.856567, 58.857136],
    );
}
