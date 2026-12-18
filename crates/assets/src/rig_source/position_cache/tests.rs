use super::{fixtures::Fixture, *};

fn accepted(fixture: &Fixture) -> PositionOnlyCharacterCache {
    produce(&fixture.view()).unwrap_or_else(|error| panic!("Author fixture rejected: {error}"))
}
fn rejected(fixture: &Fixture) {
    BULK_COPIES.with(|count| count.set(0));
    assert!(produce(&fixture.view()).is_err());
    BULK_COPIES.with(|count| {
        assert_eq!(
            count.get(),
            0,
            "target payload copied before full preflight"
        )
    });
}

#[test]
fn authored_n2_n4_exact_bits_palette_root_and_raw_index_count_roundtrip() {
    let fixture = Fixture::new();
    let cache = accepted(&fixture);
    let data = cache.data();
    assert_eq!(data.sources.len(), 4);
    assert_eq!(data.sources[3].path, "Bundles/core.masterbundle");
    assert_eq!(data.provenance.rig_content, fixture.content_generation);
    assert_eq!(data.provenance.graph, fixture.graph_generation);
    assert_eq!(
        data.provenance.geometry,
        preflight::digest(&fixture.payload_generation).unwrap()
    );
    for (i, skin) in data.skins.iter().enumerate() {
        assert_eq!(skin.renderer, fixture.bindings[i].renderer);
        assert_eq!(skin.mesh, fixture.bindings[i].mesh);
        assert_eq!(
            skin.renderer_node as usize,
            fixture.bindings[i].renderer_node
        );
        assert_eq!(
            skin.root_bone_node as usize,
            fixture.bindings[i].root_bone_node
        );
        assert_eq!(skin.palette_nodes, [2, 0]);
        assert_eq!(
            skin.influence_dimension as usize,
            fixture.meshes[i].influences.dimension
        );
        assert_eq!(skin.weight_bits, fixture.meshes[i].influences.weights);
        assert_eq!(skin.palette_slots, fixture.meshes[i].influences.slots);
        assert_eq!(skin.source_index_count, 6);
        assert_eq!(skin.triangle_indices.len(), 3);
        assert_eq!(skin.positions_bits[0][0], (-0.0_f32).to_bits());
        for (row, source) in skin
            .bind_rows_bits
            .iter()
            .zip(&fixture.bindings[i].bind_rows)
        {
            assert_eq!(*row, source.map(f32::to_bits));
        }
    }
    let mut bytes = Vec::new();
    crate::cache::character::write_to(&cache, &mut bytes).unwrap();
    assert_eq!(&bytes[..8], b"UPOSCHR1");
    let roundtrip = crate::cache::character::from_bytes(&bytes, Some(*cache.generation())).unwrap();
    assert!(roundtrip.data() == data);
    assert_eq!(roundtrip.generation(), cache.generation());
    let strings: usize = data.sources.iter().map(|s| s.path.len()).sum::<usize>()
        + data
            .nodes
            .iter()
            .map(|n| n.transform.serialized_file.len() + n.owner.serialized_file.len())
            .sum::<usize>()
        + data
            .skins
            .iter()
            .map(|s| s.renderer.serialized_file.len() + s.mesh.serialized_file.len())
            .sum::<usize>();
    let numeric: usize = data.nodes.len() * 44
        + data
            .skins
            .iter()
            .map(|s| {
                s.palette_nodes.len() * 68
                    + s.positions_bits.len() * 12
                    + s.weight_bits.len() * 8
                    + s.triangle_indices.len() * 4
                    + s.submeshes.len() * 36
            })
            .sum::<usize>();
    assert_eq!(
        bytes.len(),
        160 + 44 * data.sources.len()
            + 112 * data.nodes.len()
            + 153 * data.skins.len()
            + strings
            + numeric
    );
}

#[test]
fn association_inventory_order_does_not_change_binding_order_or_binary_generation() {
    let original = Fixture::new();
    let expected = accepted(&original);
    let mut reordered = Fixture::new();
    reordered.skins.reverse();
    reordered.meshes.reverse();
    reordered.preflights.reverse();
    reordered.roots.reverse();
    let actual = accepted(&reordered);
    assert!(actual.data() == expected.data());
    assert_eq!(actual.generation(), expected.generation());
}

#[test]
fn second_skin_failure_never_copies_first_skin() {
    let mut fixture = Fixture::new();
    fixture.meshes[1].influences.slots[0] = 256;
    rejected(&fixture);
}

