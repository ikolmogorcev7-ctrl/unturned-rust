use super::*;

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "synthetic.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [class_id as u8; 32],
    }
}

fn identity_rows() -> [u32; 16] {
    [
        1.0f32.to_bits(),
        0,
        0,
        0,
        0,
        1.0f32.to_bits(),
        0,
        0,
        0,
        0,
        1.0f32.to_bits(),
        0,
        (-0.0f32).to_bits(),
        0,
        0,
        1.0f32.to_bits(),
    ]
}

pub(super) fn fixture(dimension: u8) -> CacheInput {
    let node = |ordinal: i64, parent| NodeInput {
        transform: identity(-10 - ordinal * 2, 4),
        owner: identity(11 + ordinal * 2, 1),
        parent,
        translation_bits: [(-0.0f32).to_bits(), 2.0f32.to_bits(), 0],
        rotation_bits: [0, (-0.0f32).to_bits(), 0, 1.0f32.to_bits()],
        scale_bits: [1.0f32.to_bits(); 3],
    };
    let mut weights = vec![0.25f32.to_bits(), 0.75f32.to_bits()];
    let mut slots = vec![1, 0];
    if dimension == 4 {
        weights.extend([0, (-0.0f32).to_bits()]);
        slots.extend([0, 1]);
    }
    CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "bundles/synthetic.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        // A later parent and an independent root are both intentional.
        nodes: vec![node(0, Some(1)), node(1, None), node(2, None)],
        skins: vec![SkinInput {
            renderer: identity(100, 137),
            mesh: identity(101, 43),
            renderer_node: 0,
            root_bone_node: 2,
            palette_nodes: vec![2, 0],
            bind_rows_bits: vec![identity_rows(), identity_rows()],
            positions_bits: vec![
                [(-0.0f32).to_bits(), 0, 0],
                [1.0f32.to_bits(), 0, 0],
                [0, 1.0f32.to_bits(), 0],
            ],
            influence_dimension: dimension,
            weight_bits: weights.repeat(3),
            palette_slots: slots.repeat(3),
            source_index_count: 3,
            triangle_indices: vec![2, 0, 1],
            submeshes: vec![SubmeshInput {
                ordinal: 0,
                output_start: 0,
                output_count: 3,
                first_byte: 0,
                index_count: 3,
                topology: 0,
                base_vertex: 0,
                first_vertex: 0,
                vertex_count: 3,
            }],
        }],
    }
}

fn two_skins() -> CacheInput {
    let mut input = fixture(4);
    let mut second = input.skins[0].clone();
    second.renderer = identity(102, 137);
    second.mesh = identity(103, 43);
    second.renderer_node = 1;
    input.skins.push(second);
    input
}

fn rejected(input: CacheInput) {
    match PositionOnlyCharacterCache::try_new(input) {
        Ok(_) => panic!("Invalid synthetic character cache was admitted"),
        Err(message) => {
            assert!(!message.is_empty());
            assert!(!message.contains("NaN"));
            assert!(!message.contains("0x"));
        }
    }
}

#[test]
fn admits_authored_n2_n4_without_copying_or_changing_bits() {
    for dimension in [2, 4] {
        let input = fixture(dimension);
        let expected = input.clone();
        let positions = input.skins[0].positions_bits.as_ptr();
        let weights = input.skins[0].weight_bits.as_ptr();
        let nodes = input.nodes.as_ptr();
        let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
        assert!(cache.data() == &expected);
        assert_eq!(cache.data().nodes.as_ptr(), nodes);
        assert_eq!(cache.data().skins[0].positions_bits.as_ptr(), positions);
        assert_eq!(cache.data().skins[0].weight_bits.as_ptr(), weights);
        assert_eq!(
            cache.data().skins[0].weight_bits.len(),
            3 * dimension as usize
        );
        assert_eq!(cache.data().skins[0].palette_nodes, [2, 0]);
        assert_eq!(cache.data().skins[0].triangle_indices, [2, 0, 1]);
        assert_eq!(cache.generation(), &codec::payload_hash(&expected).unwrap());
    }
}

