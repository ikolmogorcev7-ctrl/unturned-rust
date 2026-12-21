use super::*;

fn instance() -> RigInstance {
    let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[1, 0], &[Affine::IDENTITY; 2]).unwrap();
    RigInstance::new(skeleton, &[binding]).unwrap()
}

fn storage(instance: &RigInstance) -> Vec<(usize, usize, usize)> {
    let mut buffers = Vec::new();
    for state in [&instance.published, &instance.pending] {
        buffers.push((
            state.pose.world.as_ptr() as usize,
            state.pose.world.len(),
            state.pose.world.capacity(),
        ));
        buffers.push((
            state.pose.scratch.as_ptr() as usize,
            state.pose.scratch.len(),
            state.pose.scratch.capacity(),
        ));
        buffers.push((
            state.palettes.as_ptr() as usize,
            state.palettes.len(),
            state.palettes.capacity(),
        ));
        buffers.push((
            state.renderer_worlds.as_ptr() as usize,
            state.renderer_worlds.len(),
            state.renderer_worlds.capacity(),
        ));
        for palette in &state.palettes {
            buffers.push((
                palette.matrices.as_ptr() as usize,
                palette.matrices.len(),
                palette.matrices.capacity(),
            ));
            buffers.push((
                palette.scratch.as_ptr() as usize,
                palette.scratch.len(),
                palette.scratch.capacity(),
            ));
        }
    }
    buffers.sort_unstable();
    buffers
}

fn published_bits(instance: &RigInstance) -> Vec<[u32; 16]> {
    let state = &instance.published;
    state
        .pose
        .world
        .iter()
        .chain(&state.renderer_worlds)
        .chain(state.palettes.iter().flat_map(|palette| &palette.matrices))
        .map(|matrix| matrix.to_cols().map(f32::to_bits))
        .collect()
}

#[test]
fn instance_owned_buffers_retain_addresses_lengths_and_capacities() {
    let mut instance = instance();
    let allocated = storage(&instance);
    for update in 0..96 {
        let local = Affine::from_trs(
            [update as f32 * 0.125, -2.0, 3.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
        )
        .unwrap();
        instance
            .update(&[local, Affine::IDENTITY], Affine::IDENTITY, &[local])
            .unwrap();
        assert_eq!(storage(&instance), allocated);
    }
    assert_eq!(instance.frame().unwrap().revision(), 96);
}

#[test]
fn exhausted_instance_revision_rejects_before_mutating_either_state() {
    let mut instance = instance();
    instance
        .update(
            &[Affine::IDENTITY; 2],
            Affine::IDENTITY,
            &[Affine::IDENTITY],
        )
        .unwrap();
    instance.revision = u64::MAX;
    let before = published_bits(&instance);
    let pending_before: Vec<_> = instance
        .pending
        .pose
        .world
        .iter()
        .map(|matrix| matrix.to_cols().map(f32::to_bits))
        .collect();
    let different = Affine::from_trs([7., 8., 9.], [0., 0., 0., 1.], [1.; 3]).unwrap();
    assert_eq!(
        instance.update(&[different; 2], different, &[different]),
        Err(RigError::Limit("rig instance revisions"))
    );
    assert_eq!(published_bits(&instance), before);
    assert_eq!(instance.frame().unwrap().revision(), u64::MAX);
    assert_eq!(
        instance
            .pending
            .pose
            .world
            .iter()
            .map(|matrix| matrix.to_cols().map(f32::to_bits))
            .collect::<Vec<_>>(),
        pending_before
    );
}

fn point(binding: Arc<SkinBinding>) -> PreparedSkin {
    let weights = super::super::Influences {
        indices: [0; 4],
        weights: [1., 0., 0., 0.],
    };
    PreparedSkin::new(binding, &[[1., 2., 3.]], &[weights]).unwrap()
}

#[test]
fn skinned_updates_reuse_both_buffers_and_reject_mismatched_targets() {
    let mut rig = instance();
    let binding = rig.published.palettes[0].binding.clone();
    let mesh = point(binding.clone());
    let other = point(
        SkinBinding::new(binding.skeleton.clone(), 0, &[1, 0], &[Affine::IDENTITY; 2]).unwrap(),
    );
    let mut outputs = [SkinOutput::new(&mesh).unwrap()];
    let mut foreign = [SkinOutput::new(&other).unwrap()];
    let buffers = storage(&rig);
    let mut addresses = [std::ptr::null(); 2];
    let world = [Affine::IDENTITY];
    for i in 0..96 {
        let local = Affine::from_trs([i as f32, 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
        rig.update_skinned(
            &[Affine::IDENTITY, local],
            world[0],
            RendererFrames::Worlds(&world),
            &[&mesh],
            &mut outputs,
            None,
        )
        .unwrap();
        let visible = outputs[0].positions().unwrap();
        assert_eq!(visible[0], [1. + i as f32, 2., 3.]);
        if i < 2 {
            addresses[i] = visible.as_ptr();
        }
        assert_eq!(visible.as_ptr(), addresses[i % 2]);
        assert_eq!(storage(&rig), buffers);
    }
    assert_ne!(addresses[0], addresses[1]);

    let before = published_bits(&rig);
    let mut update = |meshes: &[&PreparedSkin], targets: &mut [SkinOutput]| {
        rig.update_skinned(
            &[world[0]; 2],
            world[0],
            RendererFrames::Worlds(&world),
            meshes,
            targets,
            None,
        )
    };
    let count = SkinUpdateError::Rig(RigError::CountMismatch);
    assert_eq!(update(&[], &mut outputs), Err(count.clone()));
    assert_eq!(update(&[&mesh], &mut []), Err(count));
    let wrong = SkinUpdateError::Skin {
        index: 0,
        error: RigError::DifferentBinding,
    };
    assert_eq!(update(&[&other], &mut outputs), Err(wrong.clone()));
    assert_eq!(update(&[&mesh], &mut foreign), Err(wrong));
    assert_eq!(published_bits(&rig), before);
    assert_eq!(rig.frame().unwrap().revision(), 96);
    assert_eq!(foreign[0].positions().unwrap_err(), RigError::NotEvaluated);
    assert_eq!(outputs[0].positions().unwrap(), &[[96., 2., 3.]]);

    let bad_node = rig.update_skinned(
        &[world[0]; 2],
        world[0],
        RendererFrames::Nodes(&[2]),
        &[&mesh],
        &mut outputs,
        None,
    );
    assert_eq!(
        bad_node,
        Err(SkinUpdateError::Rig(RigError::IndexOutOfBounds))
    );
    assert_eq!(rig.frame().unwrap().revision(), 96);
    assert_eq!(published_bits(&rig), before);
    assert_eq!(outputs[0].positions().unwrap(), &[[96., 2., 3.]]);

    rig.revision = u64::MAX;
    let err = rig.update_skinned(
        &[world[0]; 2],
        world[0],
        RendererFrames::Worlds(&world),
        &[&mesh],
        &mut outputs,
        None,
    );
    assert_eq!(
        err,
        Err(SkinUpdateError::Rig(RigError::Limit(
            "rig instance revisions"
        )))
    );
    assert_eq!(rig.frame().unwrap().revision(), u64::MAX);
    assert_eq!(published_bits(&rig), before);
    assert_eq!(outputs[0].positions().unwrap(), &[[96., 2., 3.]]);
}
