use crate::vision_grade::{Camera, Profile, VisionGrade, lut_point};
use crate::vision_lut::{Error, Plan};

fn active(angle: f32, n: u32) -> Plan {
    let mut grade = VisionGrade::default();
    grade.notify(true, [angle; 3]).unwrap();
    Plan::new(grade.profile(Camera::Base), n, [1920, 1080])
        .unwrap()
        .unwrap()
}

fn fill(plan: Plan, f: impl Fn(u32, u32) -> [f32; 4]) -> Vec<[f32; 4]> {
    let [w, h] = plan.strip_extent();
    (0..w * h).map(|i| f(i % w, i / w)).collect()
}

fn close<const N: usize>(actual: [f32; N], expected: [f32; N], tol: f32) {
    for (x, y) in actual.into_iter().zip(expected) {
        assert!((x - y).abs() <= tol, "{x} vs {y} in {actual:?}");
    }
}

#[test]
fn push_order_repeat_and_disable() {
    let mut grade = VisionGrade::default();
    let make =
        |state: VisionGrade, camera| Plan::new(state.profile(camera), 33, [3440, 1440]).unwrap();
    assert_eq!(make(grade, Camera::Base), None);
    grade.notify(true, [170., -120., 70.]).unwrap();
    grade.advance(4.).unwrap();
    let base = make(grade, Camera::Base).unwrap();
    let push = base.push();
    assert_eq!(std::mem::size_of_val(&push), 16);
    close(push, [0.5, 0.28020984, 33., 43. / 18.], 5e-8);
    assert_eq!(base.strip_extent(), [1089, 33]);
    assert_eq!(active(0., 32).strip_extent(), [1024, 32]);
    grade.notify(true, [35., 110., -12.]).unwrap();
    let next = make(grade, Camera::Base).unwrap();
    assert_eq!(next.push(), [35. / 360., push[1], 33., push[3]]);
    assert_ne!(base.node([32, 0]), next.node([32, 0]));
    for (camera, shift) in [(Camera::Scope, -12.), (Camera::Viewmodel, 110.)] {
        let p = make(grade, camera).unwrap();
        assert_eq!(p.push(), [shift / 360., 0., 33., push[3]]);
    }
    grade.notify(false, [90., 100., 110.]).unwrap();
    assert_eq!(make(grade, Camera::Base), None);
}

#[test]
fn all_centers_oriented_top_down_with_blue_tiles() {
    for n in [32, 33] {
        let p = active(35., n);
        let side = n as f32;
        let width = side * side;
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let [x, y] = [b * n + r, g];
                    let code = [r, g, b].map(|i| i as f32 / (side - 1.));
                    let [red, green, blue, alpha] = p.node([x, y]).unwrap();
                    assert_eq!([red, green, blue], lut_point(code, 35.).unwrap());
                    assert_eq!(alpha, 1.);
                    let tap = p.lookup(code).unwrap();
                    let [u, v] = tap.uv[0];
                    close(
                        [u * width, v * side],
                        [x as f32 + 0.5, y as f32 + 0.5],
                        0.0001,
                    );
                    assert_eq!(tap.weight, 0.);
                    if b == n - 1 {
                        assert_eq!(tap.uv[0], tap.uv[1]);
                    }
                }
            }
        }
        let top = p.node([0, 0]).unwrap();
        let bottom = p.node([0, n - 1]).unwrap();
        assert_eq!(top, [0., 0., 0., 1.]);
        assert!(bottom[1] > 58.);
        assert!(p.node([n * n - 1, n - 1]).unwrap()[2] > 58.);
    }
}

#[test]
fn high_contrast_tiles_never_bleed_in_the_f32_sampler_model() {
    for n in [32, 33] {
        let p = active(0., n);
        let image = fill(p, |x, _| [64. * ((x / n) % 2) as f32, 0., 0., 1.]);
        for tile in 0..n {
            let code = tile as f32 / (n - 1) as f32;
            for r in [0., 1.] {
                let rgb = p.sample(&image, [r, 0., code]).unwrap();
                assert_eq!(rgb[0], 64. * (tile % 2) as f32);
                if tile < n - 1 {
                    let z = (tile as f32 + 0.25) / (n - 1) as f32;
                    let rgb = p.sample(&image, [r, 1., z]).unwrap();
                    assert_eq!(rgb[0], if tile % 2 == 0 { 16. } else { 48. });
                }
            }
        }
    }
}

#[test]
fn eight_corner_weights_and_alpha_are_independent() {
    for n in [32, 33] {
        let p = active(0., n);
        let denom = (n - 1) as f32;
        let image = fill(p, |x, y| {
            let [r, g, b] = [x % n, y, x / n].map(|a| a as f32 / denom);
            [r * g * b, r + g * 2., b + r * b, 0.]
        });
        // Multi-affine polynomials are reproduced by trilinear filtering.
        for r in [0., 0.125, 0.873, 1.] {
            for g in [0., 0.25, 0.788, 1.] {
                for b in [0., 0.021, 0.375, 0.998, 1.] {
                    close(
                        p.sample(&image, [r, g, b]).unwrap(),
                        [r * g * b, r + g * 2., b + r * b],
                        5e-6,
                    );
                }
            }
        }
        for alpha in [0., 0.375, 1.] {
            let pixel = p.apply(&image, [0., 0., 0., alpha], [0.5; 2]).unwrap();
            assert_eq!(pixel[3], alpha);
        }
    }
}