#[test]
fn empty_and_overlapping_source_submesh_ranges_keep_authored_order() {
    for empty in [true, false] {
        let mut fixture = Fixture::new();
        let mesh = &mut fixture.meshes[1];
        let mut sub = mesh.submeshes[0].clone();
        sub.ordinal = 1;
        if empty {
            sub.raw.index_count = 0;
            sub.indices.clear();
        }
        mesh.raw.raw.sub_meshes.push(sub.raw.clone());
        fixture.preflights[1]
            .preflight
            .raw
            .sub_meshes
            .push(sub.raw.clone());
        fixture.preflights[1].decoded_indices += sub.indices.len();
        mesh.submeshes.push(sub);
        let cache = accepted(&fixture);
        let skin = &cache.data().skins[1];
        assert_eq!(skin.submeshes.len(), 2);
        assert_eq!(skin.submeshes[1].output_start, 3);
        assert_eq!(skin.submeshes[1].output_count, if empty { 0 } else { 3 });
        assert_eq!(skin.source_index_count, 6);
    }
}

#[test]
fn old_raw_packed_blend_metadata_and_tail_prefix_span_are_joined() {
    let mut fixture = Fixture::new();
    let packed = crate::bundle::character::raw_mesh::RawPacked {
        field: "author-empty",
        item_count: 0,
        data_bytes: 0,
        data_offset: 0,
        bit_size: 0,
        required_data_bytes: 0,
        expanded_bytes: 0,
        work_units: 0,
        float_range_bits: None,
        float_start_bits: None,
    };
    fixture.meshes[1].raw.raw.packed.push(packed.clone());
    fixture.preflights[1].preflight.raw.packed.push(packed);
    accepted(&fixture);
    fixture.preflights[1].preflight.raw.packed[0].item_count = 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.preflights[1].preflight.raw.blend_shapes.channels = 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.preflights[1].preflight.raw.bone_hash_count += 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.preflights[1].preflight.raw.skin.projection_status = "different";
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.roots[1].raw.as_mut().unwrap().prefix.materials += 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.roots[1]
        .raw
        .as_mut()
        .unwrap()
        .prefix
        .blend_shape_weights += 1;
    rejected(&fixture);
}

#[test]
fn every_full_identity_component_is_required_before_copy() {
    for component in 0..5 {
        let mut fixture = Fixture::new();
        let id = &mut fixture.meshes[1].mesh;
        match component {
            0 => id.serialized_file = "globalgamemanagers.assets".into(),
            1 => id.path_id = "999".into(),
            2 => id.class_id = 4,
            3 => id.object_bytes += 1,
            _ => id.object_sha256 = "f".repeat(64),
        }
        rejected(&fixture);
    }
    let mut fixture = Fixture::new();
    fixture.meshes[1].renderer.object_sha256 = "f".repeat(64);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.preflights[1].preflight.object.object_bytes += 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.roots[1].renderer.path_id = "999".into();
    rejected(&fixture);
}

#[test]
fn duplicate_missing_and_conflicting_companions_are_rejected() {
    let mut fixture = Fixture::new();
    fixture.preflights.remove(1);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.roots.remove(1);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].renderer = fixture.skins[0].renderer.clone();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].mesh = fixture.meshes[0].mesh.clone();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings[1].renderer_node = fixture.bindings[0].renderer_node;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings[1].mesh = fixture.bindings[0].mesh.clone();
    rejected(&fixture);
}

#[test]
fn graph_generations_order_and_signed_zero_bits_are_joined() {
    let mut fixture = Fixture::new();
    fixture.nodes.swap(1, 2);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.nodes[1].translation[1] = 0.0;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.nodes[1].owner.object_sha256[0] ^= 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.nodes[1].rotation_xyzw[3] = 2.0;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.graph_generation[0] ^= 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].graph = "f".repeat(64);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.nodes[1].parent = Some(2);
    rejected(&fixture);
}

#[test]
fn root_owner_pointer_layout_and_reciprocal_links_are_required() {
    for component in 0..9 {
        let mut fixture = Fixture::new();
        let root = &mut fixture.roots[1];
        match component {
            0 => root.join.renderer_owner.as_mut().unwrap().object_bytes += 1,
            1 => root.join.target_owner.as_mut().unwrap().object_bytes += 1,
            2 => root.join.target.as_mut().unwrap().object_sha256 = "f".repeat(64),
            3 => root.join.target_children.reverse(),
            4 => root.join.raw.as_mut().unwrap().path_id = "999".into(),
            5 => root.raw.as_mut().unwrap().layout_fingerprint = "f".repeat(64),
            6 => root.raw.as_mut().unwrap().consumed_bytes -= 1,
            7 => root.raw.as_mut().unwrap().object_sha256 = "f".repeat(64),
            _ => root.join.root_bone_node = Some(1),
        }
        rejected(&fixture);
    }
}

