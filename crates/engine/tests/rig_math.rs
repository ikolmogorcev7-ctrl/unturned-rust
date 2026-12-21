//! Independent native rig fixtures. Values are authored here, not imported assets.
//! The analytic position oracles deliberately avoid the engine's matrix routines.
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, RigError, Skeleton, SkinBinding, SkinOutput,
    SkinPalette,
};
use std::sync::Arc;

fn rows(values: [f32; 16]) -> Affine {
    Affine::from_rows(values).unwrap()
}

fn translation([x, y, z]: [f32; 3]) -> Affine {
    rows([1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z, 0., 0., 0., 1.])
}

fn close(actual: [f32; 3], expected: [f64; 3]) {
    for axis in 0..3 {
        let tolerance = 0.00002 * (1. + expected[axis].abs());
        assert!(
            actual[axis].is_finite()
                && (f64::from(actual[axis]) - expected[axis]).abs() <= tolerance,
            "axis {axis}: actual {actual:?}, expected {expected:?}"
        );
    }
}

fn position_bits(values: &[[f32; 3]]) -> Vec<[u32; 3]> {
    values.iter().map(|value| value.map(f32::to_bits)).collect()
}

fn matrix_bits(values: &[Affine]) -> Vec<[u32; 16]> {
    values
        .iter()
        .map(|value| value.to_cols().map(f32::to_bits))
        .collect()
}

fn one() -> Influences {
    // Unused slots need not name valid palette entries.
    Influences {
        indices: [0, u16::MAX, u16::MAX, u16::MAX],
        weights: [1., 0., 0., 0.],
    }
}

fn identity_binding() -> (Arc<Skeleton>, Arc<SkinBinding>) {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[1], &[Affine::IDENTITY]).unwrap();
    (skeleton, binding)
}

#[test]
fn nonsymmetric_row_and_column_storage_have_an_explicit_numeric_meaning() {
    let from_rows = rows([
        2., 1., 0., 3., 0., -3., 2., -4., 0., 0., 4., 5., 0., 0., 0., 1.,
    ]);
    let columns = [
        2., 0., 0., 0., 1., -3., 0., 0., 0., 2., 4., 0., 3., -4., 5., 1.,
    ];
    assert_eq!(from_rows.to_cols(), columns);
    let from_cols = Affine::from_cols(columns).unwrap();
    for matrix in [from_rows, from_cols] {
        // x=2*1+1*2+3; y=-3*2+2*(-1)-4; z=4*(-1)+5.
        close(
            matrix.transform_point([1., 2., -1.]).unwrap(),
            [7., -12., 1.],
        );
        close(
            matrix
                .inverse()
                .unwrap()
                .transform_point([7., -12., 1.])
                .unwrap(),
            [1., 2., -1.],
        );
    }
}

#[test]
fn trs_is_translation_times_rotation_times_scale_with_xyzw_quaternions() {
    let q = std::f32::consts::FRAC_1_SQRT_2;
    for quaternion in [[0., 0., q, q], [0., 0., -q, -q]] {
        let matrix = Affine::from_trs([10., -5., 2.], quaternion, [-2., 3., 0.5]).unwrap();
        // S gives(-2,6,2), Rz90 gives(-6,-2,2), then add T.
        close(matrix.transform_point([1., 2., 4.]).unwrap(), [4., -7., 4.]);
    }
}

#[test]
fn basis_reflection_changes_both_matrix_sides_and_the_point_once() {
    let original = rows([
        2., 1., 3., 4., 0., -2., 5., 6., 7., 0., 1., 8., 0., 0., 0., 1.,
    ]);
    close(
        original.transform_point([1., 2., 3.]).unwrap(),
        [17., 17., 18.],
    );
    let native = original.reflect_z().unwrap();
    close(
        native.transform_point([1., 2., -3.]).unwrap(),
        [17., 17., -18.],
    );
    assert_eq!(
        native.to_cols(),
        [
            2., 0., -7., 0., 1., -2., 0., 0., -3., -5., 1., 0., 4., 6., -8., 1.,
        ]
    );
}

