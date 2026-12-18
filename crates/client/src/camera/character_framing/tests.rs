//! Synthetic camera controls with explicit world points, independent of the solver.

use super::{FramingError, frame_character};
use glam::{Mat4, Vec3};
use native_engine::rig::Affine;

const TRIANGLE: [[f32; 3]; 3] = [[-2.0, -1.0, 0.0], [2.0, -1.0, 0.0], [0.0, 1.5, 0.0]];

fn translation(x: f32, y: f32, z: f32) -> Affine {
    Affine::from_rows([
        1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, z, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap()
}

fn renderer_vp(extent: [u32; 2], eye: Vec3, target: Vec3) -> Mat4 {
    assert!(!extent.contains(&0));
    assert!(eye.is_finite() && target.is_finite());
    let direction = target - eye;
    assert!(direction.length_squared().is_finite() && direction.length_squared() > 0.0);
    let side = direction.cross(Vec3::Y).length_squared();
    assert!(side.is_finite() && side > 0.0);
    let vp = Mat4::perspective_rh(
        65_f32.to_radians(),
        extent[0] as f32 / extent[1] as f32,
        0.05,
        300.0,
    ) * Mat4::look_at_rh(eye, target, Vec3::Y);
    assert!(
        vp.to_cols_array()
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1e6)
    );
    vp
}

/// Direct scalar pinhole projection for the specified +Z-facing diagnostic view.
/// The fixture supplies literal world points; this does not transform local points.
fn independent_ndc(extent: [u32; 2], eye: Vec3, world: [f32; 3]) -> [f64; 3] {
    let distance = f64::from(eye.z) - f64::from(world[2]);
    assert!(distance > 0.05 && distance < 300.0);
    let tan_half_fov = (65.0_f64.to_radians() * 0.5).tan();
    let aspect = f64::from(extent[0]) / f64::from(extent[1]);
    [
        (f64::from(world[0]) - f64::from(eye.x)) / (distance * tan_half_fov * aspect),
        (f64::from(world[1]) - f64::from(eye.y)) / (distance * tan_half_fov),
        300.0 / 299.95 - (300.0 * 0.05) / (299.95 * distance),
    ]
}

fn assert_frame(
    extent: [u32; 2],
    positions: &[&[[f32; 3]]],
    models: &[Affine],
    explicit_world: &[&[[f32; 3]]],
    expected_center: [f32; 3],
) -> (Vec3, Vec3, f64) {
    let (eye, target) = frame_character(extent, positions, models).unwrap();
    assert!(target.abs_diff_eq(Vec3::from_array(expected_center), 1e-6));
    assert_eq!(eye.x.to_bits(), target.x.to_bits());
    assert_eq!(eye.y.to_bits(), target.y.to_bits());
    assert!(eye.z > target.z);
    let vp = renderer_vp(extent, eye, target);
    let mut occupancy = 0.0_f64;
    for ((local, model), world) in positions.iter().zip(models).zip(explicit_world) {
        assert_eq!(local.len(), world.len());
        // CharacterFrame::mvp multiplies VP*model before multiplying the position.
        let mvp = vp * Mat4::from_cols_array(&model.to_cols());
        assert!(mvp.is_finite());
        for (&point, &world) in local.iter().zip(*world) {
            let clip = mvp * Vec3::from_array(point).extend(1.0);
            assert!(clip.is_finite() && clip.w > 0.0);
            let ndc = clip.truncate() / clip.w;
            assert!(ndc.is_finite());
            assert!(ndc.x.abs() <= 0.90 && ndc.y.abs() <= 0.90);
            assert!(ndc.z > 0.0 && ndc.z < 1.0);
            let expected = independent_ndc(extent, eye, world);
            // This compares an ideal f64 pinhole with assembled f32 matrices,
            // not two identical arithmetic schedules. For these explicit +Z
            // fixtures, clip terms are bounded by twice focal*(1+coordinate).
            // gamma16 reserves the short matrix/translation accumulation;
            // division amplifies that absolute clip allowance by 1/distance.
            // The baseline also covers projection-coefficient/quotient rounding.
            // This fixture-family comparison is not a general GPU error bound.
            let unit_roundoff = f64::from(f32::EPSILON) * 0.5;
            let gamma16 = 16.0 * unit_roundoff / (1.0 - 16.0 * unit_roundoff);
            let scale = 1.0 + f64::from(eye.abs().max(Vec3::from_array(world).abs()).max_element());
            let focal = f64::from(
                vp.x_axis
                    .x
                    .abs()
                    .max(vp.y_axis.y.abs())
                    .max(vp.z_axis.z.abs()),
            )
            .max(1.0);
            let distance = f64::from(eye.z) - f64::from(world[2]);
            let comparison_gate = 1e-5 + 2.0 * gamma16 * focal * scale / distance;
            for (actual, expected) in ndc.to_array().into_iter().zip(expected) {
                assert!(
                    (f64::from(actual) - expected).abs() <= comparison_gate,
                    "renderer NDC {actual} vs independent {expected} for {world:?}, conditional gate={comparison_gate}"
                );
            }
            occupancy = occupancy.max(expected[0].abs()).max(expected[1].abs());
        }
    }
    (eye, target, occupancy)
}

#[test]
fn planar_calibration_fits_wide_portrait_and_square_without_distant_fallback() {
    for extent in [[1920, 1080], [1080, 1920], [511, 511], [u32::MAX, u32::MAX]] {
        let (_, _, occupancy) = assert_frame(
            extent,
            &[&TRIANGLE],
            &[Affine::IDENTITY],
            &[&TRIANGLE],
            [0.0, 0.25, 0.0],
        );
        assert!((0.40..=0.90).contains(&occupancy));
    }
}

#[test]
fn explicit_world_controls_distinguish_ignored_and_double_applied_models() {
    let first = [
        [-2.0, -1.0, 0.0],
        [1.0, -1.0, 2.0],
        [0.0, 3.0, -2.0],
        [2.0, 1.0, 1.0],
    ];
    // Exact 90-degree Z rotation combined with nonuniform, negative scale.
    let rotated_negative_scale = Affine::from_rows([
        0.0, -0.5, 0.0, 3.0, -2.0, 0.0, 0.0, -4.0, 0.0, 0.0, 1.5, 2.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let first_world = [
        [3.5, 0.0, 2.0],
        [3.5, -6.0, 5.0],
        [1.5, -4.0, -1.0],
        [2.5, -8.0, 3.5],
    ];
    let second = [[-1.0, 0.0, -1.0], [2.0, 0.0, 1.0], [0.0, 2.0, 0.0]];
    let sheared_translated = Affine::from_rows([
        1.0, 0.25, 0.0, -7.0, 0.0, 1.0, 0.0, 5.0, 0.0, 0.0, 1.0, -3.0, 0.0, 0.0, 0.0, 1.0,
    ])
    .unwrap();
    let second_world = [[-8.0, 5.0, -4.0], [-5.0, 5.0, -2.0], [-6.5, 7.0, -3.0]];
    for extent in [[1280, 720], [720, 1280]] {
        assert_frame(
            extent,
            &[&first],
            &[rotated_negative_scale],
            &[&first_world],
            [2.5, -4.0, 2.0],
        );
        assert_frame(
            extent,
            &[&first, &second],
            &[rotated_negative_scale, sheared_translated],
            &[&first_world, &second_world],
            [-2.25, -0.5, 0.5],
        );
    }
}

#[test]
fn every_position_including_unindexed_outliers_contributes_to_the_bounds() {
    let positions = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [0.0, 1.0, 0.0],
        [10.0, 7.0, 9.0],
    ];
    assert_frame(
        [640, 480],
        &[&positions],
        &[Affine::IDENTITY],
        &[&positions],
        [4.5, 3.0, 4.5],
    );
}

#[test]
fn explicit_translation_is_applied_once_and_inputs_are_unchanged() {
    let positions = [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    let world = [[99.0, 19.0, 10.0], [101.0, 19.0, 10.0], [100.0, 21.0, 10.0]];
    let model = translation(100.0, 20.0, 10.0);
    let before = positions.map(|p| p.map(f32::to_bits));
    let model_before = model.to_cols().map(f32::to_bits);
    let first = assert_frame(
        [800, 600],
        &[&positions],
        &[model],
        &[&world],
        [100.0, 20.0, 10.0],
    );
    for _ in 0..8 {
        let repeated = frame_character([800, 600], &[&positions], &[model]).unwrap();
        assert_eq!(
            repeated.0.to_array().map(f32::to_bits),
            first.0.to_array().map(f32::to_bits)
        );
        assert_eq!(
            repeated.1.to_array().map(f32::to_bits),
            first.1.to_array().map(f32::to_bits)
        );
    }
    assert_eq!(positions.map(|p| p.map(f32::to_bits)), before);
    assert_eq!(model.to_cols().map(f32::to_bits), model_before);
}

#[test]
fn near_far_and_perspective_limits_are_enforced_for_the_whole_depth() {
    let tiny = [
        [-0.0001, -0.0001, 0.0],
        [0.0001, -0.0001, 0.0],
        [0.0, 0.0001, 0.0],
    ];
    let (eye, _, _) = assert_frame(
        [256, 256],
        &[&tiny],
        &[Affine::IDENTITY],
        &[&tiny],
        [0.0; 3],
    );
    assert!(eye.z > 0.05 && eye.z < 1.0);
    let depth = [[-0.1, -0.1, -140.0], [0.1, -0.1, 140.0], [0.0, 0.1, 0.0]];
    assert_frame(
        [512, 512],
        &[&depth],
        &[Affine::IDENTITY],
        &[&depth],
        [0.0; 3],
    );
    let impossible_depth = [[-0.1, -0.1, -150.0], [0.1, -0.1, 150.0], [0.0, 0.1, 0.0]];
    assert_eq!(
        frame_character([512, 512], &[&impossible_depth], &[Affine::IDENTITY]),
        Err(FramingError::CannotFit)
    );
    let impossible_width = [[-1000.0, -1.0, 0.0], [1000.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    assert_eq!(
        frame_character([512, 512], &[&impossible_width], &[Affine::IDENTITY]),
        Err(FramingError::CannotFit)
    );
    assert!(frame_character([1, u32::MAX], &[&TRIANGLE], &[Affine::IDENTITY]).is_err());
}

#[test]
fn invalid_shapes_and_sizes_are_rejected_before_coordinate_traversal() {
    for extent in [[0, 1], [1, 0], [0, 0]] {
        assert_eq!(
            frame_character(extent, &[&TRIANGLE], &[Affine::IDENTITY]),
            Err(FramingError::Extent)
        );
    }
    assert_eq!(
        frame_character([1, 1], &[], &[]),
        Err(FramingError::MeshCount)
    );
    assert_eq!(
        frame_character([1, 1], &[TRIANGLE.as_slice(); 3], &[Affine::IDENTITY; 3]),
        Err(FramingError::MeshCount)
    );
    assert_eq!(
        frame_character([1, 1], &[&TRIANGLE], &[]),
        Err(FramingError::ModelCount)
    );
    assert_eq!(
        frame_character([1, 1], &[&TRIANGLE], &[Affine::IDENTITY; 2]),
        Err(FramingError::ModelCount)
    );
    assert_eq!(
        frame_character([1, 1], &[&[]], &[Affine::IDENTITY]),
        Err(FramingError::PositionCount { mesh: 0 })
    );
    assert_eq!(
        frame_character([1, 1], &[&TRIANGLE, &[]], &[Affine::IDENTITY; 2]),
        Err(FramingError::PositionCount { mesh: 1 })
    );
    let oversized = vec![[f32::NAN; 3]; 50_001];
    // A coordinate-domain scan would report NaN. Size validation must win.
    assert_eq!(
        frame_character([1, 1], &[&oversized], &[Affine::IDENTITY]),
        Err(FramingError::PositionCount { mesh: 0 })
    );
    assert_eq!(
        frame_character([1, 1], &[&TRIANGLE, &oversized], &[Affine::IDENTITY; 2]),
        Err(FramingError::PositionCount { mesh: 1 })
    );
}

#[test]
fn all_component_domains_and_fully_degenerate_bounds_are_rejected() {
    for axis in 0..3 {
        for invalid in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1_000_001.0,
            1_000_001.0,
        ] {
            let mut positions = TRIANGLE;
            positions[2][axis] = invalid;
            assert_eq!(
                frame_character([640, 480], &[&positions], &[Affine::IDENTITY]),
                Err(FramingError::PositionDomain { mesh: 0, vertex: 2 })
            );
        }
        for invalid in [-1_000_001.0, 1_000_001.0] {
            let mut value = [0.0; 3];
            value[axis] = invalid;
            let model = translation(value[0], value[1], value[2]);
            assert_eq!(
                frame_character([640, 480], &[&TRIANGLE], &[model]),
                Err(FramingError::ModelDomain { mesh: 0 })
            );
        }
    }
    let oversized_scale = Affine::from_rows([
        1_000_001.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ])
    .unwrap();
    assert_eq!(
        frame_character([640, 480], &[&TRIANGLE], &[oversized_scale]),
        Err(FramingError::ModelDomain { mesh: 0 })
    );
    for points in [&[[1.0, 2.0, 3.0]][..], &[[1.0, 2.0, 3.0]; 3][..]] {
        assert_eq!(
            frame_character([640, 480], &[points], &[Affine::IDENTITY]),
            Err(FramingError::DegenerateBounds)
        );
    }
}

#[test]
fn both_meshes_at_the_exact_position_caps_remain_admissible() {
    let first: Vec<_> = (0..50_000).map(|i| TRIANGLE[i % 3]).collect();
    let second: Vec<_> = (0..50_000).map(|i| TRIANGLE[(i + 1) % 3]).collect();
    let (eye, target) =
        frame_character([640, 480], &[&first, &second], &[Affine::IDENTITY; 2]).unwrap();
    let vp = renderer_vp([640, 480], eye, target);
    for point in TRIANGLE {
        let clip = vp * Vec3::from_array(point).extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.x.abs() <= 0.90 && ndc.y.abs() <= 0.90 && ndc.z > 0.0 && ndc.z < 1.0);
    }
}

#[test]
fn geometrically_centerable_800000_translation_exceeds_renderer_vp_cap() {
    let small = [[-0.25, -0.125, 0.0], [0.25, -0.125, 0.0], [0.0, 0.125, 0.0]];
    for x in [-800_000.0, 800_000.0] {
        let model = translation(x, 0.0, 0.0);
        assert_eq!(
            frame_character([256, 256], &[&small], &[model]),
            Err(FramingError::ViewProjection)
        );
        // An explicitly centered camera is geometrically valid but violates the
        // existing Renderer VP component cap; the solver may not bypass that cap.
        let eye = Vec3::new(x, 0.0, 1.0);
        let target = Vec3::new(x, 0.0, 0.0);
        let vp = Mat4::perspective_rh(65_f32.to_radians(), 1.0, 0.05, 300.0)
            * Mat4::look_at_rh(eye, target, Vec3::Y);
        assert!(vp.to_cols_array().iter().any(|v| v.abs() > 1e6));
    }
}

#[test]
fn large_cancellation_witness_discriminates_required_renderer_association() {
    // Author-derived before execution: translation176000, centerX=.21875,
    // halfwidth=.27. A half-unit camera keeps reassociated NDC inside .90,
    // while f32 rounding during VP*model makes the actual Renderer path exceed it.
    let center = 0.21875_f32;
    let halfwidth = 0.27_f32;
    let points = [
        [center - halfwidth, -0.125, 0.0],
        [center + halfwidth, -0.125, 0.0],
        [center, 0.125, 0.0],
    ];
    let model = translation(176_000.0, 0.0, 0.0);
    let matrix = Mat4::from_cols_array(&model.to_cols());
    let eye = Vec3::new(176_000.0 + center, 0.0, 0.5);
    let target = Vec3::new(176_000.0 + center, 0.0, 0.0);
    let vp = renderer_vp([256, 256], eye, target);
    let mvp = vp * matrix;
    let mut required_max = 0.0_f32;
    let mut reassociated_max = 0.0_f32;
    for point in points {
        let local = Vec3::from_array(point).extend(1.0);
        let required = mvp * local;
        let reassociated = vp * (matrix * local);
        required_max = required_max.max((required.x / required.w).abs());
        reassociated_max = reassociated_max.max((reassociated.x / reassociated.w).abs());
    }
    assert!(required_max > 0.905, "required order={required_max}");
    assert!(
        reassociated_max < 0.895,
        "reassociated order={reassociated_max}"
    );
    assert!(required_max - reassociated_max > 0.025);
    // The pinned solver's preferred camera is slightly nearer than this control
    // (D about .499606), so its actual-MVP precision check must reject the input.
    assert!(matches!(
        frame_character([256, 256], &[&points], &[model]),
        Err(FramingError::Projection { .. })
    ));
    println!(
        "GPU018 f32 cancellation witness required_max={required_max:.9} reassociated_max={reassociated_max:.9} hard_margin=0.90; actual_renderer_order_rejected=true"
    );
}

#[test]
fn renderer_limits_vp_components_while_finite_mvp_may_exceed_one_million() {
    let local_halfwidth = 1.0_f32 / 1_048_576.0;
    let world_halfwidth = 15_625.0_f32 / 16_384.0;
    let local = [
        [-local_halfwidth, -0.5, 0.0],
        [local_halfwidth, -0.5, 0.0],
        [0.0, 0.5, 0.0],
    ];
    // Exactly 1e6 * 2^-20 = 15625/16384; no large-translation cancellation.
    let world = [
        [-world_halfwidth, -0.5, 0.0],
        [world_halfwidth, -0.5, 0.0],
        [0.0, 0.5, 0.0],
    ];
    let model = Affine::from_rows([
        1_000_000.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ])
    .unwrap();
    let (eye, target, _) = assert_frame([256, 256], &[&local], &[model], &[&world], [0.0; 3]);
    let vp = renderer_vp([256, 256], eye, target);
    let mvp = vp * Mat4::from_cols_array(&model.to_cols());
    assert!(mvp.is_finite());
    assert!(mvp.to_cols_array().iter().any(|v| v.abs() > 1e6));
}

#[test]
fn almost_full_depth_uses_the_feasible_interval_when_preferred_padding_does_not_fit() {
    const HALF_DEPTH: f32 = 149.90625;
    let points = [
        [-0.001, -0.001, -HALF_DEPTH],
        [0.001, -0.001, HALF_DEPTH],
        [0.0, 0.001, 0.0],
    ];
    // Total depth is exactly 299.8125. Near/far feasibility leaves D in
    // (149.95625,150.09375), while the padded preference exceeds its top.
    let lower = f64::from(HALF_DEPTH) + f64::from(0.05_f32);
    let upper = 300.0 - f64::from(HALF_DEPTH);
    let preferred = f64::from(HALF_DEPTH) + 0.1;
    let padded = preferred * 1.001;
    assert!(lower < upper && padded >= upper);
    let (eye, target) = frame_character([256, 256], &[&points], &[Affine::IDENTITY]).unwrap();
    assert_eq!(target, Vec3::ZERO);
    assert!(f64::from(eye.z) > lower && f64::from(eye.z) < upper);
    assert!((f64::from(eye.z) - 150.025).abs() < 1e-4);
    let vp = renderer_vp([256, 256], eye, target);
    for point in points {
        let clip = vp * Vec3::from_array(point).extend(1.0);
        let ndc = clip.truncate() / clip.w;
        assert!(clip.is_finite() && clip.w > 0.0 && ndc.is_finite());
        assert!(ndc.x.abs() <= 0.9 && ndc.y.abs() <= 0.9 && ndc.z > 0.0 && ndc.z < 1.0);
        let distance = f64::from(eye.z) - f64::from(point[2]);
        assert!(distance > 0.05 && distance < 300.0);
    }
    println!(
        "GPU018 fallback depth=299.8125 feasible_D=({lower:.12},{upper:.12}) preferred_padded={padded:.12} returned_D={:.12}",
        eye.z
    );
}

#[test]
fn large_world_z_scale_and_translation_reject_rounded_eye_target_coincidence() {
    let points = [
        [-0.001, -0.001, 1_000_000.0],
        [0.001, -0.001, 1_000_000.0],
        [0.0, 0.001, 1_000_000.0],
    ];
    let model = Affine::from_rows([
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1_000_000.0,
        1_000_000.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ])
    .unwrap();
    // All coordinates/model components are admitted. The exact world plane is
    // z=1e12+1e6; f32's spacing here is 65536, larger than the candidate offset.
    let world_z = 1_000_001_000_000.0_f64;
    let rounded_target = world_z as f32;
    assert_eq!(world_z - f64::from(rounded_target), 21_056.0);
    let independently_rounded_eye = (f64::from(rounded_target) + 21_077.156_1) as f32;
    assert_eq!(
        independently_rounded_eye.to_bits(),
        rounded_target.to_bits()
    );
    assert_eq!(
        frame_character([256, 256], &[&points], &[model]),
        Err(FramingError::CameraPrecision)
    );
}
