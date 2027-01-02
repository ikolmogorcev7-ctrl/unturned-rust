//! CPU-only CHARACTER_DRAW_V1 input, ownership and preflight checks.
use super::character::{
    CharacterError, CharacterHandle, CharacterMeshInput, CharacterPlan, CharacterPlanBytes,
};
use crate::projection::CameraPose;
use glam::{Mat4, Vec3};
use native_engine::rig::Affine;
use std::sync::Arc;

fn one_plan() -> Arc<CharacterPlan> {
    Arc::new(
        CharacterPlan::new(
            [0; 32],
            &[CharacterMeshInput {
                vertex_count: 3,
                indices: &[2, 0, 1],
                tint: [0.25, 0.5, 1., 1.],
            }],
        )
        .unwrap(),
    )
}
fn two_plan() -> Arc<CharacterPlan> {
    Arc::new(
        CharacterPlan::new(
            [7; 32],
            &[
                CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[2, 0, 1],
                    tint: [0.25, 0.5, 1., 1.],
                },
                CharacterMeshInput {
                    vertex_count: 4,
                    indices: &[3, 1, 0, 3, 2, 1],
                    tint: [1., 0.125, 0.25, 1.],
                },
            ],
        )
        .unwrap(),
    )
}

#[test]
fn character_plan_rejects_bad_counts_and_every_index_before_copies() {
    assert_eq!(
        CharacterPlan::new([0; 32], &[]).unwrap_err(),
        CharacterError::MeshCount
    );
    let third = [
        CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        },
        CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        },
        CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 2],
            tint: [1.; 4],
        },
    ];
    assert_eq!(
        CharacterPlan::new([0; 32], &third).unwrap_err(),
        CharacterError::MeshCount
    );
    for vertices in [0, 1, 2, 50_001] {
        assert!(matches!(
            CharacterPlan::new(
                [0; 32],
                &[CharacterMeshInput {
                    vertex_count: vertices,
                    indices: &[0, 1, 2],
                    tint: [1.; 4]
                }]
            ),
            Err(CharacterError::VertexCount { mesh: 0 })
        ));
    }
    assert_eq!(
        CharacterPlan::new(
            [0; 32],
            &[CharacterMeshInput {
                vertex_count: usize::MAX,
                indices: &[0, 1, 2],
                tint: [1.; 4]
            }]
        )
        .unwrap_err(),
        CharacterError::Overflow
    );
    for indices in [&[][..], &[0, 1][..], &[0, 1, 2, 0][..]] {
        assert!(matches!(
            CharacterPlan::new(
                [0; 32],
                &[CharacterMeshInput {
                    vertex_count: 3,
                    indices,
                    tint: [1.; 4]
                }]
            ),
            Err(CharacterError::IndexCount { mesh: 0 })
        ));
    }
    let oversized = vec![0; 150_003];
    assert!(matches!(
        CharacterPlan::new(
            [0; 32],
            &[CharacterMeshInput {
                vertex_count: 3,
                indices: &oversized,
                tint: [1.; 4]
            }]
        ),
        Err(CharacterError::IndexCount { mesh: 0 })
    ));
    for bad in [3, u32::MAX] {
        assert_eq!(
            CharacterPlan::new(
                [0; 32],
                &[CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[0, 1, bad],
                    tint: [1.; 4]
                }]
            )
            .unwrap_err(),
            CharacterError::IndexRange {
                mesh: 0,
                element: 2
            }
        );
    }
}