#[test]
fn noncommuting_pose_preserves_node_indices_and_unweighted_ancestors() {
    // Nodes0 and4 are siblings below rig root3, through unweighted node2 for0.
    // Renderer1 is a separate root. Input node order is intentionally not DFS.
    let skeleton = Skeleton::new(&[Some(2), None, Some(3), None, Some(3)]).unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    assert!(pose.world(0).is_err());
    let local = [
        translation([1., 0., 2.]),
        translation([5., -2., 1.]),
        rows([
            0., -1., 0., 0., 2., 0., 0., 3., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]),
        rows([
            0., 0., -1., 10., 0., 2., 0., 1., -1., 0., 0., 0., 0., 0., 0., 1.,
        ]),
        translation([-2., 0., 0.]),
    ];
    let instance = rows([
        0., -1., 0., 100., 1., 0., 0., 200., 0., 0., 1., 300., 0., 0., 0., 1.,
    ]);
    pose.evaluate(&local, instance).unwrap();
    // p: (1,1,1)→(2,1,3)→(-1,7,3)→(7,15,1)→(85,207,301).
    close(
        pose.world(0)
            .unwrap()
            .transform_point([1., 1., 1.])
            .unwrap(),
        [85., 207., 301.],
    );
    close(
        pose.world(1).unwrap().transform_point([0.; 3]).unwrap(),
        [102., 205., 301.],
    );
    close(
        pose.world(3).unwrap().transform_point([0.; 3]).unwrap(),
        [99., 210., 300.],
    );
    close(
        pose.world(4).unwrap().transform_point([0.; 3]).unwrap(),
        [99., 210., 302.],
    );
    assert!(pose.world(5).is_err());
}

#[test]
fn maximum_reverse_order_chain_is_iterative_and_keeps_every_ancestor() {
    let mut parents: Vec<_> = (1..4096).map(Some).collect();
    parents.push(None);
    let skeleton = Skeleton::new(&parents).unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&vec![translation([1., 0., 0.]); 4096], Affine::IDENTITY)
        .unwrap();
    close(
        pose.world(0).unwrap().transform_point([0.; 3]).unwrap(),
        [4096., 0., 0.],
    );
    close(
        pose.world(4095).unwrap().transform_point([0.; 3]).unwrap(),
        [1., 0., 0.],
    );
}

fn rig_with_nonidentity_renderer() -> (Arc<Skeleton>, Arc<SkinBinding>, [Affine; 4]) {
    let skeleton = Skeleton::new(&[Some(2), None, None, Some(2)]).unwrap();
    // World renderer R=(x,y,z)→(7-3y,3+2x,z-2).
    let renderer = rows([
        0., -3., 0., 7., 2., 0., 0., 3., 0., 0., 1., -2., 0., 0., 0., 1.,
    ]);
    // Bind world positions are bone0=(10,2,0), hip3=(6,0,1).
    // Bind matrices below are independently derived inverse(T_bone)*R.
    let bind_hip = rows([
        0., -3., 0., 1., 2., 0., 0., 3., 0., 0., 1., -3., 0., 0., 0., 1.,
    ]);
    let bind_bone = rows([
        0., -3., 0., -3., 2., 0., 0., 1., 0., 0., 1., -2., 0., 0., 0., 1.,
    ]);
    // Renderer.bones order is hip3, then bone0, not node/DFS order.
    let binding = SkinBinding::new(skeleton.clone(), 1, &[3, 0], &[bind_hip, bind_bone]).unwrap();
    let locals = [
        translation([0., 2., 0.]),
        renderer,
        translation([10., 0., 0.]),
        translation([-4., 0., 1.]),
    ];
    (skeleton, binding, locals)
}

