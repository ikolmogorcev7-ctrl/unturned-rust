mod clip;
mod ground;
mod linked;
mod locomotion;
mod look;
mod rotation;
mod vector;

use super::{fixtures::fixture, *};
use native_assets::cache::character::CacheInput;

const FRAMES: [u16; 2] = [2, 2];

fn checked(input: CacheInput) -> PositionOnlyCharacterCache {
    PositionOnlyCharacterCache::try_new(input).unwrap()
}

fn close(actual: [f32; 3], expected: [f64; 3]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!(
            (f64::from(a) - b).abs() < 5e-5,
            "{actual:?} != {expected:?}"
        );
    }
}

// Scalar f64 equations for the fixture in SOURCE coordinates. This oracle
// neither decodes matrices nor calls the native hierarchy/palette operations.
fn source_world([x, y, z]: [f32; 3], weight_bone_one: f64) -> [f64; 3] {
    let [x, y, z] = [x, y, z].map(f64::from);
    let root = |[x, y, z]: [f64; 3]| [2. + 4. * z, 1. + 3. * y, -3. + 2. * x];
    let bind_zero = [x + 2. * z + 1., 2. * y - 1., y + z + 3.];
    let bind_one = [x, y + 2., z - 1.];
    let left = root([bind_zero[0] - 1., bind_zero[1] + 2., bind_zero[2] + 1.]);
    let right = root([bind_one[0] + 1., bind_one[2] - 3., 2. * bind_one[1] + 2.]);
    std::array::from_fn(|i| left[i] * weight_bone_one + right[i] * (1. - weight_bone_one))
}

#[test]
fn ordered_bind_and_noncommuting_ancestor_transform_match_independent_local_and_placement() {
    let input = fixture();
    let cache = checked(input.clone());
    let generation = *cache.generation();
    preflight(&cache, &FRAMES).unwrap();
    let mut budget = Budget::default();
    let definition =
        NativeRigDefinition::new(&cache, &FRAMES, Origin::Serialized, &mut budget).unwrap();
    let mut candidate = Candidate::new(&definition, &mut budget).unwrap();
    candidate.deform(&definition).unwrap();
    let frame = candidate.instance.frame().unwrap();
    for (i, source) in input.skins.iter().enumerate() {
        let output = candidate.outputs[i].positions().unwrap();
        let active = if i == 0 { [0.25, 0., 0.5] } else { [0.25; 3] };
        for (j, point) in output.iter().enumerate() {
            let [x, y, z] = source_world(source.positions_bits[j].map(f32::from_bits), active[j]);
            close(*point, [x - 7., y + 2., -(z - 5.)]);
            let placed = frame
                .renderer(i)
                .unwrap()
                .world()
                .transform_point(*point)
                .unwrap();
            close(placed, [x, y, -z]);
        }
        let mesh = &definition.meshes[i];
        assert_eq!(mesh.triangles, [2, 1, 0, 2, 1, 0]);
        let source = &cache.data().skins[i];
        let ranges: Vec<_> = source
            .submeshes
            .iter()
            .map(|s| {
                &mesh.triangles[s.output_start as usize..(s.output_start + s.output_count) as usize]
            })
            .collect();
        assert_eq!(ranges, [&[2, 1, 0][..], &[][..], &[2, 1, 0][..]]);
    }
    assert!(input == *cache.data());
    assert_eq!(&generation, cache.generation());
}

#[test]
fn each_skin_deforms_in_its_own_caller_selected_frame() {
    let cache = checked(fixture());
    let frames = [2, 3];
    preflight(&cache, &frames).unwrap();
    let mut budget = Budget::default();
    let definition =
        NativeRigDefinition::new(&cache, &frames, Origin::Serialized, &mut budget).unwrap();
    let mut candidate = Candidate::new(&definition, &mut budget).unwrap();
    candidate.deform(&definition).unwrap();
    let frame = candidate.instance.frame().unwrap();

    // Both meshes' first vertex has the same source-space world result:
    // 0.25 * [38,16,11] + 0.75 * [42,-2,1] = [41,2.5,3.5].
    // Frame 2 translates by [7,-2,5]. Frame 3 maps source [x,y,z]
    // to [2+4z,1+3y,-3+2x]. Invert each by hand, then reflect z.
    let expected_local = [[34., 4.5, 1.5], [3.25, 0.5, -9.75]];
    for (i, expected) in expected_local.into_iter().enumerate() {
        let local = candidate.outputs[i].positions().unwrap()[0];
        close(local, expected);
        let placed = frame
            .renderer(i)
            .unwrap()
            .world()
            .transform_point(local)
            .unwrap();
        close(placed, [41., 2.5, -3.5]);
    }
}

