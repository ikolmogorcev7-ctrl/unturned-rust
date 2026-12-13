use super::{CharacterUvError, CharacterUvView, SkinUvInput};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    rig_source::ObjectIdentity,
};

const UV_A: [[f32; 2]; 4] = [[0.25, 0.75], [0.0, 1.0], [1.0, 0.0], [1.25, -0.75]];
const UV_B: [[f32; 2]; 4] = [[0.5, 0.5], [2.0, 3.0], [-4.0, 5.0], [6.0, 7.0]];

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "uv-fixture.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x6a; 32],
    }
}

fn authored_input(skin_count: usize) -> CacheInput {
    let one = 1.0_f32.to_bits();
    let nodes = (0..skin_count)
        .map(|ordinal| NodeInput {
            transform: identity(-1 - ordinal as i64, 4),
            owner: identity(10 + ordinal as i64, 1),
            parent: None,
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, one],
            scale_bits: [one; 3],
        })
        .collect();
    let skins = (0..skin_count)
        .map(|ordinal| SkinInput {
            renderer: identity(100 + ordinal as i64, 137),
            mesh: identity(200 + ordinal as i64, 43),
            renderer_node: ordinal as u32,
            root_bone_node: 0,
            palette_nodes: vec![0],
            bind_rows_bits: vec![[one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, 0, one]],
            // Position 3 repeats position 0. The indices still address separate vertices.
            positions_bits: vec![[0, 0, 0], [one, 0, 0], [0, one, 0], [0, 0, 0]],
            influence_dimension: 2,
            weight_bits: [one, 0].repeat(4),
            palette_slots: vec![0; 8],
            source_index_count: 6,
            triangle_indices: vec![0, 1, 2, 3, 2, 1],
            submeshes: vec![SubmeshInput {
                ordinal: 0,
                output_start: 0,
                output_count: 6,
                first_byte: 0,
                index_count: 6,
                topology: 0,
                base_vertex: 0,
                first_vertex: 0,
                vertex_count: 4,
            }],
        })
        .collect();
    CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "test/uv-fixture.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    }
}

fn cache(skin_count: usize) -> PositionOnlyCharacterCache {
    PositionOnlyCharacterCache::try_new(authored_input(skin_count)).unwrap()
}

fn row<'a>(
    cache: &'a PositionOnlyCharacterCache,
    ordinal: usize,
    uv: &'a [[f32; 2]],
) -> SkinUvInput<'a> {
    let skin = &cache.data().skins[ordinal];
    SkinUvInput {
        ordinal,
        renderer: &skin.renderer,
        mesh: &skin.mesh,
        uv,
    }
}