#[test]
fn bind_pose_is_identity_with_separate_renderer_space_and_reversed_palette() {
    let (skeleton, binding, locals) = rig_with_nonidentity_renderer();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&locals, Affine::IDENTITY).unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    assert!(palette.matrices().is_err());
    palette.update(&pose).unwrap();
    for matrix in palette.matrices().unwrap() {
        close(
            matrix.transform_point([1., -2., 3.]).unwrap(),
            [1., -2., 3.],
        );
    }
    let mesh = PreparedSkin::new(
        binding,
        &[[1., -2., 3.], [-4., 0.5, 2.]],
        &[
            Influences {
                indices: [0, 1, 0, 0],
                weights: [0.25, 0.75, 0., 0.],
            },
            Influences {
                indices: [1, 0, 0, 0],
                weights: [0.5, 0.5, 0., 0.],
            },
        ],
    )
    .unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    assert!(output.positions().is_err());
    mesh.deform_serial(&palette, &mut output).unwrap();
    close(output.positions().unwrap()[0], [1., -2., 3.]);
    close(output.positions().unwrap()[1], [-4., 0.5, 2.]);
}

#[test]
fn weighted_pose_uses_renderer_inverse_and_common_instance_cancels() {
    let (skeleton, binding, mut locals) = rig_with_nonidentity_renderer();
    locals[0] = translation([0., 6., 0.]); // bone delta world=(0,4,0).
    locals[3] = translation([-2., 0., 1.]); // hip delta world=(2,0,0).
    let mesh = PreparedSkin::new(
        binding.clone(),
        &[[1., -2., 3.]],
        &[Influences {
            indices: [0, 1, 0, 0],
            weights: [0.25, 0.75, 0., 0.],
        }],
    )
    .unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    let mut palette = SkinPalette::new(binding).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    for instance in [
        Affine::IDENTITY,
        rows([
            0., 0., 2., 100., 0., 1., 0., -50., -1., 0., 0., 20., 0., 0., 0., 1.,
        ]),
    ] {
        pose.evaluate(&locals, instance).unwrap();
        palette.update(&pose).unwrap();
        mesh.deform_serial(&palette, &mut output).unwrap();
        // R^-1 maps bone delta to(2,0,0), hip delta to(0,-2/3,0).
        close(output.positions().unwrap()[0], [2.5, -13. / 6., 3.]);
    }
}