#[test]
fn padding_and_authored_signed_zero_and_duplicates_preserve_exact_bits() {
    let negative = (-0.0_f32).to_bits();
    let weights = [negative, 1_f32.to_bits()];
    let padded = influence(&weights, &[1, 0]).unwrap();
    assert_eq!(padded.indices, [1, 0, 0, 0]);
    assert_eq!(
        padded.weights.map(f32::to_bits),
        [negative, 1_f32.to_bits(), 0, 0]
    );
    let weights = [0.125_f32, 0.125, 0.75, -0.].map(f32::to_bits);
    let four = influence(&weights, &[0, 0, 1, 1]).unwrap();
    assert_eq!(four.indices, [0, 0, 1, 1]);
    assert_eq!(four.weights.map(f32::to_bits), weights);
    assert!(influence(&[1_f32.to_bits(), 0], &[0, u32::MAX]).is_err());
}

#[test]
fn cache_rejects_bad_graph_zero_slot_weights_and_ranges_before_native_entry() {
    for mutate in [
        (|d: &mut CacheInput| d.skins[0].palette_nodes[0] = 4) as fn(&mut CacheInput),
        |d| d.nodes[3].parent = Some(0),
        |d| d.skins[0].weight_bits[0] = f32::NAN.to_bits(),
        |d| d.skins[0].palette_slots[3] = 2,
        |d| d.skins[0].submeshes[1].output_start = 0,
    ] {
        let mut input = fixture();
        mutate(&mut input);
        assert!(PositionOnlyCharacterCache::try_new(input).is_err());
    }
}

#[test]
fn frame_selection_and_native_singularities_fail_borrowed_preflight() {
    let cache = checked(fixture());
    for invalid in [&[][..], &[2], &[0, 4], &[0, 0, 0]] {
        assert!(preflight(&cache, invalid).is_err());
    }
    let mut input = fixture();
    input.nodes[3].scale_bits[1] = 0;
    assert!(
        preflight(&checked(input), &FRAMES)
            .unwrap_err()
            .contains("local transform")
    );
    let mut input = fixture();
    input.skins[1].bind_rows_bits[1][0] = 0;
    assert!(
        preflight(&checked(input), &FRAMES)
            .unwrap_err()
            .contains("bind transform")
    );
}