fn reject(
    cache: &PositionOnlyCharacterCache,
    inputs: &[SkinUvInput<'_>],
    expected: CharacterUvError,
) {
    assert_eq!(
        CharacterUvView::validate(cache, *cache.generation(), inputs).err(),
        Some(expected)
    );
}

#[test]
fn one_skin_keeps_distinct_uvs_for_vertices_at_the_same_position() {
    let cache = cache(1);
    let uv = UV_A;
    let skin = &cache.data().skins[0];
    let renderer = skin.renderer.clone();
    let mesh = skin.mesh.clone();
    let inputs = [SkinUvInput {
        ordinal: 0,
        renderer: &renderer,
        mesh: &mesh,
        uv: &uv,
    }];
    let view = CharacterUvView::validate(&cache, *cache.generation(), &inputs).unwrap();

    let positions = &cache.data().skins[0].positions_bits;
    assert_eq!(positions[0], positions[3]);
    let pairs = view.skin_uv(0).unwrap();
    assert_eq!(pairs, uv.as_slice());
    assert_ne!(pairs[0], pairs[3]);
    assert!(std::ptr::eq(pairs, uv.as_slice()));
    assert_eq!(view.skin_count(), 1);
    assert_eq!(view.logical_uv_bytes(), 32);
    assert_eq!(view.generation(), cache.generation());
    assert!(view.skin_uv(1).is_none());
    assert!(view.skin_uv(usize::MAX).is_none());
}

#[test]
fn two_skins_keep_every_component_and_reuse_both_original_slices() {
    let cache = cache(2);
    let uv_a = [
        [-0.0, 0.0],
        [f32::MIN, f32::MAX],
        [2.5, -4.25],
        [f32::from_bits(1), f32::from_bits(0x8000_0001)],
    ];
    let uv_b = UV_B;
    let inputs = [row(&cache, 0, &uv_a), row(&cache, 1, &uv_b)];
    let view = CharacterUvView::validate(&cache, *cache.generation(), &inputs).unwrap();

    assert_eq!(view.skin_count(), 2);
    assert_eq!(view.logical_uv_bytes(), 64);
    assert!(view.skin_uv(2).is_none());
    for (ordinal, expected) in [uv_a.as_slice(), uv_b.as_slice()].into_iter().enumerate() {
        let first = view.skin_uv(ordinal).unwrap();
        let second = view.skin_uv(ordinal).unwrap();
        assert!(std::ptr::eq(first, expected));
        assert!(std::ptr::eq(second, expected));
        for (pair, expected_pair) in first.iter().zip(expected) {
            assert_eq!(pair.map(f32::to_bits), expected_pair.map(f32::to_bits));
        }
    }
}

#[test]
fn vertex_order_within_one_slice_is_declared_by_the_provider() {
    let cache = cache(1);
    let mut supplied = UV_A;
    supplied.swap(0, 3);
    let inputs = [row(&cache, 0, &supplied)];
    let view = CharacterUvView::validate(&cache, *cache.generation(), &inputs).unwrap();
    assert_eq!(view.skin_uv(0), Some(supplied.as_slice()));
    assert_eq!(view.skin_uv(0).unwrap()[0], UV_A[3]);
}

#[test]
fn an_expected_generation_for_different_positions_is_rejected() {
    let cache = cache(1);
    let mut reordered = authored_input(1);
    reordered.skins[0].positions_bits.swap(0, 1);
    let reordered_cache = PositionOnlyCharacterCache::try_new(reordered).unwrap();
    assert_ne!(cache.generation(), reordered_cache.generation());
    let inputs = [row(&reordered_cache, 0, &UV_A)];

    assert_eq!(
        CharacterUvView::validate(&reordered_cache, *cache.generation(), &inputs).err(),
        Some(CharacterUvError::GenerationMismatch)
    );
}

#[test]
fn empty_missing_and_extra_skin_inputs_are_rejected() {
    let cache = cache(2);
    reject(
        &cache,
        &[],
        CharacterUvError::SkinCountMismatch {
            expected: 2,
            received: 0,
        },
    );
    let inputs = [row(&cache, 0, &UV_A)];
    reject(
        &cache,
        &inputs,
        CharacterUvError::SkinCountMismatch {
            expected: 2,
            received: 1,
        },
    );
    let extra_inputs = [
        row(&cache, 0, &UV_A),
        row(&cache, 1, &UV_B),
        row(&cache, 0, &UV_A),
    ];
    reject(
        &cache,
        &extra_inputs,
        CharacterUvError::SkinCountMismatch {
            expected: 2,
            received: 3,
        },
    );
}

#[test]
fn too_few_and_too_many_uv_pairs_are_rejected_for_one_skin() {
    let cache = cache(2);
    let extra = [[0.0, 0.0]; 5];
    for uv in [&UV_B[..3], extra.as_slice()] {
        reject(
            &cache,
            &[row(&cache, 0, &UV_A), row(&cache, 1, uv)],
            CharacterUvError::VertexCountMismatch {
                ordinal: 1,
                expected: 4,
                received: uv.len(),
            },
        );
    }
}

#[test]
fn skin_order_and_duplicate_ordinals_are_checked_with_equal_slice_lengths() {
    let cache = cache(2);
    let reversed = [row(&cache, 1, &UV_B), row(&cache, 0, &UV_A)];
    reject(
        &cache,
        &reversed,
        CharacterUvError::OrdinalMismatch {
            expected: 0,
            received: 1,
        },
    );

    let mut duplicate = [row(&cache, 0, &UV_A), row(&cache, 1, &UV_B)];
    duplicate[1].ordinal = 0;
    reject(
        &cache,
        &duplicate,
        CharacterUvError::OrdinalMismatch {
            expected: 1,
            received: 0,
        },
    );

    let mut relabeled = reversed;
    relabeled[0].ordinal = 0;
    relabeled[1].ordinal = 1;
    reject(
        &cache,
        &relabeled,
        CharacterUvError::RendererMismatch { ordinal: 0 },
    );
}

#[test]
fn renderer_and_mesh_both_require_every_identity_field() {
    let cache = cache(2);
    let edits: [fn(&mut ObjectIdentity); 5] = [
        |id| id.serialized_file = "other.assets".into(),
        |id| id.path_id += 1,
        |id| id.class_id += 1,
        |id| id.object_bytes += 1,
        |id| id.object_sha256[31] ^= 0x80,
    ];

    for edit in edits {
        let skin = &cache.data().skins[1];
        let mut renderer = skin.renderer.clone();
        let mut mesh = skin.mesh.clone();
        edit(&mut renderer);
        edit(&mut mesh);
        let mut inputs = [row(&cache, 0, &UV_A), row(&cache, 1, &UV_B)];
        inputs[1].renderer = &renderer;
        reject(
            &cache,
            &inputs,
            CharacterUvError::RendererMismatch { ordinal: 1 },
        );
        inputs[1].renderer = &skin.renderer;
        inputs[1].mesh = &mesh;
        reject(
            &cache,
            &inputs,
            CharacterUvError::MeshMismatch { ordinal: 1 },
        );
    }
}

#[test]
fn any_non_finite_component_at_the_end_of_the_second_skin_fails_admission() {
    let cache = cache(2);
    for channel in 0..2 {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut last_uv = UV_B;
            last_uv[3][channel] = value;
            let inputs = [row(&cache, 0, &UV_A), row(&cache, 1, &last_uv)];
            reject(
                &cache,
                &inputs,
                CharacterUvError::NonFiniteUv {
                    ordinal: 1,
                    vertex: 3,
                    channel,
                },
            );
        }
    }
}