#[test]
fn explicit_renderer_frame_controls_skinning_independently_of_the_declared_node() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding =
        SkinBinding::new(skeleton.clone(), 0, &[1], &[translation([-2., 0., 0.])]).unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(
        &[translation([100., 0., 0.]), translation([10., 0., 0.])],
        Affine::IDENTITY,
    )
    .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    let mesh = PreparedSkin::new(binding, &[[1., 2., 3.]], &[one()]).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    palette.update(&pose).unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    close(output.positions().unwrap()[0], [-91., 2., 3.]);

    // Explicit R maps(x,y,z)→(5-y,2*x,z), unlike declared node T(100,0,0).
    let explicit_renderer = rows([
        0., -1., 0., 5., 2., 0., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    palette
        .update_with_renderer(&pose, explicit_renderer)
        .unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    // Bind+bone map p→(9,2,3); inverse explicit R gives(1,-4,3).
    close(output.positions().unwrap()[0], [1., -4., 3.]);
    let before = matrix_bits(palette.matrices().unwrap());

    pose.evaluate(
        &[translation([100., 0., 0.]), translation([f32::MAX, 0., 0.])],
        Affine::IDENTITY,
    )
    .unwrap();
    assert!(
        palette
            .update_with_renderer(&pose, translation([-f32::MAX, 0., 0.]))
            .is_err()
    );
    assert_eq!(matrix_bits(palette.matrices().unwrap()), before);

    let other_skeleton = Skeleton::new(&[None, None]).unwrap();
    let mut other_pose = Pose::new(other_skeleton).unwrap();
    other_pose
        .evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    assert!(
        palette
            .update_with_renderer(&other_pose, explicit_renderer)
            .is_err()
    );
    assert_eq!(matrix_bits(palette.matrices().unwrap()), before);
}

#[test]
fn accepted_near_unit_weight_sum_is_not_silently_normalized() {
    let (skeleton, binding) = identity_binding();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    palette.update(&pose).unwrap();
    let mesh = PreparedSkin::new(
        binding,
        &[[10000., 0., 0.]],
        &[Influences {
            indices: [0, 0, u16::MAX, u16::MAX],
            weights: [1., 0.00005, 0., 0.],
        }],
    )
    .unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    assert_eq!(output.positions().unwrap()[0], [10000.5, 0., 0.]);
}

#[test]
fn singular_weighted_blend_still_has_valid_position_deformation() {
    let skeleton = Skeleton::new(&[None, None, None]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[1, 2], &[Affine::IDENTITY; 2]).unwrap();
    // Both palette matrices are invertible. Their half-weighted sum collapses
    // XY to zero; its singularity affects a future normal policy, not positions.
    let rz180 = rows([
        -1., 0., 0., 0., 0., -1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ]);
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(
        &[Affine::IDENTITY, Affine::IDENTITY, rz180],
        Affine::IDENTITY,
    )
    .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    palette.update(&pose).unwrap();
    let mesh = PreparedSkin::new(
        binding,
        &[[3., -4., 5.], [-10., 7., -2.]],
        &[
            Influences {
                indices: [0, 1, 0, 0],
                weights: [0.5, 0.5, 0., 0.],
            },
            Influences {
                indices: [0, 1, 0, 0],
                weights: [0.5, 0.5, 0., 0.],
            },
        ],
    )
    .unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    close(output.positions().unwrap()[0], [0., 0., 5.]);
    close(output.positions().unwrap()[1], [0., 0., -2.]);
    let before = position_bits(output.positions().unwrap());
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();
    mesh.deform_parallel(&palette, &mut output, &pool).unwrap();
    assert_eq!(position_bits(output.positions().unwrap()), before);
}

#[test]
fn affine_validation_rejects_nonfinite_projective_singular_and_nonunit_inputs() {
    for index in 0..16 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut columns = Affine::IDENTITY.to_cols();
            columns[index] = value;
            assert!(Affine::from_cols(columns).is_err());
        }
    }
    for index in [3, 7, 11] {
        let mut columns = Affine::IDENTITY.to_cols();
        columns[index] = 0.000001;
        assert!(Affine::from_cols(columns).is_err());
    }
    let mut columns = Affine::IDENTITY.to_cols();
    columns[15] = 2.;
    assert!(Affine::from_cols(columns).is_err());
    assert!(Affine::from_trs([0.; 3], [0., 0., 0., 1.], [1., 0., 1.]).is_err());
    for quaternion in [[0.; 4], [0., 0., 0., 2.], [0., f32::NAN, 0., 1.]] {
        assert!(Affine::from_trs([0.; 3], quaternion, [1.; 3]).is_err());
    }
    assert!(
        Affine::IDENTITY
            .transform_point([0., f32::INFINITY, 0.])
            .is_err()
    );
}

#[test]
fn topology_rejects_cycles_bad_parent_indices_and_count_limits() {
    assert!(Skeleton::new(&[]).is_err());
    assert!(Skeleton::new(&[None; 4097]).is_err());
    for parents in [
        vec![Some(0)],
        vec![Some(1), Some(0)],
        vec![Some(1), Some(2), Some(0)],
        vec![None, Some(usize::MAX)],
        vec![Some(1)],
    ] {
        assert!(Skeleton::new(&parents).is_err(), "parents={parents:?}");
    }
}

