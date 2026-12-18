//! Author-created native fixtures for coherent instance publication.
//! No original geometry, source pose, renderer frame or GPU is involved.
use native_engine::rig::{
    Affine, Influences, MAX_INSTANCE_RENDERERS, PreparedSkin, RigError, RigInstance, Skeleton,
    SkinBinding, SkinOutput,
};
use std::sync::Arc;

fn rows(values: [f32; 16]) -> Affine {
    Affine::from_rows(values).unwrap()
}

fn translation([x, y, z]: [f32; 3]) -> Affine {
    rows([1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z, 0., 0., 0., 1.])
}

fn bits(matrix: Affine) -> [u32; 16] {
    matrix.to_cols().map(f32::to_bits)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RendererSnapshot {
    world: [u32; 16],
    palette: Vec<[u32; 16]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FrameSnapshot {
    revision: u64,
    pose: Vec<[u32; 16]>,
    renderers: Vec<RendererSnapshot>,
}

fn snapshot(instance: &RigInstance) -> FrameSnapshot {
    let frame = instance.frame().unwrap();
    FrameSnapshot {
        revision: frame.revision(),
        pose: (0..instance.node_count())
            .map(|node| bits(frame.pose().world(node).unwrap()))
            .collect(),
        renderers: (0..frame.renderer_count())
            .map(|index| {
                let renderer = frame.renderer(index).unwrap();
                RendererSnapshot {
                    world: bits(renderer.world()),
                    palette: renderer
                        .palette()
                        .matrices()
                        .unwrap()
                        .iter()
                        .copied()
                        .map(bits)
                        .collect(),
                }
            })
            .collect(),
    }
}

fn simple_binding(skeleton: &Arc<Skeleton>) -> Arc<SkinBinding> {
    SkinBinding::new(skeleton.clone(), 0, &[1], &[Affine::IDENTITY]).unwrap()
}

fn instance_with(skeleton: &Arc<Skeleton>, binding: &Arc<SkinBinding>) -> RigInstance {
    RigInstance::new(skeleton.clone(), std::slice::from_ref(binding)).unwrap()
}

fn unit_influence() -> Influences {
    Influences {
        indices: [0, u16::MAX, u16::MAX, u16::MAX],
        weights: [1., 0., 0., 0.],
    }
}

struct OrderedFixture {
    instance: RigInstance,
    local: [Affine; 4],
    placement: Affine,
    renderer_worlds: [Affine; 2],
}

fn ordered_fixture() -> OrderedFixture {
    let skeleton = Skeleton::new(&[None, Some(0), Some(1), Some(0)]).unwrap();
    let a = SkinBinding::new(
        skeleton.clone(),
        0,
        &[2, 1],
        &[translation([1., 0., 1.]), Affine::IDENTITY],
    )
    .unwrap();
    let b = SkinBinding::new(
        skeleton.clone(),
        3,
        &[3, 1],
        &[Affine::IDENTITY, translation([-1., 2., 0.])],
    )
    .unwrap();
    // Supplied renderer order is deliberately B, A; palette order is not DFS.
    let instance = RigInstance::new(skeleton, &[b, a]).unwrap();
    let root = rows([
        0., -1., 0., 3., 1., 0., 0., -2., 0., 0., 2., 1., 0., 0., 0., 1.,
    ]);
    let placement = rows([
        2., 0., 0., 10., 0., 1., 0., -4., 0., 0., -1., 6., 0., 0., 0., 1.,
    ]);
    let world_a = rows([
        2., 0., 0., 4., 0., -1., 0., 3., 0., 0., 1., -2., 0., 0., 0., 1.,
    ]);
    let world_b = rows([
        1., 0., 0., -5., 0., 2., 0., 6., 0., 0., -2., 8., 0., 0., 0., 1.,
    ]);
    OrderedFixture {
        instance,
        local: [
            root,
            translation([1., 2., 3.]),
            translation([-2., 1., 1.]),
            translation([-1., 0., 2.]),
        ],
        placement,
        renderer_worlds: [world_b, world_a],
    }
}

#[test]
fn ordered_renderers_pair_hand_calculated_palettes_with_explicit_world_frames() {
    let mut fixture = ordered_fixture();
    assert_eq!(fixture.instance.node_count(), 4);
    assert_eq!(fixture.instance.renderer_count(), 2);
    assert!(matches!(
        fixture.instance.frame(),
        Err(RigError::NotEvaluated)
    ));
    fixture
        .instance
        .update(&fixture.local, fixture.placement, &fixture.renderer_worlds)
        .unwrap();
    {
        let frame = fixture.instance.frame().unwrap();
        assert_eq!(frame.revision(), 1);
        assert_eq!(frame.renderer_count(), 2);
        // Independently calculated from W0(p)=[16-2y,x-6,5-2z].
        for (node, expected) in [
            [16., -6., 5.],
            [12., -5., -1.],
            [10., -7., -3.],
            [16., -7., 1.],
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                frame
                    .pose()
                    .world(node)
                    .unwrap()
                    .transform_point([0.; 3])
                    .unwrap(),
                expected
            );
        }
        let b = frame.renderer(0).unwrap();
        let a = frame.renderer(1).unwrap();
        assert_eq!(bits(b.world()), bits(fixture.renderer_worlds[0]));
        assert_eq!(bits(a.world()), bits(fixture.renderer_worlds[1]));
        let p = [1., 2., 3.];
        let bp = b.palette().matrices().unwrap();
        let ap = a.palette().matrices().unwrap();
        // B0(p)=[21-2y,(x-13)/2,(7+2z)/2]. B1 uses a different bind.
        assert_eq!(bp[0].transform_point(p).unwrap(), [17., -6., 6.5]);
        assert_eq!(bp[1].transform_point(p).unwrap(), [9., -5.5, 7.5]);
        // A0(p)=[3-y,9-x,-3-2z]; A1(p)=[4-y,8-x,1-2z].
        assert_eq!(ap[0].transform_point(p).unwrap(), [1., 8., -9.]);
        assert_eq!(ap[1].transform_point(p).unwrap(), [2., 7., -5.]);
        assert_eq!(
            b.world()
                .transform_point(bp[0].transform_point(p).unwrap())
                .unwrap(),
            [12., -6., -5.]
        );
        assert_eq!(
            a.world()
                .transform_point(ap[0].transform_point(p).unwrap())
                .unwrap(),
            [6., -5., -11.]
        );
        assert!(matches!(frame.renderer(2), Err(RigError::IndexOutOfBounds)));
        assert!(matches!(
            frame.renderer(usize::MAX),
            Err(RigError::IndexOutOfBounds)
        ));
    }
    fixture.local[2] = translation([0., 1., 1.]);
    fixture.renderer_worlds[0] = rows([
        1., 0., 0., -7., 0., 2., 0., 6., 0., 0., -2., 8., 0., 0., 0., 1.,
    ]);
    fixture.renderer_worlds[1] = rows([
        2., 0., 0., 6., 0., -1., 0., 3., 0., 0., 1., -2., 0., 0., 0., 1.,
    ]);
    fixture
        .instance
        .update(&fixture.local, fixture.placement, &fixture.renderer_worlds)
        .unwrap();
    let frame = fixture.instance.frame().unwrap();
    assert_eq!(frame.revision(), 2);
    let b = frame.renderer(0).unwrap();
    let a = frame.renderer(1).unwrap();
    assert_eq!(bits(b.world()), bits(fixture.renderer_worlds[0]));
    assert_eq!(bits(a.world()), bits(fixture.renderer_worlds[1]));
    assert_eq!(
        b.palette().matrices().unwrap()[0]
            .transform_point([1., 2., 3.])
            .unwrap(),
        [19., -6., 6.5]
    );
    assert_eq!(
        a.palette().matrices().unwrap()[0]
            .transform_point([1., 2., 3.])
            .unwrap(),
        [0., 6., -9.]
    );
}

fn overflow_fixture() -> RigInstance {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let first = simple_binding(&skeleton);
    let last = SkinBinding::new(
        skeleton.clone(),
        0,
        &[1],
        &[translation([f32::MAX, 0., 0.])],
    )
    .unwrap();
    RigInstance::new(skeleton, &[first, last]).unwrap()
}

#[test]
fn last_palette_failure_retains_the_whole_frame_and_allows_recovery() {
    let mut instance = overflow_fixture();
    let a = [Affine::IDENTITY, translation([-f32::MAX, 0., 0.])];
    let b = [Affine::IDENTITY, translation([f32::MAX, 0., 0.])];
    instance
        .update(&a, Affine::IDENTITY, &[Affine::IDENTITY; 2])
        .unwrap();
    let before = snapshot(&instance);
    // Pose and first palette can finish; only the last bind adds MAX+MAX.
    let other_worlds = [translation([7., 0., 0.]), translation([0., 3., 0.])];
    assert!(
        instance
            .update(&b, Affine::IDENTITY, &other_worlds)
            .is_err()
    );
    assert_eq!(snapshot(&instance), before);
    instance
        .update(&a, Affine::IDENTITY, &[Affine::IDENTITY; 2])
        .unwrap();
    let mut recovered = before;
    recovered.revision = 2;
    assert_eq!(snapshot(&instance), recovered);
}

#[test]
fn pose_failure_after_an_earlier_node_keeps_all_published_state() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding = simple_binding(&skeleton);
    let mut instance = RigInstance::new(skeleton, &[binding.clone(), binding]).unwrap();
    instance
        .update(
            &[Affine::IDENTITY; 2],
            translation([2., 3., 4.]),
            &[Affine::IDENTITY, translation([1., 0., 0.])],
        )
        .unwrap();
    let before = snapshot(&instance);
    // Root0 reaches a finite zero translation before root1 overflows.
    assert!(
        instance
            .update(
                &[
                    translation([-f32::MAX, 0., 0.]),
                    translation([f32::MAX, 0., 0.]),
                ],
                translation([f32::MAX, 0., 0.]),
                &[translation([9.; 3]); 2],
            )
            .is_err()
    );
    assert_eq!(snapshot(&instance), before);
}

