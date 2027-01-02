use super::{SurfacePayloadError, decode, uv_sha256};
use crate::{
    cache::character::{
        self, CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_surface::CharacterSurfaceError,
    rig_source::ObjectIdentity,
    uv_stream::{self, DecodedUv},
};
use sha2::{Digest, Sha256};

const ONE: u32 = 1.0_f32.to_bits();
const POSITIONS: [[u32; 3]; 3] = [[0; 3], [ONE, 0, 0], [0, ONE, 0]];
const UV: [[[f32; 2]; 3]; 2] = [
    [[-0.0, 0.125], [0.875, 0.125], [0.125, 0.875]],
    [[0.375, 0.75], [0.625, 0.75], [0.375, 0.25]],
];
const PIXELS: [[u8; 16]; 2] = [
    [
        11, 27, 38, 255, 75, 58, 25, 255, 148, 32, 63, 255, 45, 93, 88, 255,
    ],
    [
        34, 91, 52, 255, 23, 48, 65, 255, 45, 67, 83, 255, 87, 12, 97, 255,
    ],
];
const COLOUR_HEADER: usize = 76;
const RECORD_HEADER: usize = 44;
const SECOND_RECORD: usize = COLOUR_HEADER + RECORD_HEADER + PIXELS[0].len();
const PIXEL_BUDGET: usize = 32 * 1024 * 1024;

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "surface-payload.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x42; 32],
    }
}