#[test]
fn signed_zero_and_declared_provenance_change_the_content_key() {
    let cache = PositionOnlyCharacterCache::try_new(fixture(2)).unwrap();
    let mut input = fixture(2);
    input.skins[0].positions_bits[0][0] = 0;
    let positive_zero = PositionOnlyCharacterCache::try_new(input).unwrap();
    assert_ne!(cache.generation(), positive_zero.generation());
    let mut input = fixture(2);
    input.provenance.geometry[0] ^= 1;
    let other_provenance = PositionOnlyCharacterCache::try_new(input).unwrap();
    assert_ne!(cache.generation(), other_provenance.generation());
}

#[test]
fn rejects_zero_weight_out_of_palette_slot_for_both_dimensions() {
    for dimension in [2, 4] {
        let mut input = fixture(dimension);
        input.skins[0].weight_bits[0] = 1.0f32.to_bits();
        input.skins[0].weight_bits[1] = 0;
        let slot = dimension as usize - 1;
        input.skins[0].palette_slots[slot] = 2;
        rejected(input);
    }
}

#[test]
fn rejects_every_graph_reference_including_metadata_root_bone() {
    let mutations: [fn(&mut CacheInput); 4] = [
        |input| input.nodes[0].parent = Some(3),
        |input| input.skins[0].renderer_node = 3,
        |input| input.skins[0].root_bone_node = 3,
        |input| input.skins[0].palette_nodes[0] = 3,
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input);
        rejected(input);
    }
}

#[test]
fn arbitrary_parent_order_and_forest_pass_but_self_and_long_cycles_reject() {
    assert!(validate(&fixture(2)).is_ok());
    let mut input = fixture(2);
    input.nodes[1].parent = Some(0);
    rejected(input);
    let mut input = fixture(2);
    input.nodes[2].parent = Some(2);
    rejected(input);
    let mut input = fixture(2);
    input.nodes[1].parent = Some(2);
    input.nodes[2].parent = Some(0);
    rejected(input);
}

#[test]
fn rejects_shape_mismatches_before_processing_numeric_arrays() {
    let mutations: [fn(&mut CacheInput); 12] = [
        |input| input.sources.clear(),
        |input| input.nodes.clear(),
        |input| input.skins.clear(),
        |input| input.skins[0].palette_nodes.clear(),
        |input| {
            input.skins[0].bind_rows_bits.pop();
        },
        |input| {
            input.skins[0].positions_bits.pop();
        },
        |input| input.skins[0].influence_dimension = 3,
        |input| {
            input.skins[0].weight_bits.pop();
        },
        |input| {
            input.skins[0].palette_slots.pop();
        },
        |input| input.skins[0].triangle_indices.clear(),
        |input| input.skins[0].triangle_indices.push(0),
        |input| input.skins[0].submeshes.clear(),
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input);
        rejected(input);
    }
}

#[test]
fn rejects_counts_above_local_caps() {
    let mutations: [fn(&mut CacheInput); 7] = [
        |input| {
            input
                .sources
                .resize(MAX_SOURCES + 1, input.sources[0].clone())
        },
        |input| input.nodes.resize(MAX_NODES + 1, input.nodes[0].clone()),
        |input| input.skins.resize(MAX_SKINS + 1, input.skins[0].clone()),
        |input| input.skins[0].palette_nodes.resize(MAX_PALETTE + 1, 0),
        |input| {
            input.skins[0]
                .positions_bits
                .resize(MAX_VERTICES + 1, [0; 3])
        },
        |input| input.skins[0].triangle_indices.resize(MAX_INDICES + 1, 0),
        |input| {
            let value = input.skins[0].submeshes[0].clone();
            input.skins[0].submeshes.resize(MAX_SUBMESHES + 1, value);
        },
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input);
        rejected(input);
    }
}

#[test]
fn finite_source_xyz_bounds_apply_to_translation_scale_and_positions() {
    for value in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1_000_001.0,
        -1_000_001.0,
    ] {
        for field in 0..3 {
            let mut input = fixture(2);
            let bits = value.to_bits();
            match field {
                0 => input.nodes[0].translation_bits[1] = bits,
                1 => input.nodes[0].scale_bits[1] = bits,
                _ => input.skins[0].positions_bits[1][1] = bits,
            }
            rejected(input);
        }
    }
    let mut input = fixture(2);
    input.nodes[0].translation_bits[1] = 1_000_000.0f32.to_bits();
    input.nodes[0].scale_bits[1] = (-1_000_000.0f32).to_bits();
    input.skins[0].positions_bits[1][1] = (-1_000_000.0f32).to_bits();
    assert!(validate(&input).is_ok());
}