fn identity_fixture() -> CacheInput {
    let mut data = fixture();
    for node in &mut data.nodes {
        node.rotation_bits = [0, 0, 0, 1_f32.to_bits()];
        node.scale_bits = [1_f32.to_bits(); 3];
        node.translation_bits = [0; 3];
    }
    let identity = [
        1_f32, 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    for mesh in &mut data.skins {
        mesh.bind_rows_bits.fill(identity.map(f32::to_bits));
    }
    data
}

#[test]
fn last_vertex_failure_publishes_neither_the_first_skin_nor_the_rig() {
    let mut data = identity_fixture();
    data.skins[1].bind_rows_bits[0][0] = 1e35_f32.to_bits();
    data.skins[1].positions_bits[2][0] = 1e5_f32.to_bits();
    let cache = checked(data);
    preflight(&cache, &FRAMES).unwrap();
    let mut budget = Budget::default();
    let definition =
        NativeRigDefinition::new(&cache, &FRAMES, Origin::Serialized, &mut budget).unwrap();
    let mut candidate = Candidate::new(&definition, &mut budget).unwrap();
    let error = candidate.deform(&definition).unwrap_err();
    assert!(
        error.contains("deformation skin 1") && error.contains("VertexFailure(2)"),
        "{error}"
    );
    assert_eq!(
        candidate.instance.frame().unwrap_err(),
        RigError::NotEvaluated
    );
    assert_eq!(
        candidate.outputs[0].positions().unwrap_err(),
        RigError::NotEvaluated
    );
    assert_eq!(
        candidate.outputs[1].positions().unwrap_err(),
        RigError::NotEvaluated
    );
    assert_eq!(evaluate(&cache, &FRAMES).unwrap_err(), error);
    // Selecting the first mesh must still wait for the failing last deformation.
    assert_eq!(select_for_capture(&cache, &FRAMES, 0).unwrap_err(), error);
}

#[test]
fn capture_loads_the_exact_generation_and_pairs_selected_topology_pose_and_identity() {
    let mut input = fixture();
    input.skins[1].triangle_indices = vec![0, 1, 2, 0, 1, 2];
    let cache = checked(input);
    let file = tempfile::NamedTempFile::new().unwrap();
    native_assets::cache::character::write_to(&cache, file.as_file()).unwrap();

    let frames = "2,3".parse().unwrap();
    let generation = *cache.generation();
    let capture =
        |key, ordinal| crate::character_cpu::prepare_capture(file.path(), frames, key, ordinal);
    let mut wrong = generation;
    wrong[31] ^= 1;
    assert!(capture(wrong, 0).is_err());
    assert!(capture(generation, 2).unwrap_err().contains("ordinal"));

    for (i, expected) in [[34., 4.5, 1.5], [3.25, 0.5, -9.75]]
        .into_iter()
        .enumerate()
    {
        let mut result = capture(generation, i).unwrap();
        let source = &cache.data().skins[i];
        assert_eq!(result.generation, generation);
        assert_eq!(
            (
                result.skin_ordinal,
                result.skin_count,
                result.revision().unwrap()
            ),
            (i, 2, 1)
        );
        assert_eq!(result.frame_nodes, [2, 3]);
        assert_eq!(result.renderer_node, source.renderer_node);
        assert_eq!(result.root_bone_node, source.root_bone_node);
        assert_eq!(result.renderer_identity, source.renderer);
        assert_eq!(result.mesh_identity, source.mesh);
        assert_eq!(
            result.take_indices(),
            [[2, 1, 0, 2, 1, 0], [0, 2, 1, 0, 2, 1]][i]
        );
        let point = result.positions().unwrap()[0];
        close(point, expected);
        close(
            result.world.transform_point(point).unwrap(),
            [41., 2.5, -3.5],
        );
    }
}

#[test]
fn pose_or_palette_overflow_returns_only_a_stage_error() {
    let mut data = identity_fixture();
    data.nodes[0].parent = Some(1);
    for n in &mut data.nodes {
        n.scale_bits = [1e6_f32.to_bits(); 3];
    }
    let error = evaluate(&checked(data), &FRAMES).unwrap_err();
    assert!(error.contains("instance update"), "{error}");
    let mut data = identity_fixture();
    data.nodes[1].scale_bits[0] = 1e6_f32.to_bits();
    data.skins[1].bind_rows_bits[0][0] = 1e35_f32.to_bits();
    let error = evaluate(&checked(data), &FRAMES).unwrap_err();
    assert!(error.contains("instance update"), "{error}");
}

#[test]
fn independent_calls_have_local_revision_one_and_deterministic_metadata() {
    let cache = checked(fixture());
    let run = |frames| {
        let result = evaluate(&cache, frames).unwrap();
        assert_eq!(result.local_instance_revision, 1);
        assert!(result.memory.bridge_cumulative_requested_bytes > 0);
        assert!(
            result.memory.bridge_cumulative_capacity_bytes
                >= result.memory.bridge_cumulative_requested_bytes
        );
        serde_json::to_value(result).unwrap()
    };
    let first = run(&FRAMES);
    assert_eq!(first, run(&FRAMES));
    assert_ne!(first, run(&[3, 0]));
    let mut one = fixture();
    one.skins.truncate(1);
    let result = evaluate(&checked(one), &[2]).unwrap();
    assert_eq!(result.skin_count, 1);
    assert_eq!(result.skins[0].padding_pairs, 6);
}

#[test]
fn world_mesh_is_relative_to_the_sole_root_before_f32_composition() {
    let mut data = identity_fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].translation_bits = [1e6_f32, -1e6, 1e6].map(f32::to_bits);
    data.nodes[3].rotation_bits = [0_f32, 1., 0., 0.].map(f32::to_bits);
    for node in &mut data.nodes[..2] {
        node.translation_bits = [0.015625_f32, 0.25, 0.5].map(f32::to_bits);
    }
    let cache = checked(data);
    for ordinal in 0..2 {
        let mesh = select_for_world(&cache, 3, ordinal, None).unwrap();
        assert_eq!(mesh.world.to_cols(), Affine::IDENTITY.to_cols());
        assert_eq!(mesh.frame_nodes, [3, 3]);
        for (src, dst) in cache.data().skins[ordinal]
            .positions_bits
            .iter()
            .zip(mesh.positions().unwrap())
        {
            let [x, y, z] = src.map(f32::from_bits);
            assert_eq!(*dst, [x + 0.015625, y + 0.25, -z - 0.5]);
        }
    }
    assert!(select_for_world(&cache, 0, 0, None).is_err());
    assert!(select_for_world(&cache, 4, 0, None).is_err());
    assert!(select_for_world(&cache, 3, 2, None).is_err());
}

