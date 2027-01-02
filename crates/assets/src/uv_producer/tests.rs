use super::{ProducerMesh, ProducerVertex, UvProducerError, encode, preflight};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
    uv_stream,
};

const ONE: u32 = 1.0_f32.to_bits();
const NEGATIVE_ZERO: u32 = (-0.0_f32).to_bits();
const TRIANGLES: [u32; 6] = [0, 1, 2, 3, 2, 1];
const UV_SEAM: [[f32; 2]; 4] = [
    [-0.0, 0.0],
    [0.25, 0.75],
    [f32::MIN, f32::MAX],
    [1.25, -2.0],
];
const UV_SECOND: [[f32; 2]; 4] = [
    [0.5, 0.875],
    [1.5, -4.25],
    [f32::from_bits(1), f32::from_bits(0x8000_0001)],
    [13.0, -0.0],
];

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "producer-test.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x51; 32],
    }
}

fn cache(skin_count: usize, vertex_count: usize) -> PositionOnlyCharacterCache {
    let nodes = (0..skin_count)
        .map(|ordinal| NodeInput {
            transform: identity(-1 - ordinal as i64, 4),
            owner: identity(10 + ordinal as i64, 1),
            parent: (ordinal != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        })
        .collect();
    let skins = (0..skin_count)
        .map(|ordinal| {
            let mut positions = vec![[NEGATIVE_ZERO, 0, 0]; vertex_count];
            positions[1][0] = ONE;
            positions[2][1] = ONE;
            SkinInput {
                renderer: identity(100 + ordinal as i64, 137),
                mesh: identity(200 + ordinal as i64, 43),
                renderer_node: ordinal as u32,
                root_bone_node: 0,
                palette_nodes: vec![0],
                bind_rows_bits: vec![[ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]],
                // Vertices 0 and 3 share the exact same position on a UV seam.
                positions_bits: positions,
                influence_dimension: 2,
                weight_bits: [ONE, 0].repeat(vertex_count),
                palette_slots: vec![0; vertex_count * 2],
                source_index_count: TRIANGLES.len() as u32,
                triangle_indices: TRIANGLES.to_vec(),
                submeshes: vec![SubmeshInput {
                    ordinal: 0,
                    output_start: 0,
                    output_count: TRIANGLES.len() as u32,
                    first_byte: 0,
                    index_count: TRIANGLES.len() as u32,
                    topology: 0,
                    base_vertex: 0,
                    first_vertex: 0,
                    vertex_count: vertex_count as u32,
                }],
            }
        })
        .collect();
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/producer-test.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn vertices(
    cache: &PositionOnlyCharacterCache,
    ordinal: usize,
    pairs: impl IntoIterator<Item = [f32; 2]>,
) -> Vec<ProducerVertex> {
    cache.data().skins[ordinal]
        .positions_bits
        .iter()
        .copied()
        .zip(pairs)
        .enumerate()
        .map(|(source_index, (position_bits, uv))| ProducerVertex {
            source_index,
            position_bits,
            uv,
        })
        .collect()
}

fn mesh<'a>(
    cache: &'a PositionOnlyCharacterCache,
    ordinal: usize,
    vertices: &'a [ProducerVertex],
) -> ProducerMesh<'a> {
    let skin = &cache.data().skins[ordinal];
    ProducerMesh {
        ordinal,
        renderer: &skin.renderer,
        mesh: &skin.mesh,
        triangle_indices: &skin.triangle_indices,
        vertices,
    }
}

fn assert_pair_bits(actual: &[[f32; 2]], expected: &[[f32; 2]]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
    }
}