#[test]
fn character_plan_checks_last_mesh_before_retained_phase_and_owns_indices() {
    let before = CharacterPlan::retained_copy_attempts();
    let mut inputs = [
        CharacterMeshInput {
            vertex_count: 3,
            indices: &[2, 0, 1],
            tint: [1.; 4],
        },
        CharacterMeshInput {
            vertex_count: 3,
            indices: &[0, 1, 3],
            tint: [1.; 4],
        },
    ];
    assert_eq!(
        CharacterPlan::new([5; 32], &inputs).unwrap_err(),
        CharacterError::IndexRange {
            mesh: 1,
            element: 2
        }
    );
    assert_eq!(CharacterPlan::retained_copy_attempts(), before);
    inputs[1].indices = &[0, 1, 2];
    inputs[1].tint[2] = f32::NAN;
    assert_eq!(
        CharacterPlan::new([5; 32], &inputs).unwrap_err(),
        CharacterError::Tint { mesh: 1 }
    );
    assert_eq!(CharacterPlan::retained_copy_attempts(), before);
    let mut indices = [2, 0, 1];
    let plan = Arc::new(
        CharacterPlan::new(
            [5; 32],
            &[CharacterMeshInput {
                vertex_count: 3,
                indices: &indices,
                tint: [0., 0.25, 1., 1.],
            }],
        )
        .unwrap(),
    );
    assert_eq!(CharacterPlan::retained_copy_attempts(), before + 1);
    indices[0] = 0;
    assert_eq!(indices, [0, 0, 1]);
    assert_eq!(plan.meshes()[0].indices(), [2, 0, 1]);
    assert_eq!(plan.content_generation(), &[5; 32]);
    let shared = Arc::clone(&plan);
    assert!(Arc::ptr_eq(&plan, &shared));
    assert_eq!(
        plan.meshes()[0].indices().as_ptr(),
        shared.meshes()[0].indices().as_ptr()
    );
    assert_eq!(plan.meshes()[0].tint(), [0., 0.25, 1., 1.]);
}

#[test]
fn character_cleanup_requires_completion_and_submission_errors_are_sticky() {
    use super::{character::idle_classification, submission::FrameGuard};
    use ash::vk;
    assert_eq!(idle_classification(Ok(())), Ok(false));
    assert_eq!(
        idle_classification(Err(vk::Result::ERROR_DEVICE_LOST)),
        Ok(true)
    );
    for error in [
        vk::Result::ERROR_OUT_OF_HOST_MEMORY,
        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
        vk::Result::ERROR_UNKNOWN,
    ] {
        assert_eq!(idle_classification(Err(error)), Err(error));
    }
    let failed = std::cell::Cell::new(false);
    {
        let frame = FrameGuard::new(&failed).unwrap();
        frame.completed();
    }
    assert!(!failed.get());
    drop(FrameGuard::new(&failed).unwrap());
    assert!(failed.get());
    assert!(FrameGuard::new(&failed).is_err());
    assert!(failed.get());
}

#[test]
fn character_plan_limits_and_checked_payload_accounting() {
    assert_eq!(
        CharacterPlanBytes::checked_product(usize::MAX, 12),
        Err(CharacterError::Overflow)
    );
    assert_eq!(
        CharacterPlanBytes::checked_product(usize::MAX, 4),
        Err(CharacterError::Overflow)
    );
    assert_eq!(
        CharacterPlanBytes::checked_product(100_000, 12),
        Ok(1_200_000)
    );
    let mut indices = vec![0; 150_000];
    indices[149_999] = 49_999;
    let plan = CharacterPlan::new(
        [0; 32],
        &[
            CharacterMeshInput {
                vertex_count: 50_000,
                indices: &indices,
                tint: [1.; 4],
            },
            CharacterMeshInput {
                vertex_count: 50_000,
                indices: &indices,
                tint: [1.; 4],
            },
        ],
    )
    .unwrap();
    let b = plan.bytes();
    assert_eq!(
        (b.mesh_count, b.vertex_count, b.index_count),
        (2, 100_000, 300_000)
    );
    assert_eq!(
        (
            b.position_payload_bytes,
            b.index_payload_bytes,
            b.payload_bytes
        ),
        (1_200_000, 1_200_000, 2_400_000)
    );
    assert_eq!((b.guard_bytes, b.logical_bytes), (512, 2_400_512));
    assert!(b.retained_index_bytes >= 1_200_000);
    assert!(b.retained_mesh_metadata_bytes > 0);
}

