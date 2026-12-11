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