#[test]
fn binding_and_mesh_counts_indices_and_weights_fail_closed() {
    let (skeleton, binding) = identity_binding();
    assert!(SkinBinding::new(skeleton.clone(), 0, &[], &[]).is_err());
    assert!(SkinBinding::new(skeleton.clone(), usize::MAX, &[1], &[Affine::IDENTITY]).is_err());
    assert!(SkinBinding::new(skeleton.clone(), 0, &[usize::MAX], &[Affine::IDENTITY]).is_err());
    assert!(SkinBinding::new(skeleton.clone(), 0, &[1, 1], &[Affine::IDENTITY]).is_err());
    assert!(SkinBinding::new(skeleton, 0, &[1; 257], &[Affine::IDENTITY; 257]).is_err());
    assert!(PreparedSkin::new(binding.clone(), &[], &[]).is_err());
    assert!(PreparedSkin::new(binding.clone(), &[[0.; 3]], &[]).is_err());
    assert!(PreparedSkin::new(binding.clone(), &[[0., 0., f32::NAN]], &[one()]).is_err());
    for weights in [
        [0.; 4],
        [0.2, 0.2, 0., 0.],
        [0.5, 0.4997, 0., 0.],
        [-0.1, 1., 0.1, 0.],
        [1.01, 0., 0., 0.],
        [f32::NAN, 1., 0., 0.],
        [f32::INFINITY, 0., 0., 0.],
    ] {
        assert!(
            PreparedSkin::new(
                binding.clone(),
                &[[1., 2., 3.]],
                &[Influences {
                    indices: [0; 4],
                    weights
                }],
            )
            .is_err(),
            "weights={weights:?}"
        );
    }
    assert!(
        PreparedSkin::new(
            binding.clone(),
            &[[1., 2., 3.]],
            &[Influences {
                indices: [1, 0, 0, 0],
                weights: [1., 0., 0., 0.]
            }],
        )
        .is_err()
    );
    let positions = vec![[0.; 3]; 50001];
    let influences: Vec<_> = (0..50001).map(|_| one()).collect();
    assert!(PreparedSkin::new(binding, &positions, &influences).is_err());
}

#[test]
fn pose_errors_preserve_the_last_complete_pose() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(
        &[translation([1., 2., 3.]), translation([2., 3., 4.])],
        translation([4., 5., 6.]),
    )
    .unwrap();
    let before = matrix_bits(&[pose.world(0).unwrap(), pose.world(1).unwrap()]);
    assert!(pose.evaluate(&[], Affine::IDENTITY).is_err());
    assert!(
        pose.evaluate(
            &[translation([7., 0., 0.]), translation([f32::MAX, 0., 0.]),],
            translation([f32::MAX, 0., 0.]),
        )
        .is_err()
    );
    // Node0 completed with a new finite matrix before node1 overflowed.
    assert_eq!(
        matrix_bits(&[pose.world(0).unwrap(), pose.world(1).unwrap()]),
        before
    );
    close(
        pose.world(0).unwrap().transform_point([0.; 3]).unwrap(),
        [5., 7., 9.],
    );
    pose.evaluate(
        &[translation([9.; 3]), translation([8.; 3])],
        Affine::IDENTITY,
    )
    .unwrap();
    close(
        pose.world(0).unwrap().transform_point([0.; 3]).unwrap(),
        [9.; 3],
    );
}

#[test]
fn palette_overflow_preserves_the_last_complete_palette() {
    let skeleton = Skeleton::new(&[None, None, None]).unwrap();
    let binding = SkinBinding::new(
        skeleton.clone(),
        0,
        &[1, 2],
        &[Affine::IDENTITY, translation([f32::MAX, 0., 0.])],
    )
    .unwrap();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(
        &[
            Affine::IDENTITY,
            Affine::IDENTITY,
            translation([-f32::MAX, 0., 0.]),
        ],
        Affine::IDENTITY,
    )
    .unwrap();
    let mut palette = SkinPalette::new(binding).unwrap();
    palette.update(&pose).unwrap();
    let before = matrix_bits(palette.matrices().unwrap());
    pose.evaluate(
        &[
            Affine::IDENTITY,
            translation([7., 0., 0.]),
            translation([f32::MAX, 0., 0.]),
        ],
        Affine::IDENTITY,
    )
    .unwrap();
    assert!(palette.update(&pose).is_err());
    assert_eq!(matrix_bits(palette.matrices().unwrap()), before);
}

#[test]
fn unavailable_pose_or_palette_never_fabricates_identity_deformation() {
    let (skeleton, binding) = identity_binding();
    let mut pose = Pose::new(skeleton).unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    assert!(palette.update(&pose).is_err());
    let mesh = PreparedSkin::new(binding.clone(), &[[1., 2., 3.]], &[one()]).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    assert!(mesh.deform_serial(&palette, &mut output).is_err());
    assert!(output.positions().is_err());
    pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    palette.update(&pose).unwrap();
    mesh.deform_serial(&palette, &mut output).unwrap();
    let before = position_bits(output.positions().unwrap());
    let unavailable = SkinPalette::new(binding).unwrap();
    assert!(mesh.deform_serial(&unavailable, &mut output).is_err());
    assert_eq!(position_bits(output.positions().unwrap()), before);
}