#[test]
fn quaternion_requires_finite_unit_squared_norm_without_repair() {
    for rotation in [
        [0; 4],
        [f32::NAN.to_bits(), 0, 0, 1.0f32.to_bits()],
        [0, 0, 0, f32::INFINITY.to_bits()],
        [0, 0, 0, 1.001f32.to_bits()],
    ] {
        let mut input = fixture(2);
        input.nodes[0].rotation_bits = rotation;
        rejected(input);
    }
    let mut input = fixture(2);
    input.nodes[0].rotation_bits[3] = 1.00001f32.to_bits();
    let authored = input.nodes[0].rotation_bits;
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    assert_eq!(cache.data().nodes[0].rotation_bits, authored);
}

#[test]
fn binds_require_finite_affine_rows_but_do_not_infer_or_invert() {
    for (offset, value) in [(0, f32::NAN), (8, f32::INFINITY), (12, 0.1), (15, 0.0)] {
        let mut input = fixture(2);
        input.skins[0].bind_rows_bits[0][offset] = value.to_bits();
        rejected(input);
    }
    let mut input = fixture(2);
    // Singular but finite affine authored input: native inverse safety is later.
    input.skins[0].bind_rows_bits[0][..12].fill(0);
    let authored = input.skins[0].bind_rows_bits[0];
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    assert_eq!(cache.data().skins[0].bind_rows_bits[0], authored);
}

#[test]
fn weights_require_finite_range_and_per_vertex_sum_without_repair() {
    for value in [f32::NAN, f32::INFINITY, -0.01, 1.01, 0.2] {
        let mut input = fixture(2);
        input.skins[0].weight_bits[0] = value.to_bits();
        rejected(input);
    }
    let mut input = fixture(2);
    input.skins[0].weight_bits[0] = 0.25001f32.to_bits();
    let authored = input.skins[0].weight_bits.clone();
    let cache = PositionOnlyCharacterCache::try_new(input).unwrap();
    assert_eq!(cache.data().skins[0].weight_bits, authored);
}

#[test]
fn identity_classes_are_checked_for_each_role() {
    for role in 0..4 {
        let mut input = fixture(2);
        match role {
            0 => input.nodes[0].transform.class_id = 1,
            1 => input.nodes[0].owner.class_id = 4,
            2 => input.skins[0].renderer.class_id = 43,
            _ => input.skins[0].mesh.class_id = 137,
        }
        rejected(input);
    }
}

#[test]
fn identities_require_nonzero_path_and_bounded_size_and_plain_declared_filename() {
    let mutations: [fn(&mut ObjectIdentity); 7] = [
        |identity| identity.path_id = 0,
        |identity| identity.object_bytes = 0,
        |identity| identity.object_bytes = MAX_OBJECT_BYTES + 1,
        |identity| identity.serialized_file = "missing.assets".into(),
        |identity| identity.serialized_file = "bundles/synthetic.assets".into(),
        |identity| identity.serialized_file = "synthetic.assets:stream".into(),
        |identity| identity.serialized_file = "..".into(),
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input.nodes[0].transform);
        rejected(input);
    }
    let mut input = fixture(2);
    input.nodes[0].transform.object_bytes = MAX_OBJECT_BYTES;
    assert!(validate(&input).is_ok());
}

#[test]
fn duplicate_role_identities_and_conflicting_full_identity_reject() {
    let mutations: [fn(&mut CacheInput); 6] = [
        |input| input.nodes[1].transform = input.nodes[0].transform.clone(),
        |input| input.nodes[1].owner = input.nodes[0].owner.clone(),
        |input| input.skins[1].renderer = input.skins[0].renderer.clone(),
        |input| input.skins[1].mesh = input.skins[0].mesh.clone(),
        |input| {
            input.nodes[1].transform = input.nodes[0].transform.clone();
            input.nodes[1].transform.object_sha256[0] ^= 1;
        },
        |input| {
            input.nodes[1].owner.path_id = input.nodes[0].transform.path_id;
        },
    ];
    assert!(validate(&two_skins()).is_ok());
    for mutate in mutations {
        let mut input = two_skins();
        mutate(&mut input);
        rejected(input);
    }
    let mut input = two_skins();
    input.skins[1].renderer_node = 0;
    rejected(input);
}