#[test]
fn character_tint_is_explicit_linear_and_opaque_without_repair() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
        for component in 0..3 {
            let mut tint = [1.; 4];
            tint[component] = value;
            assert_eq!(
                CharacterPlan::new(
                    [0; 32],
                    &[CharacterMeshInput {
                        vertex_count: 3,
                        indices: &[0, 1, 2],
                        tint
                    }]
                )
                .unwrap_err(),
                CharacterError::Tint { mesh: 0 }
            );
        }
    }
    for alpha in [0., -0., 0.5, 1. + f32::EPSILON, f32::NAN, f32::INFINITY] {
        assert_eq!(
            CharacterPlan::new(
                [0; 32],
                &[CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[0, 1, 2],
                    tint: [0.25, 0.5, 1., alpha]
                }]
            )
            .unwrap_err(),
            CharacterError::Tint { mesh: 0 }
        );
    }
    let tint = [-0., 0.25, 1., 1.];
    let plan = CharacterPlan::new(
        [0; 32],
        &[CharacterMeshInput {
            vertex_count: 3,
            indices: &[2, 0, 1],
            tint,
        }],
    )
    .unwrap();
    assert_eq!(
        plan.meshes()[0].tint().map(f32::to_bits),
        tint.map(f32::to_bits)
    );
}

#[test]
fn character_frame_borrows_ordered_arrays_and_revision_is_diagnostic() {
    let plan = two_plan();
    let handle = CharacterHandle::installed(Arc::clone(&plan));
    let first = [[0., 0., 0.]; 3];
    let second = [[1., 2., 3.]; 4];
    let slices: [&[[f32; 3]]; 2] = [&first, &second];
    let models = [Affine::IDENTITY; 2];
    let frame = handle.frame(u64::MAX, &slices, &models).unwrap();
    assert_eq!(frame.instance_revision(), u64::MAX);
    assert!(std::ptr::eq(frame.handle(), &handle));
    assert_eq!(frame.positions().as_ptr(), slices.as_ptr());
    assert_eq!(frame.positions()[0].as_ptr(), first.as_ptr());
    assert_eq!(frame.renderer_worlds().as_ptr(), models.as_ptr());
    assert!(Arc::ptr_eq(handle.plan(), &plan));
    assert_eq!(frame.mvp(0, Mat4::IDENTITY), Mat4::IDENTITY.to_cols_array());
    frame.validate_for(&handle, &Mat4::IDENTITY).unwrap();
    assert_eq!(
        handle
            .frame(0, &slices, &models)
            .unwrap()
            .instance_revision(),
        0
    );
}

#[test]
fn character_frame_exact_resource_marker_rejects_foreign_and_reinstall() {
    let plan = one_plan();
    let handle = CharacterHandle::installed(Arc::clone(&plan));
    let clone = handle.clone();
    let reinstall = CharacterHandle::installed(Arc::clone(&plan));
    let foreign = CharacterHandle::installed(one_plan());
    assert!(handle.matches_installation(&clone));
    assert!(!handle.matches_installation(&reinstall));
    assert!(!handle.matches_installation(&foreign));
    let positions = [[0.; 3]; 3];
    let slices: [&[[f32; 3]]; 1] = [&positions];
    let models = [Affine::IDENTITY];
    let frame = handle.frame(1, &slices, &models).unwrap();
    frame.validate_for(&clone, &Mat4::IDENTITY).unwrap();
    assert_eq!(
        frame.validate_for(&reinstall, &Mat4::IDENTITY),
        Err(CharacterError::WrongInstallation)
    );
    assert_eq!(
        frame.validate_for(&foreign, &Mat4::IDENTITY),
        Err(CharacterError::WrongInstallation)
    );
    // Same generation/counts/revision are intentionally not an identity proof.
    assert_eq!(
        foreign.plan().content_generation(),
        handle.plan().content_generation()
    );
    assert_eq!(foreign.plan().mesh_count(), handle.plan().mesh_count());
}