#[test]
fn hdr_samples_match_gpu070_interpolation() {
    for (n, expected) in [
        (33, [4.0167017, 1.0075457, 0.2527888, 0.4]),
        (32, [4.0278, 1.0106556, 0.2518136, 0.4]),
    ] {
        let p = active(0., n);
        let image = fill(p, |x, y| p.node([x, y]).unwrap());
        let sample = |color| p.apply(&image, color, [0.5; 2]).unwrap();
        close(sample([4., 1., 0.25, 0.4]), expected, 5e-5);
        for value in [0., 0.18, 1., 4.] {
            let [r, g, b, a] = sample([value, value, value, 0.7]);
            close([r, g, b, a], [g, g, g, 0.7], 0.0001);
        }
        assert!(sample([4., 4., 4., 1.])[0] > 1.);
        assert_eq!(sample([60., 80., 128., 1.]), image[image.len() - 1]);
    }
}

#[test]
fn both_half_turns_agree_on_rgb_primaries_and_hdr() {
    for n in [32, 33] {
        let pos = active(180., n);
        let neg = active(-180., n);
        let a = fill(pos, |x, y| pos.node([x, y]).unwrap());
        let b = fill(neg, |x, y| neg.node([x, y]).unwrap());
        for i in 0..3 {
            let mut input = [0., 0., 0., 1.];
            input[i] = 4.;
            let color = pos.apply(&a, input, [0.5; 2]).unwrap();
            close(color, neg.apply(&b, input, [0.5; 2]).unwrap(), 1e-5);
            assert!(color[i] < 0.01);
            assert!(color[(i + 1) % 3] > 3.9);
            assert!(color[(i + 2) % 3] > 3.9);
        }
    }
}

#[test]
fn vignette_precedes_encoding_and_moves_alpha_toward_one() {
    let mut grade = VisionGrade::default();
    grade.notify(true, [0.; 3]).unwrap();
    grade.advance(std::f32::consts::TAU).unwrap();
    for n in [32, 33] {
        let image = fill(active(0., n), |x, y| {
            let unit = 1. / (n - 1) as f32;
            [
                (x % n) as f32 * unit,
                y as f32 * unit,
                (x / n) as f32 * unit,
                0.,
            ]
        });
        for (extent, factor) in [([1920, 1080], 0.211456), ([3440, 1440], 0.)] {
            for camera in [Camera::Base, Camera::Viewmodel, Camera::Scope] {
                let p = Plan::new(grade.profile(camera), n, extent)
                    .unwrap()
                    .unwrap();
                let f = if camera == Camera::Base { factor } else { 1. };
                let log =
                    |x: f64| (0.244161 * (x * f * 5.555556 + 0.047996).log10() + 0.386036) as f32;
                let rgba = p.apply(&image, [2., 1., 0., 0.25], [0., 0.5]).unwrap();
                close(
                    rgba,
                    [log(2.), log(1.), log(0.), 1. - 0.75 * f as f32],
                    5e-6,
                );
            }
        }
    }
}

#[test]
fn rejects_stale_metadata_invalid_values_and_short_or_padded_tables() {
    let profile = VisionGrade::default().profile(Camera::Base);
    for n in [0, 1, 31, 34, u32::MAX] {
        assert_eq!(Plan::new(profile, n, [1; 2]), Err(Error::Size));
    }
    for extent in [[0, 1], [1, 0]] {
        assert_eq!(Plan::new(profile, 32, extent), Err(Error::Extent));
    }
    let p = active(0., 32);
    let mut data = vec![[0.; 4]; 32usize.pow(3) + 1];
    let last = data.len() - 1;
    assert_eq!(p.sample(&data, [0.; 3]), Err(Error::StripLength));
    assert_eq!(
        p.sample(&data[..last - 1], [0.; 3]),
        Err(Error::StripLength)
    );
    let data = &mut data[..last];
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.1] {
        let invalid = Profile {
            vignette: bad,
            ..profile
        };
        assert_eq!(Plan::new(invalid, 32, [1; 2]), Err(Error::Profile));
        assert_eq!(p.lookup([0., bad, 0.]), Err(Error::Coordinate));
        assert_eq!(p.apply(data, [0., 1., 2., bad], [0.; 2]), Err(Error::Color));
        assert_eq!(p.apply(data, [1.; 4], [bad, 0.]), Err(Error::Coordinate));
    }
    for invalid in [
        Profile {
            turns: 0.1,
            ..profile
        },
        Profile {
            enabled: true,
            degrees: 90.,
            ..profile
        },
        Profile {
            enabled: true,
            degrees: f32::NAN,
            ..profile
        },
        Profile {
            enabled: true,
            vignette: 0.334,
            ..profile
        },
    ] {
        assert_eq!(Plan::new(invalid, 32, [1; 2]), Err(Error::Profile));
    }
    assert_eq!(p.node([1024, 0]), Err(Error::Coordinate));
    assert_eq!(p.node([0, 32]), Err(Error::Coordinate));
    data[0][0] = f32::NAN;
    assert_eq!(p.sample(data, [0.; 3]), Err(Error::Color));
}
