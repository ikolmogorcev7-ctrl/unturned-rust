use super::{ClothingLayer, LayerError, checked_size, compose};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_surface::{CharacterSurface, SrgbTopLeftRgba8, TextureInput},
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
    surface_encoder, surface_payload, uv_stream,
};
use sha2::{Digest, Sha256};

fn base(width: u32, height: u32, pixels: &[u8]) -> SrgbTopLeftRgba8<'_> {
    SrgbTopLeftRgba8 {
        width,
        height,
        pixels,
    }
}

fn layer(width: u32, height: u32, pixels: &[u8]) -> ClothingLayer<'_> {
    ClothingLayer {
        width,
        height,
        pixels,
    }
}

#[test]
fn empty_stack_owns_exact_bytes_and_hashes_both_dimensions_in_order() {
    let mut pixels = [12, 91, 24, 255, 0, 7, 9, 255];
    let expected = pixels;
    let wide = compose(base(2, 1, &pixels), &[]).unwrap();
    let tall = compose(base(1, 2, &pixels), &[]).unwrap();
    pixels.fill(0);
    assert_eq!(wide.image().pixels, expected);
    assert_eq!((wide.image().width, wide.image().height), (2, 1));
    assert_ne!(wide.sha256(), tall.sha256());
    let mut key = vec![2, 0, 0, 0, 1, 0, 0, 0];
    key.extend_from_slice(&expected);
    assert_eq!(wide.sha256(), <[u8; 32]>::from(Sha256::digest(key)));
    assert!(wide.pixels.capacity() <= 32 * 1024 * 1024);
}

#[test]
fn rectangular_rows_keep_transparent_and_opaque_pixels_exact() {
    let original = [
        1, 4, 17, 255, 28, 73, 255, 255, 0, 255, 41, 255, 78, 127, 143, 255, 10, 6, 2, 255, 255, 7,
        128, 255,
    ];
    let lower = [
        255, 255, 255, 0, 90, 50, 10, 255, 255, 0, 186, 128, 44, 109, 184, 118, 9, 9, 6, 182, 0,
        255, 41, 128,
    ];
    let upper = [
        255, 0, 178, 0, 89, 99, 22, 0, 79, 14, 123, 0, 74, 184, 79, 51, 15, 17, 11, 54, 29, 100,
        203, 255,
    ];
    let result = compose(
        base(3, 2, &original),
        &[layer(3, 2, &lower), layer(3, 2, &upper)],
    )
    .unwrap();
    // Independent linear contribution sums, weighted by all upper transparencies.
    // Rounding the lower blend first would give 152 for blue and 10 for red
    // in the first two pixels of the bottom row.
    assert_eq!(
        result.image().pixels,
        [
            1, 4, 17, 255, 90, 50, 10, 255, 188, 187, 139, 255, 67, 135, 151, 255, 11, 10, 6, 255,
            29, 100, 203, 255,
        ]
    );

    let reversed = compose(
        base(3, 2, &original),
        &[layer(3, 2, &upper), layer(3, 2, &lower)],
    )
    .unwrap();
    assert_eq!(
        &reversed.image().pixels[12..20],
        &[64, 127, 159, 255, 10, 9, 5, 255]
    );
    assert_ne!(result.sha256(), reversed.sha256());
}

#[test]
fn straight_alpha_in_linear_light_including_almost_transparent_and_almost_opaque() {
    let background = base(1, 1, &[0, 255, 41, 255]);
    for (alpha, expected) in [
        (0, [0, 255, 41, 255]),
        (1, [13, 255, 43, 255]),
        (128, [188, 187, 139, 255]),
        (254, [255, 13, 186, 255]),
        (255, [255, 0, 186, 255]),
    ] {
        let image = compose(background, &[layer(1, 1, &[255, 0, 186, alpha])]).unwrap();
        assert_eq!(image.image().pixels, expected, "alpha {alpha}");
    }
}

#[test]
fn fourth_layer_can_cover_all_previous_blending() {
    let original = base(1, 1, &[38, 173, 154, 255]);
    let mut layers = [
        layer(1, 1, &[77, 133, 189, 86]),
        layer(1, 1, &[231, 88, 102, 51]),
        layer(1, 1, &[23, 100, 183, 62]),
        layer(1, 1, &[192, 248, 21, 134]),
    ];
    let mixed = compose(original, &layers).unwrap();
    assert_eq!(mixed.image().pixels, [159, 206, 117, 255]);
    layers[3] = layer(1, 1, &[32, 17, 59, 255]);
    assert_eq!(
        compose(original, &layers).unwrap().image().pixels,
        [32, 17, 59, 255]
    );
}