#[test]
fn failed_first_update_never_exposes_partial_pose_or_identity_palettes() {
    let mut instance = overflow_fixture();
    assert!(
        instance
            .update(
                &[Affine::IDENTITY, translation([f32::MAX, 0., 0.])],
                Affine::IDENTITY,
                &[Affine::IDENTITY; 2],
            )
            .is_err()
    );
    assert!(matches!(instance.frame(), Err(RigError::NotEvaluated)));
    instance
        .update(
            &[Affine::IDENTITY, translation([-f32::MAX, 0., 0.])],
            Affine::IDENTITY,
            &[Affine::IDENTITY; 2],
        )
        .unwrap();
    assert_eq!(instance.frame().unwrap().revision(), 1);
}

#[test]
fn complete_input_counts_and_renderer_limits_are_enforced() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding = simple_binding(&skeleton);
    assert!(matches!(
        RigInstance::new(skeleton.clone(), &[]),
        Err(RigError::Limit("instance renderers"))
    ));
    let too_many = vec![binding.clone(); MAX_INSTANCE_RENDERERS + 1];
    assert!(matches!(
        RigInstance::new(skeleton.clone(), &too_many),
        Err(RigError::Limit("instance renderers"))
    ));
    let maximum = vec![binding.clone(); MAX_INSTANCE_RENDERERS];
    let maximum_instance = RigInstance::new(skeleton.clone(), &maximum).unwrap();
    assert_eq!(maximum_instance.renderer_count(), MAX_INSTANCE_RENDERERS);
    let mut instance = instance_with(&skeleton, &binding);
    assert_eq!(
        instance.update(&[], Affine::IDENTITY, &[Affine::IDENTITY]),
        Err(RigError::CountMismatch)
    );
    assert!(matches!(instance.frame(), Err(RigError::NotEvaluated)));
    instance
        .update(
            &[Affine::IDENTITY; 2],
            Affine::IDENTITY,
            &[Affine::IDENTITY],
        )
        .unwrap();
    let before = snapshot(&instance);
    for (locals, worlds) in [
        (&[Affine::IDENTITY][..], &[Affine::IDENTITY][..]),
        (&[Affine::IDENTITY; 3][..], &[Affine::IDENTITY][..]),
        (&[Affine::IDENTITY; 2][..], &[][..]),
        (&[Affine::IDENTITY; 2][..], &[Affine::IDENTITY; 2][..]),
    ] {
        assert_eq!(
            instance.update(locals, Affine::IDENTITY, worlds),
            Err(RigError::CountMismatch)
        );
        assert_eq!(snapshot(&instance), before);
    }
}

