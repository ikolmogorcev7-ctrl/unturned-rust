use super::{SurfaceEncodeError, encode};
use crate::{
    cache::character::{
        self, CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_surface::{CharacterSurface, SrgbTopLeftRgba8, TextureInput},
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
    surface_payload,
    uv_stream::{self, UvStreamError},
};
use sha2::{Digest, Sha256};

const UV: [[[f32; 2]; 3]; 2] = [
    [[-0.0, 0.125], [0.875, 0.125], [0.125, 0.875]],
    [[0.375, 0.75], [0.625, 0.75], [0.375, 0.25]],
];
const IMAGES: [SrgbTopLeftRgba8<'static>; 2] = [
    SrgbTopLeftRgba8 {
        width: 2,
        height: 2,
        pixels: &[9, 8, 7, 255, 42, 11, 12, 255, 81, 3, 5, 255, 0, 77, 29, 255],
    },
    SrgbTopLeftRgba8 {
        width: 3,
        height: 1,
        pixels: &[110, 5, 1, 255, 0, 13, 9, 255, 99, 16, 8, 255],
    },
];

fn cache(count: usize) -> PositionOnlyCharacterCache {
    const ONE: u32 = 1.0_f32.to_bits();
    let identity = |path_id, class_id| ObjectIdentity {
        serialized_file: "encoder.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x73; 32],
    };
    let nodes = (0..count)
        .map(|ordinal| NodeInput {
            transform: identity(-10 - ordinal as i64, 4),
            owner: identity(20 + ordinal as i64, 1),
            parent: (ordinal != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        })
        .collect();
    let skins = (0..count)
        .map(|ordinal| SkinInput {
            renderer: identity(30 + ordinal as i64, 137),
            mesh: identity(40 + ordinal as i64, 43),
            renderer_node: ordinal as u32,
            root_bone_node: 0,
            palette_nodes: vec![0],
            bind_rows_bits: vec![[ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]],
            positions_bits: vec![[0; 3], [ONE, 0, 0], [0, ONE, 0]],
            influence_dimension: 2,
            weight_bits: [ONE, 0].repeat(3),
            palette_slots: vec![0; 6],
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
            path: "fixtures/encoder.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn uv_file(cache: &PositionOnlyCharacterCache, rows: &[[[f32; 2]; 3]]) -> Vec<u8> {
    let inputs: Vec<_> = cache
        .data()
        .skins
        .iter()
        .enumerate()
        .map(|(ordinal, skin)| SkinUvInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            uv: &rows[ordinal],
        })
        .collect();
    let view = CharacterUvView::validate(cache, *cache.generation(), &inputs).unwrap();
    uv_stream::encode(&view).unwrap()
}

fn textures(cache: &PositionOnlyCharacterCache) -> Vec<TextureInput<'_>> {
    cache
        .data()
        .skins
        .iter()
        .enumerate()
        .map(|(ordinal, skin)| {
            let image = IMAGES[ordinal];
            let mut key = Sha256::new();
            key.update(image.width.to_le_bytes());
            key.update(image.height.to_le_bytes());
            key.update(image.pixels);
            TextureInput {
                ordinal,
                renderer: &skin.renderer,
                mesh: &skin.mesh,
                image,
                expected_sha256: key.finalize().into(),
            }
        })
        .collect()
}

#[test]
fn one_and_two_meshes_round_trip_with_all_keys_and_original_rows() {
    for count in [1, 2] {
        let cache = cache(count);
        let generation = *cache.generation();
        let uv = uv_file(&cache, &UV);
        let decoded = uv_stream::decode(&uv, &cache, generation).unwrap();
        let inputs = textures(&cache);
        let surface = CharacterSurface::validate(&decoded, generation, &inputs).unwrap();
        let encoded = encode(&surface, &uv, &cache).unwrap();
        let uv_hash: [u8; 32] = Sha256::digest(&uv).into();
        let file_hash: [u8; 32] = Sha256::digest(encoded.bytes()).into();
        assert_eq!(&encoded.bytes()[40..72], uv_hash);
        assert_eq!(encoded.sha256(), file_hash);
        assert_eq!(encoded.image_sha256().len(), count);
        let payload =
            surface_payload::decode(encoded.bytes(), &decoded, file_hash, uv_hash).unwrap();
        let restored = payload.validate().unwrap();
        assert_eq!(restored.skin_count(), count);
        for (ordinal, input) in inputs.iter().enumerate() {
            let skin = restored.skin(ordinal).unwrap();
            assert_eq!(skin.ordinal, ordinal);
            assert!(skin.renderer == input.renderer && skin.mesh == input.mesh);
            assert_eq!(encoded.image_sha256()[ordinal], input.expected_sha256);
            assert_eq!(*skin.sha256, input.expected_sha256);
            assert_eq!(
                (skin.image.width, skin.image.height),
                (input.image.width, input.image.height)
            );
            assert_eq!(skin.image.pixels, input.image.pixels);
        }
        // Equivalent identities can live in an independently reconstructed cache.
        let reloaded = PositionOnlyCharacterCache::try_new(cache.data().clone()).unwrap();
        assert_eq!(reloaded.generation(), cache.generation());
        let repeated = encode(&restored, &uv, &reloaded).unwrap();
        assert_eq!(repeated.bytes(), encoded.bytes());
        assert_eq!(repeated.image_sha256(), encoded.image_sha256());
        assert_eq!(repeated.sha256(), encoded.sha256());
        let file_ptr = repeated.bytes().as_ptr();
        let file = repeated.into_bytes();
        assert_eq!(file.as_ptr(), file_ptr);
        assert_eq!(file, encoded.bytes());
        assert!(file.capacity() <= surface_payload::MAX_PAYLOAD_BYTES);
    }
}

#[test]
fn valid_rechecksummed_uv_cannot_reorder_replace_or_flip_a_signed_zero() {
    let cache = cache(2);
    let generation = *cache.generation();
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, generation).unwrap();
    let inputs = textures(&cache);
    let surface = CharacterSurface::validate(&decoded, generation, &inputs).unwrap();
    let reject = |rows: [[[f32; 2]; 3]; 2], ordinal, vertex, channel| {
        let other = uv_file(&cache, &rows);
        uv_stream::decode(&other, &cache, generation).unwrap();
        assert_eq!(
            encode(&surface, &other, &cache).err(),
            Some(SurfaceEncodeError::CoordinateMismatch {
                ordinal,
                vertex,
                channel
            })
        );
    };
    let mut reordered = UV;
    reordered[0].swap(1, 2);
    reject(reordered, 0, 1, 0);
    let mut swapped = UV;
    swapped.swap(0, 1);
    reject(swapped, 0, 0, 0);
    let mut signed_zero = UV;
    signed_zero[0][0][0] = 0.0;
    reject(signed_zero, 0, 0, 0);
    let mut replaced = UV;
    replaced[1][2][1] = f32::from_bits(UV[1][2][1].to_bits() + 1);
    reject(replaced, 1, 2, 1);
    assert!(encode(&surface, &uv, &cache).is_ok());
}

#[test]
fn corrupt_uv_and_a_valid_stream_for_another_generation_fail_before_writing() {
    let cache = cache(2);
    let generation = *cache.generation();
    let uv = uv_file(&cache, &UV);
    let decoded = uv_stream::decode(&uv, &cache, generation).unwrap();
    let inputs = textures(&cache);
    let surface = CharacterSurface::validate(&decoded, generation, &inputs).unwrap();
    let mut corrupt = uv.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert_eq!(
        encode(&surface, &corrupt, &cache).err(),
        Some(SurfaceEncodeError::Uv(UvStreamError::DigestMismatch))
    );
    assert_eq!(
        encode(&surface, &uv[..uv.len() - 1], &cache).err(),
        Some(SurfaceEncodeError::Uv(UvStreamError::Truncated {
            ordinal: Some(1)
        }))
    );

    let mut other = cache.data().clone();
    other.provenance.graph[0] ^= 1;
    let other = PositionOnlyCharacterCache::try_new(other).unwrap();
    let other_uv = uv_file(&other, &UV);
    uv_stream::decode(&other_uv, &other, *other.generation()).unwrap();
    for (bytes, positions) in [(&other_uv, &other), (&uv, &other), (&other_uv, &cache)] {
        assert_eq!(
            encode(&surface, bytes, positions).err(),
            Some(SurfaceEncodeError::Uv(UvStreamError::GenerationMismatch))
        );
    }
}

fn fixture_key(hex: &serde_json::Value) -> [u8; 32] {
    let hex = hex.as_str().unwrap();
    assert_eq!(hex.len(), 64);
    std::array::from_fn(|byte| u8::from_str_radix(&hex[byte * 2..byte * 2 + 2], 16).unwrap())
}

#[test]
#[ignore = "requires pair and walker from tools/qa/surface_fixture.py"]
fn qa_surface_fixtures() {
    let root = std::path::PathBuf::from(
        std::env::var_os("UNTURNED_SURFACE_QA_FIXTURES")
            .expect("path to the generated QA fixtures"),
    );
    for (rig, count) in [("pair", 2), ("walker", 1)] {
        let dir = root.join(rig);
        let positions = std::fs::read(dir.join("positions.bin")).unwrap();
        let uv = std::fs::read(dir.join("mesh.uv")).unwrap();
        let colours = std::fs::read(dir.join("colour.rgba")).unwrap();
        let keys: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("keys.json")).unwrap()).unwrap();
        assert_eq!(keys["rig"].as_str(), Some(rig));
        let generation = fixture_key(&keys["generation"]);
        let uv_hash = fixture_key(&keys["uv_sha256"]);
        let colour_hash = fixture_key(&keys["colour_sha256"]);
        let images: Vec<_> = keys["image_sha256"]
            .as_array()
            .unwrap()
            .iter()
            .map(fixture_key)
            .collect();
        assert_eq!(images.len(), count);
        assert_eq!(surface_payload::uv_sha256(&uv), uv_hash);
        let cache = character::from_bytes(&positions, Some(generation)).unwrap();
        let decoded = uv_stream::decode(&uv, &cache, generation).unwrap();
        let payload = surface_payload::decode(&colours, &decoded, colour_hash, uv_hash).unwrap();
        let from_python = payload.validate().unwrap();
        let encoded = encode(&from_python, &uv, &cache).unwrap();
        assert_eq!(encoded.bytes(), colours, "{rig}");
        assert_eq!(encoded.sha256(), colour_hash, "{rig}");
        assert_eq!(encoded.image_sha256(), images, "{rig}");

        let round_trip =
            surface_payload::decode(encoded.bytes(), &decoded, colour_hash, uv_hash).unwrap();
        let checked = round_trip.validate().unwrap();
        assert_eq!(checked.skin_count(), count);
        for (ordinal, key) in images.iter().enumerate() {
            let skin = checked.skin(ordinal).unwrap();
            assert_eq!(skin.sha256, key);
            assert_eq!(
                skin.image.pixels,
                from_python.skin(ordinal).unwrap().image.pixels
            );
        }
    }
}

#[test]
fn size_checks_keep_the_pixel_limit_independent_of_unused_record_space() {
    let budget = 32 * 1024 * 1024;
    assert_eq!(super::payload_len(1, budget), Ok(33_554_552));
    assert_eq!(
        super::payload_len(2, budget),
        Ok(surface_payload::MAX_PAYLOAD_BYTES)
    );
    for (count, pixels) in [
        (1, budget + 4),
        (2, budget + 4),
        (2, usize::MAX),
        (0, 4),
        (3, 12),
        (usize::MAX, 4),
    ] {
        assert_eq!(
            super::payload_len(count, pixels),
            Err(SurfaceEncodeError::SizeLimit)
        );
    }
}
