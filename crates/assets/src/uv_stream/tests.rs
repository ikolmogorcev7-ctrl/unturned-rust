use super::{UvStreamError, decode, encode, pair_bytes, preflight};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
};
use sha2::{Digest, Sha256};

const UV_SMALL: [[f32; 2]; 3] = [[-0.0, 1.0], [0.25, -0.5], [f32::MAX, f32::from_bits(1)]];
const UV_SEAM: [[f32; 2]; 4] = [
    [-0.0, 0.0],
    [-4.25, 2.5],
    [f32::MIN, f32::MAX],
    [1.25, -2.0],
];
const UV_SECOND: [[f32; 2]; 4] = [
    [0.75, -0.125],
    [0.0, -0.0],
    [f32::from_bits(0x8000_0001), f32::from_bits(1)],
    [13.0, 8.5],
];

// Fixed bytes prepared independently from the wire contract. The cache key and
// raw SHA-256 were calculated from the authored fixture with Node's crypto,
// with neither Rust encoder involved. Fields are grouped in wire order.
#[rustfmt::skip]
const GOLDEN: [u8; 108] = [
    0x55, 0x56, 0x50, 0x41, 0x49, 0x52, 0x30, 0x31, // UVPAIR01
    0xfc, 0xb5, 0x69, 0x9a, 0xa5, 0x0c, 0xf7, 0x20, // position generation
    0x7f, 0xf3, 0xc1, 0x38, 0x5a, 0x64, 0xfa, 0x80,
    0xf4, 0x1a, 0x9b, 0xef, 0x67, 0xed, 0x9b, 0x23,
    0x20, 0xf0, 0x97, 0xdd, 0xbd, 0x41, 0x4a, 0xcb,
    0x01, 0x00, 0x00, 0x00,                         // one mesh
    0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, // ordinal 0, three vertices
    0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x80, 0x3f, // -0, 1
    0x00, 0x00, 0x80, 0x3e, 0x00, 0x00, 0x00, 0xbf, // 0.25, -0.5
    0xff, 0xff, 0x7f, 0x7f, 0x01, 0x00, 0x00, 0x00, // max finite, min subnormal
    0x79, 0x65, 0x52, 0xc6, 0xe1, 0xdd, 0x6f, 0xa6, // SHA-256
    0xcc, 0xcc, 0x32, 0x77, 0x3f, 0x46, 0x2a, 0x1c,
    0x0b, 0xae, 0x77, 0x53, 0x33, 0xcf, 0x65, 0x2d,
    0x36, 0x26, 0x0e, 0x2f, 0x76, 0x8e, 0x58, 0x39,
];

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "stream-shape.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x61; 32],
    }
}