#[test]
fn source_paths_reject_ambiguous_names_traversal_absolute_ads_and_duplicates() {
    for path in [
        "",
        "/synthetic.assets",
        "a//synthetic.assets",
        "./synthetic.assets",
        "a/../synthetic.assets",
        "a\\synthetic.assets",
        "C:/synthetic.assets",
        "a/synthetic.assets:stream",
        "a/\0synthetic.assets",
    ] {
        let mut input = fixture(2);
        input.sources[0].path = path.into();
        rejected(input);
    }
    let mut input = fixture(2);
    input.sources.push(input.sources[0].clone());
    rejected(input);
    let mut input = fixture(2);
    let mut other = input.sources[0].clone();
    other.path = "elsewhere/synthetic.assets".into();
    input.sources.push(other);
    rejected(input);
}

#[test]
fn source_size_limits_and_shared_aggregate_are_enforced() {
    for bytes in [0, MAX_SOURCE_BYTES + 1] {
        let mut input = fixture(2);
        input.sources[0].bytes = bytes;
        rejected(input);
    }
    let mut input = fixture(2);
    input.sources[0].bytes = MAX_SOURCE_BYTES;
    input.sources.push(ManifestInput {
        path: "other.assets".into(),
        bytes: MAX_SOURCE_BYTES,
        sha256: [8; 32],
    });
    assert!(validate(&input).is_ok());
    input.sources.push(ManifestInput {
        path: "third.assets".into(),
        bytes: 1,
        sha256: [9; 32],
    });
    rejected(input);
}

#[test]
fn every_submesh_layout_and_range_rule_rejects_bad_input() {
    let mutations: [fn(&mut SubmeshInput); 13] = [
        |submesh| submesh.ordinal = 1,
        |submesh| submesh.output_start = 1,
        |submesh| submesh.output_count = 0,
        |submesh| submesh.index_count = 2,
        |submesh| {
            submesh.output_count = 2;
            submesh.index_count = 2;
        },
        |submesh| submesh.topology = -1,
        |submesh| submesh.base_vertex = 1,
        |submesh| submesh.first_byte = 1,
        |submesh| submesh.first_byte = 2,
        |submesh| submesh.vertex_count = 4,
        |submesh| submesh.first_vertex = 1,
        |submesh| submesh.vertex_count = 2,
        |submesh| {
            submesh.first_vertex = u32::MAX;
            submesh.vertex_count = 1;
        },
    ];
    for mutate in mutations {
        let mut input = fixture(2);
        mutate(&mut input.skins[0].submeshes[0]);
        rejected(input);
    }
    let mut input = fixture(2);
    input.skins[0].triangle_indices[0] = 3;
    rejected(input);
    let mut input = fixture(2);
    input.skins[0].source_index_count = MAX_INDICES as u32 + 1;
    rejected(input);
    let mut input = fixture(2);
    input.skins[0].source_index_count = 2;
    rejected(input);
}

#[test]
fn empty_individual_submesh_is_preserved_and_contiguous_coverage_is_required() {
    let mut input = fixture(2);
    let mut empty = input.skins[0].submeshes[0].clone();
    empty.output_count = 0;
    empty.index_count = 0;
    empty.vertex_count = 0;
    input.skins[0].submeshes.insert(0, empty);
    input.skins[0].submeshes[1].ordinal = 1;
    assert!(validate(&input).is_ok());
    input.skins[0].submeshes[1].output_start = 3;
    rejected(input);
    let mut input = fixture(2);
    input.skins[0].submeshes[0].output_count = 0;
    input.skins[0].submeshes[0].index_count = 0;
    rejected(input);
}

#[test]
fn numeric_ledger_matches_the_contract_not_container_sizes() {
    for dimension in [2, 4] {
        let input = fixture(dimension);
        let expected = 3 * 44 + 2 * 4 + 2 * 64 + 3 * 12 + 8 * 3 * dimension as usize + 3 * 4 + 36;
        assert_eq!(numeric_bytes(&input).unwrap(), expected);
    }
}