fn cache(skin_count: usize) -> PositionOnlyCharacterCache {
    let nodes = (0..skin_count)
        .map(|ordinal| NodeInput {
            transform: identity(10 + ordinal as i64, 4),
            owner: identity(20 + ordinal as i64, 1),
            parent: (ordinal != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        })
        .collect();
    let skins = (0..skin_count)
        .map(|ordinal| SkinInput {
            renderer: identity(30 + ordinal as i64, 137),
            mesh: identity(40 + ordinal as i64, 43),
            renderer_node: ordinal as u32,
            root_bone_node: 0,
            palette_nodes: vec![0],
            bind_rows_bits: vec![[ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]],
            positions_bits: POSITIONS.to_vec(),
            influence_dimension: 2,
            weight_bits: [ONE, 0].repeat(POSITIONS.len()),
            palette_slots: vec![0; POSITIONS.len() * 2],
            source_index_count: 3,
            triangle_indices: vec![0, 1, 2],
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
        })
        .collect();
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/surface-payload.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn uv_file(cache: &PositionOnlyCharacterCache, rows: &[[[f32; 2]; 3]]) -> Vec<u8> {
    let mut bytes = b"UVPAIR01".to_vec();
    bytes.extend_from_slice(cache.generation());
    bytes.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    for (ordinal, row) in rows.iter().enumerate() {
        bytes.extend_from_slice(&(ordinal as u32).to_le_bytes());
        bytes.extend_from_slice(&(row.len() as u32).to_le_bytes());
        for &[u, v] in row {
            bytes.extend_from_slice(&u.to_le_bytes());
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let trailer = digest(&bytes);
    bytes.extend_from_slice(&trailer);
    bytes
}

fn texture_record(bytes: &mut Vec<u8>, ordinal: u32, width: u32, height: u32, pixels: &[u8]) {
    bytes.extend_from_slice(&ordinal.to_le_bytes());
    let start = bytes.len();
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    let mut key = Sha256::new();
    key.update(&bytes[start..]);
    key.update(pixels);
    bytes.extend_from_slice(&key.finalize());
    bytes.extend_from_slice(pixels);
}

fn colour_file(cache: &PositionOnlyCharacterCache, uv: &[u8]) -> Vec<u8> {
    let mut bytes = b"SURFRG01".to_vec();
    bytes.extend_from_slice(cache.generation());
    bytes.extend_from_slice(&digest(uv));
    let count = cache.data().skins.len();
    bytes.extend_from_slice(&(count as u32).to_le_bytes());
    for (ordinal, pixels) in PIXELS[..count].iter().enumerate() {
        texture_record(&mut bytes, ordinal as u32, 2, 2, pixels);
    }
    bytes
}

fn assert_decode_error(
    bytes: &[u8],
    decoded: &DecodedUv<'_>,
    uv_key: [u8; 32],
    error: SurfacePayloadError,
) {
    // Internal framing violations must survive the independent file hash gate.
    assert_eq!(
        decode(bytes, decoded, digest(bytes), uv_key).err(),
        Some(error)
    );
}

#[test]
fn one_and_two_textures_keep_uv_identities_and_pixels_borrowed_in_order() {
    for count in [1, 2] {
        let cache = cache(count);
        let uv = uv_file(&cache, &UV[..count]);
        assert_eq!(uv_sha256(&uv), digest(&uv));
        assert_ne!(uv_sha256(&uv), uv[uv.len() - 32..]);
        let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
        let colours = colour_file(&cache, &uv);
        let parsed = decode(&colours, &decoded, digest(&colours), uv_sha256(&uv)).unwrap();
        assert_eq!(parsed.inputs().len(), count);
        let checked = parsed.validate().unwrap();
        assert_eq!(checked.generation(), cache.generation());
        assert_eq!(checked.skin_count(), count);
        assert!(checked.skin(count).is_none());
        for (ordinal, expected_pixels) in PIXELS[..count].iter().enumerate() {
            let input = &parsed.inputs()[ordinal];
            let checked_skin = checked.skin(ordinal).unwrap();
            let decoded_skin = decoded.skin(ordinal).unwrap();
            let offset = COLOUR_HEADER + ordinal * (RECORD_HEADER + expected_pixels.len());
            let pixels =
                &colours[offset + RECORD_HEADER..offset + RECORD_HEADER + expected_pixels.len()];
            let original_skin = &cache.data().skins[ordinal];

            assert_eq!(input.ordinal, ordinal);
            assert!(std::ptr::eq(input.renderer, &original_skin.renderer));
            assert!(std::ptr::eq(input.mesh, &original_skin.mesh));
            assert!(std::ptr::eq(checked_skin.renderer, input.renderer));
            assert!(std::ptr::eq(checked_skin.mesh, input.mesh));
            assert!(std::ptr::eq(checked_skin.uv, decoded_skin.uv));
            assert_eq!(
                checked_skin.uv[0].map(f32::to_bits),
                UV[ordinal][0].map(f32::to_bits)
            );
            assert_eq!(
                (checked_skin.image.width, checked_skin.image.height),
                (2, 2)
            );
            assert_eq!(&checked_skin.image.pixels[..8], &expected_pixels[..8]);
            assert_eq!(&checked_skin.image.pixels[8..], &expected_pixels[8..]);
            assert!(std::ptr::eq(input.image.pixels, pixels));
            assert!(std::ptr::eq(checked_skin.image.pixels, pixels));
            assert_eq!(*checked_skin.sha256, input.expected_sha256);
        }
    }
}

#[test]
fn independent_file_key_generation_and_complete_uv_key_are_checked() {
    let cache = cache(2);
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let colours = colour_file(&cache, &uv);
    let uv_key = uv_sha256(&uv);

    let mut changed = colours.clone();
    changed[COLOUR_HEADER + RECORD_HEADER] ^= 1;
    assert_eq!(
        decode(&changed, &decoded, digest(&colours), uv_key).err(),
        Some(SurfacePayloadError::ColourDigestMismatch)
    );

    let mut changed = colours.clone();
    changed[8] ^= 1;
    assert_decode_error(
        &changed,
        &decoded,
        uv_key,
        SurfacePayloadError::GenerationMismatch,
    );

    let mut changed = colours.clone();
    changed[40] ^= 1;
    assert_decode_error(
        &changed,
        &decoded,
        uv_key,
        SurfacePayloadError::UvDigestMismatch,
    );

    let mut other_rows = UV;
    other_rows[1][1][0] = 0.25;
    let other_uv = uv_file(&cache, &other_rows);
    let other_decoded = uv_stream::decode(&other_uv, &cache, *cache.generation()).unwrap();
    assert_decode_error(
        &colours,
        &other_decoded,
        uv_sha256(&other_uv),
        SurfacePayloadError::UvDigestMismatch,
    );
    let trailer = uv[uv.len() - 32..].try_into().unwrap();
    assert_decode_error(
        &colours,
        &decoded,
        trailer,
        SurfacePayloadError::UvDigestMismatch,
    );
}

#[test]
fn framing_rejects_bad_magic_counts_permutations_and_a_late_bad_ordinal() {
    let cache = cache(2);
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let colours = colour_file(&cache, &uv);
    let uv_key = uv_sha256(&uv);

    let mut changed = colours.clone();
    changed[0] = b'X';
    assert_decode_error(&changed, &decoded, uv_key, SurfacePayloadError::BadMagic);

    for received in [0_u32, 1, 3, u32::MAX] {
        let mut changed = colours.clone();
        changed[72..COLOUR_HEADER].copy_from_slice(&received.to_le_bytes());
        assert_decode_error(
            &changed,
            &decoded,
            uv_key,
            SurfacePayloadError::TextureCount {
                expected: 2,
                received,
            },
        );
    }

    let mut swapped = colours[..COLOUR_HEADER].to_vec();
    swapped.extend_from_slice(&colours[SECOND_RECORD..]);
    swapped.extend_from_slice(&colours[COLOUR_HEADER..SECOND_RECORD]);
    assert_decode_error(
        &swapped,
        &decoded,
        uv_key,
        SurfacePayloadError::OrdinalMismatch {
            expected: 0,
            received: 1,
        },
    );

    let mut changed = colours;
    changed[SECOND_RECORD..SECOND_RECORD + 4].copy_from_slice(&0_u32.to_le_bytes());
    assert_decode_error(
        &changed,
        &decoded,
        uv_key,
        SurfacePayloadError::OrdinalMismatch {
            expected: 1,
            received: 0,
        },
    );
}

#[test]
fn incomplete_prefixes_and_unclaimed_tail_are_refused() {
    let cache = cache(2);
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let uv_key = uv_sha256(&uv);
    let mut colours = colour_file(&cache, &uv);

    for len in 0..colours.len() {
        let ordinal = if len < COLOUR_HEADER {
            None
        } else {
            Some(usize::from(len >= SECOND_RECORD))
        };
        assert_eq!(
            decode(&colours[..len], &decoded, digest(&colours[..len]), uv_key).err(),
            Some(SurfacePayloadError::Truncated { ordinal }),
            "accepted or misclassified a prefix of {len} bytes"
        );
    }

    colours.push(0);
    assert_decode_error(
        &colours,
        &decoded,
        uv_key,
        SurfacePayloadError::TrailingBytes,
    );
}

#[test]
fn dimensions_and_total_pixel_budget_are_checked_before_slicing() {
    let cache = cache(2);
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let uv_key = uv_sha256(&uv);
    let colours = colour_file(&cache, &uv);
    let dims = SECOND_RECORD + 4;

    let mut overflow = colours.clone();
    overflow[dims..dims + 8].fill(u8::MAX);
    assert_decode_error(
        &overflow,
        &decoded,
        uv_key,
        SurfacePayloadError::SizeOverflow { ordinal: 1 },
    );

    let mut at_limit = colours.clone();
    at_limit[dims..dims + 4].copy_from_slice(&4096_u32.to_le_bytes());
    at_limit[dims + 4..dims + 8].copy_from_slice(&2047_u32.to_le_bytes());
    // Dimensions under the aggregate limit get as far as the record length check.
    assert_decode_error(
        &at_limit,
        &decoded,
        uv_key,
        SurfacePayloadError::Truncated { ordinal: Some(1) },
    );

    let mut oversized = colours;
    oversized[dims..dims + 4].copy_from_slice(&4096_u32.to_le_bytes());
    oversized[dims + 4..dims + 8].copy_from_slice(&2048_u32.to_le_bytes());
    assert_decode_error(
        &oversized,
        &decoded,
        uv_key,
        SurfacePayloadError::TextureBudget {
            ordinal: 1,
            bytes: PIXEL_BUDGET + PIXELS[0].len(),
        },
    );
}

#[test]
fn oversized_file_is_rejected_even_with_a_stale_digest() {
    let cache = cache(1);
    let uv = uv_file(&cache, &UV[..1]);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let bytes = PIXEL_BUDGET + COLOUR_HEADER + 2 * RECORD_HEADER + 1;
    let oversized = vec![0; bytes];
    assert_eq!(
        decode(&oversized, &decoded, [0; 32], uv_sha256(&uv)).err(),
        Some(SurfacePayloadError::TooLarge { bytes })
    );
}

#[test]
fn opaque_and_image_key_checks_apply_to_the_last_texture_before_a_surface_exists() {
    let cache = cache(2);
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, *cache.generation()).unwrap();
    let uv_key = uv_sha256(&uv);
    let colours = colour_file(&cache, &uv);
    let last = colours.len() - 1;

    let mut non_opaque = colours[..SECOND_RECORD].to_vec();
    let mut pixels = PIXELS[1];
    pixels[15] = 254;
    texture_record(&mut non_opaque, 1, 2, 2, &pixels);
    let parsed = decode(&non_opaque, &decoded, digest(&non_opaque), uv_key).unwrap();
    assert_eq!(
        parsed.validate().err(),
        Some(CharacterSurfaceError::NonOpaque {
            ordinal: 1,
            pixel: 3,
            alpha: 254
        })
    );

    let mut other_image = colours.clone();
    other_image[last - 1] ^= 1;
    let parsed = decode(&other_image, &decoded, digest(&other_image), uv_key).unwrap();
    assert_eq!(
        parsed.validate().err(),
        Some(CharacterSurfaceError::DigestMismatch { ordinal: 1 })
    );

    let mut zero_dimension = colours[..SECOND_RECORD].to_vec();
    texture_record(&mut zero_dimension, 1, 0, 2, &[]);
    let parsed = decode(&zero_dimension, &decoded, digest(&zero_dimension), uv_key).unwrap();
    assert_eq!(
        parsed.validate().err(),
        Some(CharacterSurfaceError::ZeroDimension { ordinal: 1 })
    );

    let parsed = decode(&colours, &decoded, digest(&colours), uv_key).unwrap();
    assert_eq!(parsed.validate().unwrap().skin_count(), 2);
}

fn fixture_key(keys: &serde_json::Value, field: &str) -> [u8; 32] {
    let hex = keys[field].as_str().unwrap();
    assert_eq!(hex.len(), 64, "{field}");
    std::array::from_fn(|byte| u8::from_str_radix(&hex[byte * 2..byte * 2 + 2], 16).unwrap())
}

fn assert_qa_projection(positions: &[[u32; 3]], pairs: &[[f32; 2]]) {
    let mut minimum = [f64::INFINITY; 2];
    let mut maximum = [f64::NEG_INFINITY; 2];
    for &[x, y, _] in positions {
        for (axis, coordinate) in [x, y]
            .map(f32::from_bits)
            .map(f64::from)
            .into_iter()
            .enumerate()
        {
            minimum[axis] = minimum[axis].min(coordinate);
            maximum[axis] = maximum[axis].max(coordinate);
        }
    }

    for (&[x, y, _], &[u, v]) in positions.iter().zip(pairs) {
        let x = f64::from(f32::from_bits(x));
        let y = f64::from(f32::from_bits(y));
        let expected_u = 1.0 / 16.0 + (x - minimum[0]) * (7.0 / 8.0) / (maximum[0] - minimum[0]);
        let expected_v = 7.0 / 8.0 - (y - minimum[1]) * (3.0 / 4.0) / (maximum[1] - minimum[1]);
        // The generator projects Python coordinates before storing the rounded f32 positions.
        assert!((f64::from(u) - expected_u).abs() <= 2.0e-7);
        assert!((f64::from(v) - expected_v).abs() <= 2.0e-7);
    }
}

#[test]
#[ignore = "requires pair and walker from tools/qa/surface_fixture.py"]
fn qa_surface_fixtures() {
    let root = std::path::PathBuf::from(
        std::env::var_os("UNTURNED_SURFACE_QA_FIXTURES")
            .expect("path to the generated QA fixtures"),
    );
    for (rig, expected_counts, renderer_base, mesh_base) in [
        ("pair", &[9, 8][..], 30, 40),
        ("walker", &[752][..], 70, 71),
    ] {
        let dir = root.join(rig);
        let positions = std::fs::read(dir.join("positions.bin")).unwrap();
        let uv = std::fs::read(dir.join("mesh.uv")).unwrap();
        let colours = std::fs::read(dir.join("colour.rgba")).unwrap();
        let keys: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("keys.json")).unwrap()).unwrap();
        assert_eq!(keys["rig"].as_str(), Some(rig));
        let generation = fixture_key(&keys, "generation");
        let colour_sha = fixture_key(&keys, "colour_sha256");
        let uv_sha = uv_sha256(&uv);
        assert_eq!(uv_sha, fixture_key(&keys, "uv_sha256"));
        assert_eq!(digest(&colours), colour_sha);

        let cache = character::from_bytes(&positions, Some(generation)).unwrap();
        let decoded = uv_stream::decode(&uv, &cache, generation).unwrap();
        let parsed = decode(&colours, &decoded, colour_sha, uv_sha).unwrap();
        let checked = parsed.validate().unwrap();
        assert_eq!(checked.skin_count(), expected_counts.len());
        for (ordinal, &count) in expected_counts.iter().enumerate() {
            let skin = checked.skin(ordinal).unwrap();
            let original = &cache.data().skins[ordinal];
            assert_eq!(skin.renderer.path_id, renderer_base + ordinal as i64);
            assert_eq!(skin.mesh.path_id, mesh_base + ordinal as i64);
            assert!(std::ptr::eq(skin.uv, decoded.skin(ordinal).unwrap().uv));
            assert_eq!(skin.uv.len(), count, "{rig} mesh {ordinal}");
            assert_eq!(original.positions_bits.len(), count);
            assert_qa_projection(&original.positions_bits, skin.uv);

            assert_eq!((skin.image.width, skin.image.height), (8, 4));
            let offset = COLOUR_HEADER + ordinal * (RECORD_HEADER + 128) + RECORD_HEADER;
            assert!(std::ptr::eq(
                skin.image.pixels,
                &colours[offset..offset + 128]
            ));
            let expected_pixels: Vec<u8> = (0..4)
                .flat_map(|y| {
                    (0..8).flat_map(move |x| {
                        [23 + 29 * x, 32 + 61 * y, 73 + 124 * ordinal as u8, 255]
                    })
                })
                .collect();
            assert_eq!(skin.image.pixels, expected_pixels, "{rig} mesh {ordinal}");
        }
    }
}