#[test]
fn character_frame_counts_order_and_invalid_last_input_retain_valid_views() {
    let handle = CharacterHandle::installed(two_plan());
    let first = [[0.; 3]; 3];
    let second = [[1.; 3]; 4];
    let slices: [&[[f32; 3]]; 2] = [&first, &second];
    let models = [Affine::IDENTITY; 2];
    let old = handle.frame(10, &slices, &models).unwrap();
    assert_eq!(
        handle.frame(11, &slices[..1], &models).unwrap_err(),
        CharacterError::FrameCount
    );
    assert_eq!(
        handle.frame(11, &slices, &models[..1]).unwrap_err(),
        CharacterError::FrameCount
    );
    let trailing: [&[[f32; 3]]; 3] = [&first, &second, &first];
    assert_eq!(
        handle.frame(11, &trailing, &models).unwrap_err(),
        CharacterError::FrameCount
    );
    let wrong_order: [&[[f32; 3]]; 2] = [&second, &first];
    assert_eq!(
        handle.frame(11, &wrong_order, &models).unwrap_err(),
        CharacterError::PositionCount { mesh: 0 }
    );
    let mut invalid = second;
    invalid[3][2] = f32::NAN;
    let bad: [&[[f32; 3]]; 2] = [&first, &invalid];
    assert_eq!(
        handle.frame(11, &bad, &models).unwrap_err(),
        CharacterError::PositionDomain { mesh: 1, vertex: 3 }
    );
    old.validate_for(&handle, &Mat4::IDENTITY).unwrap();
    assert_eq!(old.instance_revision(), 10);
    assert_eq!(old.positions()[1], &second);
    handle
        .frame(11, &slices, &models)
        .unwrap()
        .validate_for(&handle, &Mat4::IDENTITY)
        .unwrap();
}