#[test]
fn unused_vec_capacity_is_included_in_retention_limit() {
    let mut input = fixture(2);
    let weights = std::mem::take(&mut input.skins[0].weight_bits);
    let mut capacity = Vec::with_capacity(MAX_OWNED_BYTES / size_of::<u32>() + 1);
    capacity.extend(weights);
    input.skins[0].weight_bits = capacity;
    assert_eq!(input.skins[0].weight_bits.len(), 6);
    assert!(owned_bytes(&input).unwrap() > MAX_OWNED_BYTES);
    rejected(input);

    let mut input = fixture(2);
    let old = std::mem::take(&mut input.nodes);
    let mut capacity = Vec::with_capacity(MAX_OWNED_BYTES / size_of::<NodeInput>() + 1);
    capacity.extend(old);
    input.nodes = capacity;
    assert_eq!(input.nodes.len(), 3);
    assert!(owned_bytes(&input).unwrap() > MAX_OWNED_BYTES);
    rejected(input);
}

#[test]
fn nested_string_capacity_shares_one_budget_and_checks_cap_plus_one() {
    let mut input = fixture(2);
    let identity_capacity: usize = identities(&input)
        .map(|identity| identity.serialized_file.capacity())
        .sum();
    let available = MAX_STRING_BYTES - identity_capacity;
    let path = std::mem::take(&mut input.sources[0].path);
    let mut expanded = String::with_capacity(available);
    expanded.push_str(&path);
    assert_eq!(expanded.capacity(), available);
    input.sources[0].path = expanded;
    assert!(validate(&input).is_ok());
    input.sources[0]
        .path
        .reserve_exact(available + 1 - path.len());
    assert!(input.sources[0].path.capacity() > available);
    rejected(input);
}

#[test]
fn retained_capacity_admits_exact_cap_and_rejects_one_more_byte() {
    let mut input = fixture(2);
    let weights = std::mem::take(&mut input.skins[0].weight_bits);
    let mut other_bytes = owned_bytes(&input).unwrap();
    let alignment = (MAX_OWNED_BYTES - other_bytes) % size_of::<u32>();
    if alignment != 0 {
        let path = std::mem::take(&mut input.sources[0].path);
        let mut expanded = String::with_capacity(path.capacity() + alignment);
        expanded.push_str(&path);
        input.sources[0].path = expanded;
        other_bytes = owned_bytes(&input).unwrap();
    }
    let weight_capacity = (MAX_OWNED_BYTES - other_bytes) / size_of::<u32>();
    let mut expanded = Vec::with_capacity(weight_capacity);
    expanded.extend(weights);
    input.skins[0].weight_bits = expanded;
    assert_eq!(owned_bytes(&input).unwrap(), MAX_OWNED_BYTES);
    assert!(validate(&input).is_ok());

    let path = &mut input.sources[0].path;
    path.reserve_exact(path.capacity() + 1 - path.len());
    assert_eq!(owned_bytes(&input).unwrap(), MAX_OWNED_BYTES + 1);
    rejected(input);
}

#[test]
fn individual_utf8_string_limit_counts_bytes() {
    let mut input = fixture(2);
    let suffix = "/synthetic.assets";
    input.sources[0].path = format!("{}{}", "a".repeat(MAX_STRING - suffix.len()), suffix);
    assert_eq!(input.sources[0].path.len(), MAX_STRING);
    assert!(validate(&input).is_ok());
    input.sources[0].path.insert(0, 'a');
    rejected(input);
    let mut input = fixture(2);
    input.sources[0].path = format!("{}{}", "я".repeat(MAX_STRING / 2), suffix);
    rejected(input);
}

#[test]
fn retained_ledger_counts_every_nested_allocation_exactly_once() {
    let input = fixture(4);
    let skin = &input.skins[0];
    let containers = input.sources.capacity() * size_of::<ManifestInput>()
        + input.nodes.capacity() * size_of::<NodeInput>()
        + input.skins.capacity() * size_of::<SkinInput>()
        + skin.palette_nodes.capacity() * size_of::<u32>()
        + skin.bind_rows_bits.capacity() * size_of::<[u32; 16]>()
        + skin.positions_bits.capacity() * size_of::<[u32; 3]>()
        + skin.weight_bits.capacity() * size_of::<u32>()
        + skin.palette_slots.capacity() * size_of::<u32>()
        + skin.triangle_indices.capacity() * size_of::<u32>()
        + skin.submeshes.capacity() * size_of::<SubmeshInput>();
    let strings = input.sources[0].path.capacity()
        + identities(&input)
            .map(|identity| identity.serialized_file.capacity())
            .sum::<usize>();
    assert_eq!(owned_bytes(&input).unwrap(), containers + strings);
}