fn cache(vertex_counts: &[usize]) -> PositionOnlyCharacterCache {
    let one = 1.0_f32.to_bits();
    let nodes = (0..vertex_counts.len())
        .map(|ordinal| NodeInput {
            transform: identity(-10 - ordinal as i64, 4),
            owner: identity(10 + ordinal as i64, 1),
            parent: (ordinal != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, one],
            scale_bits: [one; 3],
        })
        .collect();
    let skins = vertex_counts
        .iter()
        .enumerate()
        .map(|(ordinal, &count)| {
            let mut positions_bits = vec![[0, 0, 0]; count];
            positions_bits[1][0] = one;
            positions_bits[2][1] = one;
            let triangle_indices = if count == 3 {
                vec![0, 1, 2]
            } else {
                // Slots 0 and 3 share a position, but each belongs to its own triangle.
                vec![0, 1, 2, 3, 2, 1]
            };
            let index_count = triangle_indices.len() as u32;
            SkinInput {
                renderer: identity(100 + ordinal as i64, 137),
                mesh: identity(200 + ordinal as i64, 43),
                renderer_node: ordinal as u32,
                root_bone_node: 0,
                palette_nodes: vec![0],
                bind_rows_bits: vec![[one, 0, 0, 0, 0, one, 0, 0, 0, 0, one, 0, 0, 0, 0, one]],
                positions_bits,
                influence_dimension: 2,
                weight_bits: [one, 0].repeat(count),
                palette_slots: vec![0; count * 2],
                source_index_count: index_count,
                triangle_indices,
                submeshes: vec![SubmeshInput {
                    ordinal: 0,
                    output_start: 0,
                    output_count: index_count,
                    first_byte: 0,
                    index_count,
                    topology: 0,
                    base_vertex: 0,
                    first_vertex: 0,
                    vertex_count: count as u32,
                }],
            }
        })
        .collect();
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [0x11; 32],
            graph: [0x22; 32],
            geometry: [0x33; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/stream-shape.assets".into(),
            bytes: 4096,
            sha256: [0x51; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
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

fn encode_rows(cache: &PositionOnlyCharacterCache, rows: &[SkinUvInput<'_>]) -> Vec<u8> {
    let view = CharacterUvView::validate(cache, *cache.generation(), rows).unwrap();
    encode(&view).unwrap()
}

fn assert_pair_bits(actual: &[[f32; 2]], expected: &[[f32; 2]]) {
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
    }
}

fn update_digest(bytes: &mut [u8]) {
    let (body, digest) = bytes.split_at_mut(bytes.len() - 32);
    digest.copy_from_slice(&Sha256::digest(body));
}

fn set_word(bytes: &mut [u8], offset: usize, word: u32) {
    bytes[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    update_digest(bytes);
}

fn assert_refusal(input: &[u8], cache: &PositionOnlyCharacterCache, expected: UvStreamError) {
    assert_eq!(
        decode(input, cache, *cache.generation()).err(),
        Some(expected)
    );
}

#[test]
fn one_mesh_matches_the_independent_golden_bytes_in_both_directions() {
    let cache = cache(&[3]);
    assert_eq!(cache.generation().as_slice(), &GOLDEN[8..40]);
    assert_eq!(encode_rows(&cache, &[row(&cache, 0, &UV_SMALL)]), GOLDEN);

    let decoded = decode(&GOLDEN, &cache, *cache.generation()).unwrap();
    assert_eq!(decoded.skin_count(), 1);
    assert_eq!(decoded.generation(), cache.generation());
    assert!(decoded.skin(1).is_none());
    assert!(decoded.skin(usize::MAX).is_none());
    let skin = decoded.skin(0).unwrap();
    assert_eq!(skin.ordinal, 0);
    assert_pair_bits(skin.uv, &UV_SMALL);
    assert!(std::ptr::eq(skin.renderer, &cache.data().skins[0].renderer));
    assert!(std::ptr::eq(skin.mesh, &cache.data().skins[0].mesh));
    assert_eq!(encode_rows(&cache, &[skin]), GOLDEN);
}

#[test]
fn two_equal_length_meshes_keep_seams_bits_identities_and_ordinals() {
    let cache = cache(&[4, 4]);
    let rows = [row(&cache, 0, &UV_SEAM), row(&cache, 1, &UV_SECOND)];
    let bytes = encode_rows(&cache, &rows);
    assert_eq!(bytes.len(), 156);
    let decoded = decode(&bytes, &cache, *cache.generation()).unwrap();
    assert_eq!(decoded.skin_count(), 2);

    let skins = [decoded.skin(0).unwrap(), decoded.skin(1).unwrap()];
    for (ordinal, (skin, original)) in skins.iter().zip(&rows).enumerate() {
        assert_eq!(skin.ordinal, ordinal);
        assert!(std::ptr::eq(skin.renderer, original.renderer));
        assert!(std::ptr::eq(skin.mesh, original.mesh));
        assert_pair_bits(skin.uv, original.uv);
        assert!(std::ptr::eq(skin.uv, decoded.skin(ordinal).unwrap().uv));
    }
    let positions = &cache.data().skins[0].positions_bits;
    assert_eq!(positions[0], positions[3]);
    assert_ne!(skins[0].uv[0], skins[0].uv[3]);
    assert_eq!(encode_rows(&cache, &skins), bytes);
}

#[test]
fn every_shorter_prefix_of_the_small_stream_is_rejected() {
    let cache = cache(&[3]);
    for end in 0..GOLDEN.len() {
        assert!(
            decode(&GOLDEN[..end], &cache, *cache.generation()).is_err(),
            "accepted a prefix of {end} bytes"
        );
    }
    // A valid digest over an incomplete body must not hide a missing last V byte.
    let mut missing_v = GOLDEN.to_vec();
    missing_v.remove(75);
    update_digest(&mut missing_v);
    assert_refusal(
        &missing_v,
        &cache,
        UvStreamError::Truncated { ordinal: Some(0) },
    );
}

#[test]
fn trailing_data_is_rejected_even_with_a_recomputed_digest() {
    let cache = cache(&[3]);
    let mut outside_digest = GOLDEN.to_vec();
    outside_digest.push(0xa5);
    assert!(decode(&outside_digest, &cache, *cache.generation()).is_err());

    let mut inside_digest = GOLDEN.to_vec();
    inside_digest.insert(76, 0xa5);
    update_digest(&mut inside_digest);
    assert_refusal(&inside_digest, &cache, UvStreamError::TrailingBytes);
}

#[test]
fn magic_version_and_all_three_generation_values_must_agree() {
    let cache = cache(&[3]);
    for (offset, replacement) in [(0, b'X'), (7, b'2')] {
        let mut bytes = GOLDEN;
        bytes[offset] = replacement;
        update_digest(&mut bytes);
        assert_refusal(&bytes, &cache, UvStreamError::BadMagic);
    }

    let mut wrong_generation = *cache.generation();
    wrong_generation[0] ^= 0x80;
    assert_eq!(
        decode(&GOLDEN, &cache, wrong_generation).err(),
        Some(UvStreamError::GenerationMismatch)
    );
    let mut mismatched_header = GOLDEN;
    mismatched_header[8..40].copy_from_slice(&wrong_generation);
    update_digest(&mut mismatched_header);
    assert_refusal(
        &mismatched_header,
        &cache,
        UvStreamError::GenerationMismatch,
    );
    // Agreement between a modified header and the supplied key cannot override the cache.
    assert_eq!(
        decode(&mismatched_header, &cache, wrong_generation).err(),
        Some(UvStreamError::GenerationMismatch)
    );
}

#[test]
fn invalid_mesh_and_vertex_counts_fail_after_resigning() {
    let cache = cache(&[3]);
    for count in [0, 2, 3, u32::MAX] {
        let mut bytes = GOLDEN;
        set_word(&mut bytes, 40, count);
        assert_refusal(
            &bytes,
            &cache,
            UvStreamError::MeshCountMismatch {
                expected: 1,
                received: count,
            },
        );
    }
    for count in [0, 2, 4, 50_000] {
        let mut bytes = GOLDEN;
        set_word(&mut bytes, 48, count);
        assert_refusal(
            &bytes,
            &cache,
            UvStreamError::VertexCountMismatch {
                ordinal: 0,
                expected: 3,
                received: count as usize,
            },
        );
    }
    for count in [50_001, u32::MAX] {
        let mut bytes = GOLDEN;
        set_word(&mut bytes, 48, count);
        assert_refusal(
            &bytes,
            &cache,
            UvStreamError::VertexLimit {
                ordinal: 0,
                count: count as usize,
            },
        );
    }
    assert_eq!(pair_bytes(50_000, 1), Ok(400_000));
    assert_eq!(
        pair_bytes(usize::MAX, 1),
        Err(UvStreamError::LengthOverflow { ordinal: Some(1) })
    );
}

#[test]
fn equal_size_records_cannot_move_or_repeat_their_ordinals() {
    let cache = cache(&[4, 4]);
    let bytes = encode_rows(
        &cache,
        &[row(&cache, 0, &UV_SEAM), row(&cache, 1, &UV_SECOND)],
    );
    let mut duplicate = bytes.clone();
    set_word(&mut duplicate, 84, 0);
    assert_refusal(
        &duplicate,
        &cache,
        UvStreamError::OrdinalMismatch {
            expected: 1,
            received: 0,
        },
    );

    let mut swapped = bytes;
    swapped[44..124].rotate_left(40);
    update_digest(&mut swapped);
    assert_refusal(
        &swapped,
        &cache,
        UvStreamError::OrdinalMismatch {
            expected: 0,
            received: 1,
        },
    );
}

#[test]
fn a_damaged_digest_or_nonfinite_last_v_component_is_rejected() {
    let cache = cache(&[4, 4]);
    let bytes = encode_rows(
        &cache,
        &[row(&cache, 0, &UV_SEAM), row(&cache, 1, &UV_SECOND)],
    );
    let mut damaged_digest = bytes.clone();
    damaged_digest[155] ^= 0x80;
    assert_refusal(&damaged_digest, &cache, UvStreamError::DigestMismatch);

    for (offset, ordinal, vertex, channel) in [(52, 0, 0, 0), (120, 1, 3, 1)] {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bytes = bytes.clone();
            set_word(&mut bytes, offset, value.to_bits());
            let error = UvStreamError::NonFiniteUv {
                ordinal,
                vertex,
                channel,
            };
            let preflight_error = preflight(&bytes, &cache, *cache.generation()).err();
            assert_eq!(preflight_error.as_ref(), Some(&error));
            assert_refusal(&bytes, &cache, error);
        }
    }
}

#[test]
fn a_recomputed_digest_does_not_authenticate_intra_mesh_vertex_order() {
    let cache = cache(&[3]);
    let mut reordered = GOLDEN;
    reordered[52..76].rotate_left(8);
    assert_refusal(&reordered, &cache, UvStreamError::DigestMismatch);

    update_digest(&mut reordered);
    let decoded = decode(&reordered, &cache, *cache.generation()).unwrap();
    let expected = [UV_SMALL[1], UV_SMALL[2], UV_SMALL[0]];
    let skin = decoded.skin(0).unwrap();
    assert_pair_bits(skin.uv, &expected);
    assert_eq!(encode_rows(&cache, &[skin]), reordered);
}

#[test]
fn maximum_stream_roundtrips_and_one_extra_byte_hits_the_envelope_cap() {
    let cache = cache(&[50_000, 50_000]);
    let left = vec![[0.25, -0.0]; 50_000];
    let right = vec![[-2.0, f32::MAX]; 50_000];
    let rows = [row(&cache, 0, &left), row(&cache, 1, &right)];
    let mut bytes = encode_rows(&cache, &rows);
    assert_eq!(bytes.len(), 800_092);
    let decoded = decode(&bytes, &cache, *cache.generation()).unwrap();
    bytes.push(0); // Decoded pairs own their storage independently of input bytes.
    assert_pair_bits(decoded.skin(0).unwrap().uv, &left);
    assert_pair_bits(decoded.skin(1).unwrap().uv, &right);
    assert_refusal(&bytes, &cache, UvStreamError::TooLarge { bytes: 800_093 });
}