#[test]
fn palette_order_bind_bits_storage_and_lossless_width_are_required() {
    let mut fixture = Fixture::new();
    fixture.meshes[1].palette.reverse();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].palette.reverse();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.roots[1].join.palette_nodes.reverse();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings[1].root_bone_node = 256;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].binds[0].values[1] = 0.1_f64;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].binds[0].source_width_mask = 2;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].binds[0].nonsingular = false;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.skins[1].binds[0].values[2] = 0.0;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings[1].bind_rows[0][0] += 1.0;
    rejected(&fixture);
}

#[test]
fn current_raw_preflight_pin_descriptors_and_both_counts_are_joined() {
    for component in 0..7 {
        let mut fixture = Fixture::new();
        match component {
            0 => fixture.preflights[1].decoder_calls = 2,
            1 => fixture.preflights[1].exact_pin_guard_retained = false,
            2 => fixture.meshes[1].raw.raw.channels[0].offset += 1,
            3 => fixture.meshes[1].raw.raw.index_count = 3,
            4 => fixture.preflights[1].decoded_indices = 6,
            5 => fixture.meshes[1].legacy_digest = "f".repeat(64),
            _ => fixture.meshes[1].raw.raw.layout.object_byte_start += 4,
        }
        rejected(&fixture);
    }
    let mut fixture = Fixture::new();
    fixture.meshes[1].raw.raw.layout.object_byte_start = u64::MAX - 3;
    fixture.preflights[1].preflight.raw.layout.object_byte_start = u64::MAX - 3;
    rejected(&fixture);
}

#[test]
fn omitted_attribute_and_authored_influence_changes_fail_before_bulk_copy() {
    let mut fixture = Fixture::new();
    fixture.meshes[1].attributes.metadata[3].scalar_values += 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].attributes.normals = None;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].attributes.extras[0]
        .as_mut()
        .unwrap()
        .values
        .pop();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].influences.weights[0] = 0.9_f32.to_bits();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].influences.slots.pop();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].influences.metadata.dimension = 2;
    rejected(&fixture);
}

#[test]
fn ninth_submesh_and_bad_order_ranges_and_indices_are_rejected() {
    let mut fixture = Fixture::new();
    for _ in 1..9 {
        let raw = fixture.meshes[1].submeshes[0].raw.clone();
        fixture.meshes[1].submeshes.push(fixtures::Submesh {
            ordinal: 0,
            raw: raw.clone(),
            indices: vec![0, 1, 2],
        });
        fixture.meshes[1].raw.raw.sub_meshes.push(raw.clone());
        fixture.preflights[1].preflight.raw.sub_meshes.push(raw);
    }
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].submeshes[0].ordinal = 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].submeshes[0].indices[0] = 3;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].submeshes[0].raw.first_byte = u32::MAX;
    rejected(&fixture);
}

#[test]
fn manifest_layout_merge_and_all_scope_boundaries_are_checked() {
    let mut fixture = Fixture::new();
    fixture.sources.push(fixture.layout_source.clone());
    assert_eq!(accepted(&fixture).data().sources.len(), 4);
    fixture.sources.last_mut().unwrap().bytes += 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources.push(fixture.sources[0].clone());
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources[0].bytes = 128 * 1024 * 1024 + 1;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources[0].bytes = 128 * 1024 * 1024;
    fixture.sources[1].bytes = 128 * 1024 * 1024;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources[0].path = "../resources.assets".into();
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources[0].path = "x".repeat(1025);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources[0].sha256 = "A".repeat(64);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.layout_unchanged = false;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.schemas[3] = 2;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1]
        .attributes
        .positions
        .resize(50_001, [0.0; 3]);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.meshes[1].raw.raw.index_count = 150_001;
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings.push(fixture.bindings[0].clone());
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.nodes.resize(257, fixture.nodes[0].clone());
    fixture
        .original_nodes
        .resize(257, fixture.original_nodes[0].clone());
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.bindings[1].palette_nodes.resize(257, 0);
    rejected(&fixture);
    let mut fixture = Fixture::new();
    fixture.sources.resize(17, fixture.sources[0].clone());
    rejected(&fixture);
}