#[test]
fn all_metadata_is_checked_before_scanning_base_alpha() {
    let bad_base = base(2, 1, &[1, 2, 3, 255, 4, 5, 6, 254]);
    let valid = layer(2, 1, &[255; 8]);
    let mut layers = [valid; 4];
    layers[3] = layer(1, 2, &[255; 8]);
    assert_eq!(
        compose(bad_base, &layers).err(),
        Some(LayerError::DimensionMismatch { layer: 3 })
    );
    for received in [7, 9] {
        layers[3] = layer(2, 1, &[0; 9][..received]);
        assert_eq!(
            compose(bad_base, &layers).err(),
            Some(LayerError::LengthMismatch {
                layer: Some(3),
                expected: 8,
                received,
            })
        );
    }
    assert_eq!(
        compose(bad_base, &[valid; 4]).err(),
        Some(LayerError::BaseNotOpaque {
            pixel: 1,
            alpha: 254,
        })
    );
    assert_eq!(
        compose(base(2, 1, &[0; 7]), &[]).err(),
        Some(LayerError::LengthMismatch {
            layer: None,
            expected: 8,
            received: 7,
        })
    );
    assert_eq!(
        compose(bad_base, &[valid; 5]).err(),
        Some(LayerError::TooManyLayers { received: 5 })
    );
}

#[test]
fn budget_counts_every_input_and_rejects_overflow_before_any_pixel_read() {
    let limit = 32 * 1024 * 1024;
    assert_eq!(checked_size(4096, 2048, 0), Ok(limit));
    assert_eq!(checked_size(4096, 1024, 1), Ok(limit / 2));
    assert_eq!(checked_size(4096, 512, 3), Ok(limit / 4));
    let empty = layer(4096, 512, &[]);
    assert_eq!(
        compose(base(4096, 512, &[]), &[empty; 4]).err(),
        Some(LayerError::SourceBudget {
            bytes: 5 * (limit / 4)
        })
    );
    assert_eq!(
        checked_size(8_388_609, 1, 0),
        Err(LayerError::SourceBudget { bytes: limit + 4 })
    );
    for (width, height) in [(0, 1), (1, 0)] {
        assert_eq!(
            compose(base(width, height, &[]), &[]).err(),
            Some(LayerError::ZeroDimension)
        );
    }
    assert_eq!(
        checked_size(u32::MAX, u32::MAX, 0),
        Err(LayerError::SizeOverflow)
    );
    assert_eq!(
        checked_size(1 << 31, 1 << 30, 1),
        Err(LayerError::SizeOverflow)
    );
    assert_eq!(
        checked_size(1, 1, usize::MAX),
        Err(LayerError::TooManyLayers {
            received: usize::MAX
        })
    );
}

fn triangle_cache() -> PositionOnlyCharacterCache {
    const ONE: u32 = 1.0_f32.to_bits();
    let identity = |path_id, class_id| ObjectIdentity {
        serialized_file: "layers.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x73; 32],
    };
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/layers.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes: vec![NodeInput {
            transform: identity(10, 4),
            owner: identity(20, 1),
            parent: None,
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        }],
        skins: vec![SkinInput {
            renderer: identity(30, 137),
            mesh: identity(40, 43),
            renderer_node: 0,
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
        }],
    })
    .unwrap()
}

#[test]
fn composed_texture_round_trips_through_the_surface_and_wire_format() {
    let cache = triangle_cache();
    let generation = *cache.generation();
    let skin = &cache.data().skins[0];
    let coordinates = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let uv_inputs = [SkinUvInput {
        ordinal: 0,
        renderer: &skin.renderer,
        mesh: &skin.mesh,
        uv: &coordinates,
    }];
    let uv_view = CharacterUvView::validate(&cache, generation, &uv_inputs).unwrap();
    let bytes = uv_stream::encode(&uv_view).unwrap();
    let decoded = uv_stream::decode(&bytes, &cache, generation).unwrap();

    let texture = compose(
        base(1, 2, &[78, 127, 143, 255, 10, 6, 2, 255]),
        &[
            layer(1, 2, &[44, 109, 184, 118, 9, 9, 6, 182]),
            layer(1, 2, &[74, 184, 79, 51, 15, 17, 11, 54]),
        ],
    )
    .unwrap();
    let inputs = [TextureInput {
        ordinal: 0,
        renderer: &skin.renderer,
        mesh: &skin.mesh,
        image: texture.image(),
        expected_sha256: texture.sha256(),
    }];
    let surface = CharacterSurface::validate(&decoded, generation, &inputs).unwrap();
    assert!(std::ptr::eq(
        surface.skin(0).unwrap().image.pixels,
        texture.pixels.as_slice()
    ));
    let file = surface_encoder::encode(&surface, &bytes, &cache).unwrap();
    assert_eq!(file.image_sha256(), &[texture.sha256()]);
    let payload = surface_payload::decode(
        file.bytes(),
        &decoded,
        file.sha256(),
        surface_payload::uv_sha256(&bytes),
    )
    .unwrap();
    let restored = payload.validate().unwrap();
    let restored_skin = restored.skin(0).unwrap();
    assert_eq!(restored_skin.uv, coordinates);
    assert_eq!(
        (restored_skin.image.width, restored_skin.image.height),
        (1, 2)
    );
    assert_eq!(
        restored_skin.image.pixels,
        [67, 135, 151, 255, 11, 10, 6, 255]
    );
    assert_eq!(*restored_skin.sha256, texture.sha256());
}