#[test]
fn character_frame_position_and_native_affine_domains() {
    let handle = CharacterHandle::installed(one_plan());
    let models = [Affine::IDENTITY];
    for value in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1_000_001.,
        -1_000_001.,
    ] {
        let mut positions = [[0.; 3]; 3];
        positions[2][1] = value;
        let slices: [&[[f32; 3]]; 1] = [&positions];
        assert_eq!(
            handle.frame(0, &slices, &models).unwrap_err(),
            CharacterError::PositionDomain { mesh: 0, vertex: 2 }
        );
    }
    let boundary = [[1_000_000., -1_000_000., 0.]; 3];
    let slices: [&[[f32; 3]]; 1] = [&boundary];
    let asymmetric = Affine::from_rows([
        -1., 0.25, 0., 1., 0., 2., 0.125, -2., 0., 0., 0.5, 3., 0., 0., 0., 1.,
    ])
    .unwrap();
    let models = [asymmetric];
    let frame = handle.frame(1, &slices, &models).unwrap();
    frame.validate_for(&handle, &Mat4::IDENTITY).unwrap();
    assert_eq!(frame.mvp(0, Mat4::IDENTITY), asymmetric.to_cols());
    let too_large = [Affine::from_trs([1_000_001., 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap()];
    assert_eq!(
        handle.frame(1, &slices, &too_large).unwrap_err(),
        CharacterError::ModelDomain { mesh: 0 }
    );
    let allowed = [Affine::from_trs([1_000_000., 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap()];
    let frame = handle.frame(1, &slices, &allowed).unwrap();
    let vp = Mat4::from_cols_array(&[1_000_000.; 16]);
    frame.validate_for(&handle, &vp).unwrap();
    assert!(frame.mvp(0, vp).iter().all(|v| v.is_finite()));
    for value in [f32::NAN, f32::INFINITY, 1_000_001.] {
        let mut bad = Mat4::IDENTITY.to_cols_array();
        bad[0] = value;
        assert_eq!(
            frame.validate_for(&handle, &Mat4::from_cols_array(&bad)),
            Err(CharacterError::ViewProjection)
        );
    }
}

#[test]
fn viewmodel_range_and_projection_are_local_to_a_single_draw() {
    let h = CharacterHandle::installed(one_plan());
    let positions = [[0.; 3]; 3];
    let slices: [&[[f32; 3]]; 1] = [&positions];
    let models = [Affine::IDENTITY];
    let frame = || h.frame(1, &slices, &models).unwrap();
    let scene = Mat4::perspective_rh(100_f32.to_radians(), 16. / 9., 0.08, 300.);
    let hands = Mat4::perspective_rh(60_f32.to_radians(), 16. / 9., 0.01, 256.);
    for count in [0, 1, 2, 4, 6, u32::MAX] {
        assert!(frame().with_viewmodel(hands, count).is_err());
    }
    assert!(frame().with_viewmodel(Mat4::NAN, 3).is_err());
    let view = frame().with_viewmodel(hands, 3).unwrap();
    view.validate_for(&h, &scene).unwrap();
    assert_eq!(view.viewmodel_count(), Some(3));
    assert_eq!(view.mvp(0, scene), hands.to_cols_array());
    assert_eq!(frame().viewmodel_count(), None);
    assert_eq!(frame().mvp(0, scene), scene.to_cols_array());
}

#[test]
fn player_view_keeps_the_same_ultrawide_projection_when_hiding_the_character() {
    use super::CharacterInput;
    let handle = CharacterHandle::installed(one_plan());
    let positions = [[0.; 3]; 3];
    let slices: [&[[f32; 3]]; 1] = [&positions];
    let models = [Affine::IDENTITY];
    let frame = handle.frame(1, &slices, &models).unwrap();
    let extent = [3440, 1440];
    let eye = Vec3::ZERO;
    let target = -Vec3::Z;
    let aspect = 3440. / 1440.;
    let near = crate::projection::player_near(extent, super::PLAYER_FOV).unwrap();
    assert!((near - 0.077027).abs() < 0.000002);
    let player = Mat4::perspective_rh(100_f32.to_radians(), aspect, near, 300.);
    for visible in [true, false, true] {
        let input = CharacterInput::Player(visible.then_some(&frame));
        let vp = input
            .camera(CameraPose::observer(eye, target), extent)
            .unwrap();
        assert_eq!(vp, player);
        assert_eq!(input.frame().is_some(), visible);
        if let Some(frame) = input.frame() {
            frame.validate_for(&handle, &vp).unwrap();
            assert_eq!(frame.mvp(0, vp), player.to_cols_array());
        }
    }
    let half_height = 50_f32.to_radians().tan();
    let corner = player.project_point3(Vec3::new(aspect * half_height, half_height, -1.));
    assert!((corner.x - 1.).abs() < 1e-6 && (corner.y - 1.).abs() < 1e-6);
    assert!(player.project_point3(target * near).z.abs() < 1e-6);
    assert!((player.project_point3(target * 300.).z - 1.).abs() < 1e-6);
    assert!(
        CharacterInput::Player(None)
            .camera(CameraPose::observer(eye, eye), extent)
            .is_err()
    );

    let original = Mat4::perspective_rh(65_f32.to_radians(), aspect, 0.05, 300.);
    for input in [
        CharacterInput::Legacy(&frame),
        CharacterInput::Material(&frame),
    ] {
        assert_eq!(
            input
                .camera(CameraPose::observer(eye, target), extent)
                .unwrap(),
            original
        );
    }
}

#[test]
fn character_camera_reuses_renderer_policy_and_rejects_invalid_inputs() {
    let validate_camera = |eye, target, extent| {
        super::character::validate_camera(CameraPose::observer(eye, target), extent)
    };
    let eye = Vec3::new(1., 2., 3.);
    let target = Vec3::new(-1., 0.25, 0.);
    let extent = [195, 101];
    let checked = validate_camera(eye, target, extent).unwrap();
    let original = Mat4::perspective_rh(65_f32.to_radians(), 195_f32 / 101_f32, 0.05, 300.)
        * Mat4::look_at_rh(eye, target, Vec3::Y);
    assert_eq!(
        checked.to_cols_array().map(f32::to_bits),
        original.to_cols_array().map(f32::to_bits)
    );
    for extent in [[0, 1], [1, 0], [0, 0]] {
        assert!(matches!(
            validate_camera(eye, target, extent),
            Err(CharacterError::Camera(_))
        ));
    }
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(matches!(
            validate_camera(Vec3::new(value, 0., 1.), Vec3::ZERO, [64, 64]),
            Err(CharacterError::Camera(_))
        ));
        assert!(matches!(
            validate_camera(Vec3::Z, Vec3::new(0., value, 0.), [64, 64]),
            Err(CharacterError::Camera(_))
        ));
    }
    assert!(validate_camera(eye, eye, [64, 64]).is_err());
    assert!(validate_camera(Vec3::ZERO, Vec3::Y, [64, 64]).is_err());
    assert!(validate_camera(Vec3::ZERO, -Vec3::Y, [64, 64]).is_err());
    assert!(validate_camera(Vec3::Z, Vec3::ZERO, [1, u32::MAX]).is_err());
    assert!(
        validate_camera(
            Vec3::new(1_000_000., 0., 1.),
            Vec3::new(1_000_000., 0., 0.),
            [64, 64]
        )
        .is_err()
    );
}