#[test]
fn matching_topology_does_not_authorize_a_different_skeleton_arc() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let another = Skeleton::new(&[None, None]).unwrap();
    let own = simple_binding(&skeleton);
    let foreign = simple_binding(&another);
    assert!(matches!(
        RigInstance::new(skeleton.clone(), &[own.clone(), foreign.clone()]),
        Err(RigError::DifferentSkeleton)
    ));
    assert!(matches!(
        RigInstance::new(skeleton, std::slice::from_ref(&foreign)),
        Err(RigError::DifferentSkeleton)
    ));
    assert!(RigInstance::new(another, std::slice::from_ref(&foreign)).is_ok());
}

#[test]
fn a_reloaded_instance_preserves_existing_prepared_skin_binding_guards() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding = simple_binding(&skeleton);
    let mut old = instance_with(&skeleton, &binding);
    let mesh = PreparedSkin::new(binding, &[[1., 2., 3.]], &[unit_influence()]).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    old.update(
        &[Affine::IDENTITY, translation([2., 0., 0.])],
        Affine::IDENTITY,
        &[Affine::IDENTITY],
    )
    .unwrap();
    {
        let frame = old.frame().unwrap();
        mesh.deform_serial(frame.renderer(0).unwrap().palette(), &mut output)
            .unwrap();
    }
    assert_eq!(output.positions().unwrap(), &[[3., 2., 3.]]);
    let before: Vec<_> = output
        .positions()
        .unwrap()
        .iter()
        .map(|p| p.map(f32::to_bits))
        .collect();
    let reloaded_skeleton = Skeleton::new(&[None, None]).unwrap();
    let reloaded_binding = simple_binding(&reloaded_skeleton);
    let mut reloaded = instance_with(&reloaded_skeleton, &reloaded_binding);
    reloaded
        .update(
            &[Affine::IDENTITY, translation([4., 0., 0.])],
            Affine::IDENTITY,
            &[Affine::IDENTITY],
        )
        .unwrap();
    let new_frame = reloaded.frame().unwrap();
    assert_eq!(
        mesh.deform_serial(new_frame.renderer(0).unwrap().palette(), &mut output),
        Err(RigError::DifferentBinding)
    );
    assert_eq!(
        output
            .positions()
            .unwrap()
            .iter()
            .map(|p| p.map(f32::to_bits))
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn shared_bindings_allow_independent_instances_and_bit_identical_pose_repeats() {
    let skeleton = Skeleton::new(&[None, None]).unwrap();
    let binding = simple_binding(&skeleton);
    let mut a = instance_with(&skeleton, &binding);
    let mut b = instance_with(&skeleton, &binding);
    let mesh = PreparedSkin::new(binding, &[[2., 3., 4.]], &[unit_influence()]).unwrap();
    let mut output = SkinOutput::new(&mesh).unwrap();
    let a_local = [Affine::IDENTITY, translation([1., 0., 0.])];
    let a_world = [translation([5., 0., 0.])];
    a.update(&a_local, Affine::IDENTITY, &a_world).unwrap();
    let a_first = snapshot(&a);
    b.update(
        &[Affine::IDENTITY, translation([2., 0., 0.])],
        translation([0., 7., 0.]),
        &[translation([-4., 1., 0.])],
    )
    .unwrap();
    let b_first = snapshot(&b);
    assert_eq!(snapshot(&a), a_first);
    assert_ne!(a_first.pose, b_first.pose);
    {
        let af = a.frame().unwrap();
        let ar = af.renderer(0).unwrap();
        mesh.deform_serial(ar.palette(), &mut output).unwrap();
        assert_eq!(output.positions().unwrap(), &[[-2., 3., 4.]]);
        assert_eq!(
            ar.world()
                .transform_point(output.positions().unwrap()[0])
                .unwrap(),
            [3., 3., 4.]
        );
        let bf = b.frame().unwrap();
        let br = bf.renderer(0).unwrap();
        // Sharing immutable binding/geometry is intentional, so this succeeds.
        mesh.deform_serial(br.palette(), &mut output).unwrap();
        assert_eq!(output.positions().unwrap(), &[[8., 9., 4.]]);
        assert_eq!(
            br.world()
                .transform_point(output.positions().unwrap()[0])
                .unwrap(),
            [4., 10., 4.]
        );
    }
    let other_local = [Affine::IDENTITY, translation([3., 0., 0.])];
    let other_world = [translation([1., 2., 0.])];
    a.update(&other_local, Affine::IDENTITY, &other_world)
        .unwrap();
    let other_frame = snapshot(&a);
    assert_eq!(snapshot(&b), b_first);
    for repeat in 0..3 {
        a.update(&a_local, Affine::IDENTITY, &a_world).unwrap();
        let mut expected = a_first.clone();
        expected.revision = 3 + repeat * 2;
        assert_eq!(snapshot(&a), expected);
        a.update(&other_local, Affine::IDENTITY, &other_world)
            .unwrap();
        let mut expected = other_frame.clone();
        expected.revision = 4 + repeat * 2;
        assert_eq!(snapshot(&a), expected);
        assert_eq!(snapshot(&b), b_first);
    }
}