fn assert_rejected(
    cache: &PositionOnlyCharacterCache,
    meshes: &[ProducerMesh<'_>],
    expected: UvProducerError,
) {
    let generation = *cache.generation();
    assert_eq!(
        preflight(cache, generation, meshes).err().as_ref(),
        Some(&expected)
    );
    assert_eq!(encode(cache, generation, meshes).err(), Some(expected));
}

fn assert_existing_codec(
    cache: &PositionOnlyCharacterCache,
    meshes: &[ProducerMesh<'_>],
    expected_uvs: &[&[[f32; 2]]],
) -> Vec<u8> {
    let generation = *cache.generation();
    let inputs: Vec<_> = expected_uvs
        .iter()
        .enumerate()
        .map(|(ordinal, uv)| {
            let skin = &cache.data().skins[ordinal];
            SkinUvInput {
                ordinal,
                renderer: &skin.renderer,
                mesh: &skin.mesh,
                uv,
            }
        })
        .collect();
    let view = CharacterUvView::validate(cache, generation, &inputs).unwrap();
    let expected_stream = uv_stream::encode(&view).unwrap();
    let stream = encode(cache, generation, meshes).unwrap();
    assert_eq!(stream, expected_stream);

    let decoded = uv_stream::decode(&stream, cache, generation).unwrap();
    assert_eq!(decoded.skin_count(), expected_uvs.len());
    assert_eq!(decoded.generation(), &generation);
    for (ordinal, expected) in expected_uvs.iter().enumerate() {
        let skin = decoded.skin(ordinal).unwrap();
        assert_eq!(skin.ordinal, ordinal);
        assert!(std::ptr::eq(
            skin.renderer,
            &cache.data().skins[ordinal].renderer
        ));
        assert!(std::ptr::eq(skin.mesh, &cache.data().skins[ordinal].mesh));
        assert_pair_bits(skin.uv, expected);
    }
    assert!(decoded.skin(expected_uvs.len()).is_none());
    stream
}

#[test]
fn one_mesh_matches_the_existing_encoder_and_keeps_both_sides_of_the_seam() {
    let cache = cache(1, 4);
    let authored = vertices(&cache, 0, UV_SEAM);
    assert_eq!(authored[0].position_bits, authored[3].position_bits);
    assert_ne!(authored[0].uv, authored[3].uv);

    let mut input = mesh(&cache, 0, &authored);
    let renderer = input.renderer.clone();
    let mesh_identity = input.mesh.clone();
    input.renderer = &renderer;
    input.mesh = &mesh_identity;
    assert_existing_codec(&cache, &[input], &[&UV_SEAM]);
}

#[test]
fn two_meshes_of_equal_size_keep_their_own_uvs_and_encode_repeatably() {
    let cache = cache(2, 4);
    let first = vertices(&cache, 0, UV_SEAM);
    let second = vertices(&cache, 1, UV_SECOND);
    let inputs = [mesh(&cache, 0, &first), mesh(&cache, 1, &second)];
    let bytes = assert_existing_codec(&cache, &inputs, &[&UV_SEAM, &UV_SECOND]);
    assert_eq!(encode(&cache, *cache.generation(), &inputs).unwrap(), bytes);
}

#[test]
fn whole_meshes_of_equal_size_cannot_swap_slots_or_repeat_an_ordinal() {
    let cache = cache(2, 4);
    let first = vertices(&cache, 0, UV_SEAM);
    let second = vertices(&cache, 1, UV_SECOND);
    let mut inputs = [mesh(&cache, 1, &second), mesh(&cache, 0, &first)];
    assert_rejected(
        &cache,
        &inputs,
        UvProducerError::OrdinalMismatch {
            expected: 0,
            received: 1,
        },
    );
    inputs[0].ordinal = 0;
    inputs[1].ordinal = 1;
    assert_rejected(
        &cache,
        &inputs,
        UvProducerError::RendererMismatch { ordinal: 0 },
    );
    let mut inputs = [mesh(&cache, 0, &first), mesh(&cache, 1, &second)];
    inputs[1].ordinal = 0;
    assert_rejected(
        &cache,
        &inputs,
        UvProducerError::OrdinalMismatch {
            expected: 1,
            received: 0,
        },
    );
}

#[test]
fn wrong_generation_is_rejected_with_other_input_unchanged() {
    let cache = cache(1, 4);
    let authored = vertices(&cache, 0, UV_SEAM);
    let inputs = [mesh(&cache, 0, &authored)];
    let mut generation = *cache.generation();
    generation[31] ^= 0x80;
    assert_eq!(
        preflight(&cache, generation, &inputs),
        Err(UvProducerError::GenerationMismatch)
    );
    assert_eq!(
        encode(&cache, generation, &inputs).err(),
        Some(UvProducerError::GenerationMismatch)
    );
}

#[test]
fn both_identities_compare_every_object_field() {
    let cache = cache(2, 4);
    let first = vertices(&cache, 0, UV_SEAM);
    let second = vertices(&cache, 1, UV_SECOND);
    let edits: [fn(&mut ObjectIdentity); 5] = [
        |id| id.serialized_file = "other.assets".into(),
        |id| id.path_id += 1,
        |id| id.class_id += 1,
        |id| id.object_bytes += 1,
        |id| id.object_sha256[31] ^= 0x80,
    ];

    for edit in edits {
        let second_mesh = mesh(&cache, 1, &second);
        let mut renderer = second_mesh.renderer.clone();
        let mut mesh_identity = second_mesh.mesh.clone();
        edit(&mut renderer);
        edit(&mut mesh_identity);

        let mut inputs = [mesh(&cache, 0, &first), second_mesh];
        inputs[1].renderer = &renderer;
        assert_rejected(
            &cache,
            &inputs,
            UvProducerError::RendererMismatch { ordinal: 1 },
        );

        inputs[1].renderer = second_mesh.renderer;
        inputs[1].mesh = &mesh_identity;
        assert_rejected(
            &cache,
            &inputs,
            UvProducerError::MeshMismatch { ordinal: 1 },
        );
    }
}

#[test]
fn mesh_vertex_and_triangle_counts_must_match_exactly() {
    let cache = cache(2, 4);
    let first = vertices(&cache, 0, UV_SEAM);
    let second = vertices(&cache, 1, UV_SECOND);
    let inputs = [mesh(&cache, 0, &first), mesh(&cache, 1, &second)];
    let extra_mesh = [inputs[0], inputs[1], inputs[0]];
    for wrong in [&inputs[..0], &inputs[..1], extra_mesh.as_slice()] {
        assert_rejected(
            &cache,
            wrong,
            UvProducerError::MeshCountMismatch {
                expected: 2,
                received: wrong.len(),
            },
        );
    }

    let mut wrong = inputs;
    let mut extra_vertex = second.clone();
    extra_vertex.push(second[0]);
    for vertices in [&second[..3], extra_vertex.as_slice()] {
        wrong[1].vertices = vertices;
        assert_rejected(
            &cache,
            &wrong,
            UvProducerError::VertexCountMismatch {
                ordinal: 1,
                expected: 4,
                received: vertices.len(),
            },
        );
    }

    let mut wrong = inputs;
    let extra_triangle = [0, 1, 2, 3, 2, 1, 0, 1, 2];
    for indices in [&TRIANGLES[..3], extra_triangle.as_slice()] {
        wrong[1].triangle_indices = indices;
        assert_rejected(
            &cache,
            &wrong,
            UvProducerError::IndexCountMismatch {
                ordinal: 1,
                expected: 6,
                received: indices.len(),
            },
        );
    }
}

#[test]
fn triangle_order_and_each_index_must_match_even_at_equal_lengths() {
    let cache = cache(1, 4);
    let authored = vertices(&cache, 0, UV_SEAM);
    let mut reordered = TRIANGLES;
    reordered.swap(1, 2);
    let mut input = mesh(&cache, 0, &authored);
    input.triangle_indices = &reordered;
    assert_rejected(
        &cache,
        &[input],
        UvProducerError::IndexMismatch {
            ordinal: 0,
            index: 1,
            expected: 1,
            received: 2,
        },
    );

    let mut wrong_index = TRIANGLES;
    wrong_index[5] = u32::MAX;
    input.triangle_indices = &wrong_index;
    assert_rejected(
        &cache,
        &[input],
        UvProducerError::IndexMismatch {
            ordinal: 0,
            index: 5,
            expected: 1,
            received: u32::MAX,
        },
    );
}

#[test]
fn swapping_whole_vertex_records_at_equal_positions_fails_the_source_index_check() {
    let cache = cache(1, 4);
    let mut authored = vertices(&cache, 0, UV_SEAM);
    authored.swap(0, 3);

    assert_eq!(
        authored[0].position_bits,
        cache.data().skins[0].positions_bits[0]
    );
    assert_rejected(
        &cache,
        &[mesh(&cache, 0, &authored)],
        UvProducerError::SourceIndexMismatch {
            ordinal: 0,
            vertex: 0,
            received: 3,
        },
    );
}

#[test]
fn position_bits_must_match_including_the_sign_of_zero() {
    let cache = cache(1, 4);
    let mut authored = vertices(&cache, 0, UV_SEAM);
    authored[0].position_bits[0] = 0.0_f32.to_bits();
    assert_rejected(
        &cache,
        &[mesh(&cache, 0, &authored)],
        UvProducerError::PositionMismatch {
            ordinal: 0,
            vertex: 0,
            axis: 0,
        },
    );

    let mut authored = vertices(&cache, 0, UV_SEAM);
    authored.swap(1, 2);
    authored[1].source_index = 1;
    authored[2].source_index = 2;
    assert_rejected(
        &cache,
        &[mesh(&cache, 0, &authored)],
        UvProducerError::PositionMismatch {
            ordinal: 0,
            vertex: 1,
            axis: 0,
        },
    );
}

#[test]
fn invalid_components_in_the_last_vertex_of_the_second_mesh_fail_preflight() {
    let cache = cache(2, 4);
    let first = vertices(&cache, 0, UV_SEAM);
    let second = vertices(&cache, 1, UV_SECOND);
    for (channel, value) in [(0, f32::INFINITY), (1, f32::NEG_INFINITY), (1, f32::NAN)] {
        let mut invalid = second.clone();
        invalid[3].uv[channel] = value;
        assert_rejected(
            &cache,
            &[mesh(&cache, 0, &first), mesh(&cache, 1, &invalid)],
            UvProducerError::NonFiniteUv {
                ordinal: 1,
                vertex: 3,
                channel,
            },
        );
    }

    let mut invalid = second;
    invalid[3].source_index = usize::MAX;
    assert_rejected(
        &cache,
        &[mesh(&cache, 0, &first), mesh(&cache, 1, &invalid)],
        UvProducerError::SourceIndexMismatch {
            ordinal: 1,
            vertex: 3,
            received: usize::MAX,
        },
    );
}

#[test]
fn changing_only_uvs_can_still_produce_a_valid_stream() {
    let cache = cache(1, 4);
    let mut authored = vertices(&cache, 0, UV_SEAM);
    let generation = *cache.generation();
    let original = encode(&cache, generation, &[mesh(&cache, 0, &authored)]).unwrap();

    // The positions, ordinals and triangle indices still match after this edit.
    let mut replacement = UV_SEAM;
    replacement.swap(0, 3);
    for (vertex, uv) in authored.iter_mut().zip(replacement) {
        vertex.uv = uv;
    }
    let stream = assert_existing_codec(&cache, &[mesh(&cache, 0, &authored)], &[&replacement]);
    assert_ne!(stream, original);
}

#[test]
fn maximum_cache_produces_the_maximum_stream_and_an_extra_vertex_is_rejected() {
    let cache = cache(2, 50_000);
    let pairs = [[-0.0, 1.25], [0.75, -1.0]];
    let first = vertices(&cache, 0, std::iter::repeat_n(pairs[0], 50_000));
    let mut second = vertices(&cache, 1, std::iter::repeat_n(pairs[1], 50_000));

    let inputs = [mesh(&cache, 0, &first), mesh(&cache, 1, &second)];
    let bytes = encode(&cache, *cache.generation(), &inputs).unwrap();
    assert_eq!(bytes.len(), 800_092);
    let decoded = uv_stream::decode(&bytes, &cache, *cache.generation()).unwrap();
    for (ordinal, expected) in pairs.into_iter().enumerate() {
        let uv = decoded.skin(ordinal).unwrap().uv;
        assert_eq!(uv.len(), 50_000);
        assert!(
            uv.iter()
                .all(|pair| pair.map(f32::to_bits) == expected.map(f32::to_bits))
        );
    }

    second.push(ProducerVertex {
        source_index: 50_000,
        position_bits: [0; 3],
        uv: pairs[1],
    });
    let too_large = [mesh(&cache, 0, &first), mesh(&cache, 1, &second)];
    assert_rejected(
        &cache,
        &too_large,
        UvProducerError::VertexCountMismatch {
            ordinal: 1,
            expected: 50_000,
            received: 50_001,
        },
    );
}