#[test]
fn wrong_sized_output_from_the_same_binding_is_rejected_without_writing() {
    let (skeleton, binding) = identity_binding();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    palette.update(&pose).unwrap();
    let small = PreparedSkin::new(binding.clone(), &[[1., 2., 3.]], &[one()]).unwrap();
    let large = PreparedSkin::new(binding, &[[4., 5., 6.], [7., 8., 9.]], &[one(), one()]).unwrap();
    let mut output = SkinOutput::new(&large).unwrap();
    large.deform_serial(&palette, &mut output).unwrap();
    let before = position_bits(output.positions().unwrap());
    assert!(small.deform_serial(&palette, &mut output).is_err());
    assert_eq!(position_bits(output.positions().unwrap()), before);
}

#[test]
fn separately_created_skeletons_and_bindings_cannot_be_mixed() {
    let (skeleton, binding) = identity_binding();
    let other_skeleton = Skeleton::new(&[None, None]).unwrap();
    let mut other_pose = Pose::new(other_skeleton).unwrap();
    other_pose
        .evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    assert!(palette.update(&other_pose).is_err());
    let mut pose = Pose::new(skeleton.clone()).unwrap();
    pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    palette.update(&pose).unwrap();
    let other_binding = SkinBinding::new(skeleton, 0, &[1], &[Affine::IDENTITY]).unwrap();
    let mut other_palette = SkinPalette::new(other_binding.clone()).unwrap();
    other_palette.update(&pose).unwrap();
    let mesh = PreparedSkin::new(binding, &[[1., 2., 3.]], &[one()]).unwrap();
    let other_mesh = PreparedSkin::new(other_binding, &[[4., 5., 6.]], &[one()]).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    assert!(mesh.deform_serial(&other_palette, &mut output).is_err());
    assert!(output.positions().is_err());
    let mut other_output = SkinOutput::new(&other_mesh).unwrap();
    other_mesh
        .deform_serial(&other_palette, &mut other_output)
        .unwrap();
    let before = position_bits(other_output.positions().unwrap());
    assert!(mesh.deform_serial(&palette, &mut other_output).is_err());
    assert_eq!(position_bits(other_output.positions().unwrap()), before);
}