#[test]
fn world_preview_rejects_forests_scaled_roots_and_a_bad_unselected_skin() {
    let mut data = identity_fixture();
    assert!(
        select_for_world(&checked(data.clone()), 3, 0, None)
            .unwrap_err()
            .contains("sole")
    );
    data.nodes[2].parent = Some(3);
    data.nodes[3].scale_bits[1] = 2_f32.to_bits();
    assert!(
        select_for_world(&checked(data.clone()), 3, 0, None)
            .unwrap_err()
            .contains("unit-scale")
    );
    data.nodes[3].scale_bits[1] = 1_f32.to_bits();
    data.skins[1].bind_rows_bits[0][0] = 1e35_f32.to_bits();
    data.skins[1].positions_bits[2][0] = 1e5_f32.to_bits();
    assert!(
        select_for_world(&checked(data), 3, 0, None)
            .unwrap_err()
            .contains("deformation skin 1")
    );
}

#[test]
fn repeated_root_relative_samples_leave_rest_data_and_indices_intact() {
    let mut data = identity_fixture();
    data.nodes[2].parent = Some(3);
    data.nodes[3].translation_bits = [16384_f32, 0., -2048.].map(f32::to_bits);
    let cache = checked(data.clone());
    let mut budget = Budget::default();
    let mut def =
        NativeRigDefinition::new(&cache, &[3, 3], Origin::PlayerRoot(3), &mut budget).unwrap();
    let mut candidate = Candidate::new(&def, &mut budget).unwrap();
    let indices = def
        .meshes
        .iter()
        .map(|m| m.triangles.as_ptr())
        .collect::<Vec<_>>();
    let mut samples = Vec::new();
    let rest = def.locals[1];
    let moved = Affine::from_trs([0., 4., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
    for (i, sample) in [rest, moved, moved, rest].into_iter().enumerate() {
        def.locals[1] = sample;
        candidate.deform(&def).unwrap();
        let frame = candidate.instance.frame().unwrap();
        assert_eq!(frame.revision(), i as u64 + 1);
        for (slot, mesh) in def.meshes.iter().enumerate() {
            assert_eq!(frame.renderer(slot).unwrap().world(), Affine::IDENTITY);
            assert_eq!(mesh.triangles.as_ptr(), indices[slot]);
            assert_eq!(mesh.triangles, [2, 1, 0, 2, 1, 0]);
        }
        let positions: Vec<_> = candidate
            .outputs
            .iter()
            .map(|output| {
                output
                    .positions()
                    .unwrap()
                    .iter()
                    .map(|v| v.map(f32::to_bits))
                    .collect::<Vec<_>>()
            })
            .collect();
        samples.push(positions);
    }
    // Both first vertices have 1/4 weight on node 1. Its +4 Y contributes +1.
    for (before, after) in samples[0].iter().zip(&samples[1]) {
        let mut expected = before[0].map(f32::from_bits);
        expected[1] += 1.;
        assert_eq!(after[0], expected.map(f32::to_bits));
    }
    assert_eq!(samples[1], samples[2]);
    assert_eq!(samples[0], samples[3]);
    assert!(cache.data() == &data);
}

#[test]
fn moving_selected_node_and_parent_are_resampled_with_the_vertices() {
    let cache = checked(identity_fixture());
    let mut budget = Budget::default();
    let mut def =
        NativeRigDefinition::new(&cache, &[1, 0], Origin::Serialized, &mut budget).unwrap();
    let mut candidate = Candidate::new(&def, &mut budget).unwrap();
    for shift in [0., 4., -8., 0.] {
        let translation = |y| Affine::from_trs([0., y, 0.], [0., 0., 0., 1.], [1.; 3]).unwrap();
        def.locals[3] = translation(2. * shift);
        def.locals[1] = translation(shift);
        candidate.deform(&def).unwrap();
        let frame = candidate.instance.frame().unwrap();
        for (index, relative) in [-0.75, 0.25].into_iter().enumerate() {
            let world = frame.renderer(index).unwrap().world();
            assert_eq!(
                world,
                translation(if index == 0 { 3. * shift } else { 2. * shift })
            );
            // First vertex uses 25% of node 1. Its frame can follow node 1 or node 0.
            let local = candidate.outputs[index].positions().unwrap()[0];
            let y = f32::from_bits(cache.data().skins[index].positions_bits[0][1]);
            assert_eq!(local[1], y + relative * shift);
            assert_eq!(world.transform_point(local).unwrap()[1], y + 2.25 * shift);
        }
    }
}

fn world_fixture() -> CacheInput {
    let mut data = identity_fixture();
    data.nodes[2].parent = Some(3);
    data
}

fn moving(data: CacheInput, ordinal: usize, swing: &str) -> CaptureMesh {
    select_for_world(&checked(data), 3, ordinal, Some(swing.parse().unwrap())).unwrap()
}

#[test]
fn world_swing_samples_camera_time_without_accumulating_transforms_or_retries() {
    for slot in 0..2 {
        let mut mesh = moving(world_fixture(), slot, "1,z,90,4");
        let rest = mesh.positions().unwrap().to_vec();
        let indices = mesh.take_indices();
        assert_eq!(indices.len(), 6);
        mesh.sample_pose(0, 0.875).unwrap();
        assert_eq!(mesh.revision().unwrap(), 1);
        assert_eq!(mesh.positions().unwrap(), rest);
        // Previous completed tick is 1. At alpha=0.5 the normalized time is 3/8.
        mesh.sample_pose(2, 0.5).unwrap();
        assert_eq!(mesh.pose_sample().unwrap()["angle_degrees"], 28.4765625);
        let partial = mesh.positions().unwrap().to_vec();
        mesh.sample_pose(2, 0.5).unwrap();
        assert_eq!(mesh.revision().unwrap(), 2);
        assert_eq!(mesh.pose_sample().unwrap()["reused_samples"], 2);
        assert_eq!(mesh.positions().unwrap(), partial);

        // Skip a sample, reach the peak. The first point on each mesh is
        // 1/4 on the rotating joint. Its native [1,2,-3] becomes [-2,1,-3].
        mesh.sample_pose(4, 1.).unwrap();
        assert_eq!(mesh.revision().unwrap(), 3);
        close(mesh.positions().unwrap()[0], [0.25, 1.75, -3.]);
        mesh.sample_pose(5, 0.).unwrap();
        assert_eq!(mesh.revision().unwrap(), 3);
        mesh.sample_pose(8, 1.).unwrap();
        assert_eq!(mesh.revision().unwrap(), 4);
        assert_eq!(mesh.positions().unwrap(), rest);
        mesh.sample_pose(u64::MAX - 3, 1.).unwrap();
        close(mesh.positions().unwrap()[0], [0.25, 1.75, -3.]);
        assert!(mesh.take_indices().is_empty());
        assert_eq!(mesh.world, Affine::IDENTITY);
        let MeshOutput::Moving(swing) = &mesh.output else {
            panic!("missing runtime")
        };
        assert_eq!(swing.candidate.outputs.len(), 2);
        for output in &swing.candidate.outputs {
            close(output.positions().unwrap()[0], [0.25, 1.75, -3.]);
        }
    }
}

#[test]
fn native_rotation_precedes_signed_scale_and_preserves_authored_orientation_and_pivot() {
    let mut data = world_fixture();
    data.nodes[1].scale_bits = [-2_f32, 3., 1.].map(f32::to_bits);
    data.nodes[1].translation_bits = [4_f32, 2., 1.].map(f32::to_bits);
    // Source half-turn about X preserves X and negates Y,Z.
    data.nodes[1].rotation_bits = [1_f32, 0., 0., 0.].map(f32::to_bits);
    data.skins[0].weight_bits[0..2].copy_from_slice(&[1_f32.to_bits(), 0]);
    let mut mesh = moving(data, 0, "1,z,-90,1");
    let rest = mesh.positions().unwrap().to_vec();
    close(rest[0], [2., -4., 2.]);
    mesh.sample_pose(1, 1.).unwrap();
    // S*p = [-2,6,-3], Rz(-90) = [6,2,-3], Rx(180) then T.
    close(mesh.positions().unwrap()[0], [10., 0., 2.]);
    mesh.sample_pose(2, 1.).unwrap();
    assert_eq!(mesh.positions().unwrap(), rest);
}

#[test]
fn pose_error_in_unselected_last_vertex_preserves_visible_pose_time_and_retry() {
    let mut data = world_fixture();
    // Each component fits at rest. The second row after a 45 degree turn
    // combines both components, overflowing only on the last vertex of slot 1.
    let other = &mut data.skins[1];
    other.bind_rows_bits[0][0] = 1e33_f32.to_bits();
    other.bind_rows_bits[0][4] = 1e33_f32.to_bits();
    other.positions_bits[2] = [2.6e5_f32, 0., 0.].map(f32::to_bits);
    other.weight_bits[8..].copy_from_slice(&[1_f32.to_bits(), 0, 0, 0]);
    let mut mesh = moving(data, 0, "1,z,90,2");
    let before = mesh.positions().unwrap().to_vec();
    let report = mesh.pose_sample();
    for _ in 0..2 {
        let err = mesh.sample_pose(1, 1.).unwrap_err();
        assert!(
            err.contains("deformation skin 1") && err.contains("VertexFailure(2)"),
            "{err}"
        );
        assert_eq!(mesh.revision().unwrap(), 1);
        assert_eq!(mesh.positions().unwrap(), before);
        assert_eq!(mesh.pose_sample(), report);
    }
    mesh.sample_pose(2, 1.).unwrap();
    assert_eq!(mesh.revision().unwrap(), 2);
    close(mesh.positions().unwrap()[0], [0.25, 1.75, -3.]);
    for alpha in [f32::NAN, -0.5, 1.1] {
        assert!(mesh.sample_pose(3, alpha).is_err());
    }
    assert_eq!(mesh.revision().unwrap(), 2);
    assert_eq!(mesh.pose_sample().unwrap()["completed_ticks"], 2);
}

#[test]
fn static_world_retains_a_single_output_and_no_swing_metadata() {
    let mut mesh = select_for_world(&checked(world_fixture()), 3, 1, None).unwrap();
    let ptr = mesh.positions().unwrap().as_ptr();
    mesh.sample_pose(400, 0.25).unwrap();
    assert_eq!(mesh.positions().unwrap().as_ptr(), ptr);
    assert_eq!(mesh.revision().unwrap(), 1);
    assert!(mesh.pose_sample().is_none());
}

#[test]
fn bind_normals_follow_weights_without_translation_or_pose_accumulation() {
    for slot in 0..2 {
        let mut data = world_fixture();
        data.nodes[0].translation_bits = [4., -7., 2.].map(f32::to_bits);
        let source = &mut data.skins[slot];
        source.positions_bits = [[0., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
            .map(|v| v.map(f32::to_bits))
            .to_vec();
        let mut mesh = moving(data, slot, "1,z,90,4");
        let storage = mesh.normals().as_ptr();
        assert_eq!(mesh.normals(), &[[127, 0, 0, 0]; 3]);
        for tick in [4, 4, 8] {
            mesh.sample_pose(tick, 1.).unwrap();
            let revision = mesh.revision().unwrap();
            mesh.update_normals().unwrap();
            assert_eq!(mesh.revision().unwrap(), revision);
            assert_eq!(storage, mesh.normals().as_ptr());
            if tick == 4 {
                assert_eq!(mesh.normals()[0], [120, 40, 0, 0]);
                if slot == 0 {
                    assert_eq!(mesh.normals()[2], [90, 90, 0, 0]);
                }
            } else {
                assert_eq!(mesh.normals(), &[[127, 0, 0, 0]; 3]);
            }
        }
    }
}

#[test]
fn bind_normals_respect_split_corners_and_source_handedness() {
    let mut data = world_fixture();
    let s = &mut data.skins[0];
    s.positions_bits = [
        [0., 0., 0.],
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
    ]
    .map(|v| v.map(f32::to_bits))
    .to_vec();
    s.weight_bits = s.weight_bits.repeat(2);
    s.palette_slots = s.palette_slots.repeat(2);
    s.source_index_count = 6;
    s.triangle_indices = vec![0, 1, 2, 3, 4, 5];
    s.submeshes[2].first_byte = 6;
    s.submeshes[2].first_vertex = 3;
    let mesh = moving(data, 0, "1,z,90,4");
    assert_eq!(&mesh.normals()[..3], &[[0, 0, -127, 0]; 3]);
    assert_eq!(&mesh.normals()[3..], &[[127, 0, 0, 0]; 3]);
}

#[test]
fn degenerate_rest_faces_request_the_geometric_fallback() {
    let mut data = world_fixture();
    data.skins[0].positions_bits.fill([0; 3]);
    let mesh = moving(data, 0, "1,z,90,4");
    assert_eq!(mesh.normals(), &[[0; 4]; 3]);
}