#[test]
fn serial_and_worker_counts_match_bits_for_analytic_rotated_sheared_skin() {
    let skeleton = Skeleton::new(&[None, None, None]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[2, 1], &[Affine::IDENTITY; 2]).unwrap();
    let renderer = rows([
        0., -3., 0., 7., 2., 0., 0., 3., 0., 0., 1., -2., 0., 0., 0., 1.,
    ]);
    let bone_one = rows([
        -1., 0., 0., 4., 0., 0., -3., 1., 0., 2., 0., -2., 0., 0., 0., 1.,
    ]);
    let bone_two = rows([
        1., 0.5, 0., -2., 0., -2., 1., 6., 0.25, 0., 1., 1., 0., 0., 0., 1.,
    ]);
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&[renderer, bone_one, bone_two], Affine::IDENTITY)
        .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    palette.update(&pose).unwrap();
    let positions: Vec<_> = (0..513)
        .map(|i| {
            [
                i as f32 * 0.125 - 20.,
                (i % 7) as f32 - 3.,
                (i % 11) as f32 * 0.5 - 2.,
            ]
        })
        .collect();
    let influences: Vec<_> = (0..positions.len())
        .map(|i| Influences {
            indices: [0, 1, u16::MAX, u16::MAX],
            weights: match i % 3 {
                0 => [0.25, 0.75, 0., 0.],
                1 => [0.5, 0.5, 0., 0.],
                _ => [1., 0., 0., 0.],
            },
        })
        .collect();
    let mesh = PreparedSkin::new(binding, &positions, &influences).unwrap();
    assert_eq!(mesh.vertex_count(), 513);
    let mut serial = SkinOutput::new(&mesh).unwrap();
    mesh.deform_serial(&palette, &mut serial).unwrap();
    for (i, (&point, influence)) in positions.iter().zip(&influences).enumerate() {
        let [x, y, z] = point.map(f64::from);
        // Bone2 and bone1 world transforms, followed by the hand-derived
        // renderer inverse (X,Y,Z)→((Y-3)/2,(7-X)/3,Z+2).
        let b2 = [x + 0.5 * y - 2., -2. * y + z + 6., 0.25 * x + z + 1.];
        let b1 = [4. - x, 1. - 3. * z, -2. + 2. * y];
        let q2 = [(b2[1] - 3.) / 2., (7. - b2[0]) / 3., b2[2] + 2.];
        let q1 = [(b1[1] - 3.) / 2., (7. - b1[0]) / 3., b1[2] + 2.];
        let expected = std::array::from_fn(|axis| {
            f64::from(influence.weights[0]) * q2[axis] + f64::from(influence.weights[1]) * q1[axis]
        });
        close(serial.positions().unwrap()[i], expected);
    }
    let expected_bits = position_bits(serial.positions().unwrap());
    for workers in [1, 2, 4, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .unwrap();
        let mut parallel = SkinOutput::new(&mesh).unwrap();
        for _ in 0..3 {
            mesh.deform_parallel(&palette, &mut parallel, &pool)
                .unwrap();
            assert_eq!(position_bits(parallel.positions().unwrap()), expected_bits);
        }
    }
}

#[test]
fn overflow_reports_minimum_vertex_and_preserves_output_on_all_worker_counts() {
    let (skeleton, binding) = identity_binding();
    let mut pose = Pose::new(skeleton).unwrap();
    pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
        .unwrap();
    let mut palette = SkinPalette::new(binding.clone()).unwrap();
    palette.update(&pose).unwrap();
    let mut positions = vec![[1., 2., 3.]; 513];
    for index in [4, 130, 300, 512] {
        positions[index][0] = f32::MAX;
    }
    let influences: Vec<_> = (0..positions.len()).map(|_| one()).collect();
    let mesh = PreparedSkin::new(binding, &positions, &influences).unwrap();
    let mut serial = SkinOutput::new(&mesh).unwrap();
    mesh.deform_serial(&palette, &mut serial).unwrap();
    let previous_bits = position_bits(serial.positions().unwrap());
    let scale_x_two = Affine::from_trs([0.; 3], [0., 0., 0., 1.], [2., 1., 1.]).unwrap();
    pose.evaluate(&[Affine::IDENTITY, scale_x_two], Affine::IDENTITY)
        .unwrap();
    palette.update(&pose).unwrap();
    assert_eq!(
        mesh.deform_serial(&palette, &mut serial),
        Err(RigError::VertexFailure(4))
    );
    assert_eq!(position_bits(serial.positions().unwrap()), previous_bits);
    for workers in [1, 2, 4, 8] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .unwrap();
        // Preserve a previously successful output, not merely an uninitialized one.
        pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
            .unwrap();
        palette.update(&pose).unwrap();
        let mut output = SkinOutput::new(&mesh).unwrap();
        mesh.deform_parallel(&palette, &mut output, &pool).unwrap();
        pose.evaluate(&[Affine::IDENTITY, scale_x_two], Affine::IDENTITY)
            .unwrap();
        palette.update(&pose).unwrap();
        for _ in 0..2 {
            assert_eq!(
                mesh.deform_parallel(&palette, &mut output, &pool),
                Err(RigError::VertexFailure(4))
            );
            assert_eq!(position_bits(output.positions().unwrap()), previous_bits);
        }
        pose.evaluate(&[Affine::IDENTITY; 2], Affine::IDENTITY)
            .unwrap();
        palette.update(&pose).unwrap();
        mesh.deform_parallel(&palette, &mut output, &pool).unwrap();
        assert_eq!(position_bits(output.positions().unwrap()), previous_bits);
    }
}
