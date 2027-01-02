use super::{CharacterSurface, CharacterSurfaceError, SrgbTopLeftRgba8, TextureInput};
use crate::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    rig_source::ObjectIdentity,
    uv_producer::{self, ProducerMesh, ProducerVertex},
    uv_stream::{self, DecodedUv},
};
use sha2::{Digest, Sha256};

const ONE: u32 = 1.0_f32.to_bits();
const POSITIONS: [[u32; 3]; 4] = [[0; 3], [ONE, 0, 0], [0, ONE, 0], [0; 3]];
const INDICES: [u32; 6] = [0, 1, 2, 3, 2, 1];
const UVS: [[[f32; 2]; 4]; 2] = [
    [[-0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]],
    [[0.25, 0.75], [0.75, 0.75], [0.25, 0.25], [0.75, -0.0]],
];

const PIXELS_A: [u8; 16] = [
    255, 0, 0, 255, 0, 255, 0, 255, // top row
    0, 0, 255, 255, 64, 32, 16, 255, // bottom row
];
const PIXELS_B: [u8; 16] = [
    99, 11, 51, 255, 4, 88, 65, 255, // top row
    55, 33, 99, 255, 240, 16, 128, 255, // bottom row
];

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "surface-fixture.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x93; 32],
    }
}

fn cache(skin_count: usize) -> PositionOnlyCharacterCache {
    let count = u32::try_from(INDICES.len()).unwrap();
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
        .map(|ordinal| SkinInput {
            renderer: identity(100 + ordinal as i64, 137),
            mesh: identity(200 + ordinal as i64, 43),
            renderer_node: ordinal as u32,
            root_bone_node: 0,
            palette_nodes: vec![0],
            bind_rows_bits: vec![[ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]],
            positions_bits: POSITIONS.to_vec(),
            influence_dimension: 2,
            weight_bits: [ONE, 0].repeat(POSITIONS.len()),
            palette_slots: vec![0; POSITIONS.len() * 2],
            source_index_count: count,
            triangle_indices: INDICES.to_vec(),
            submeshes: vec![SubmeshInput {
                ordinal: 0,
                output_start: 0,
                output_count: count,
                first_byte: 0,
                index_count: count,
                topology: 0,
                base_vertex: 0,
                first_vertex: 0,
                vertex_count: POSITIONS.len() as u32,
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
            path: "fixtures/surface-fixture.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn decoded(cache: &PositionOnlyCharacterCache) -> DecodedUv<'_> {
    let vertices = UVS.map(|pairs| {
        std::array::from_fn::<_, 4, _>(|source_index| ProducerVertex {
            source_index,
            position_bits: POSITIONS[source_index],
            uv: pairs[source_index],
        })
    });
    let meshes: Vec<_> = cache
        .data()
        .skins
        .iter()
        .zip(&vertices)
        .enumerate()
        .map(|(ordinal, (skin, vertices))| ProducerMesh {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            triangle_indices: &INDICES,
            vertices,
        })
        .collect();
    let generation = *cache.generation();
    let stream = uv_producer::encode(cache, generation, &meshes).unwrap();
    uv_stream::decode(&stream, cache, generation).unwrap()
}

fn expected_digest(image: SrgbTopLeftRgba8<'_>) -> [u8; 32] {
    // Independent fixture-side construction: little-endian width, height, then pixels.
    let mut sha = Sha256::new();
    sha.update(image.width.to_le_bytes());
    sha.update(image.height.to_le_bytes());
    sha.update(image.pixels);
    sha.finalize().into()
}

fn input<'a>(
    decoded: &'a DecodedUv<'_>,
    ordinal: usize,
    image: SrgbTopLeftRgba8<'a>,
) -> TextureInput<'a> {
    let skin = decoded.skin(ordinal).unwrap();
    TextureInput {
        ordinal,
        renderer: skin.renderer,
        mesh: skin.mesh,
        image,
        expected_sha256: expected_digest(image),
    }
}

fn two_inputs<'a>(decoded: &'a DecodedUv<'_>) -> [TextureInput<'a>; 2] {
    std::array::from_fn(|ordinal| {
        input(
            decoded,
            ordinal,
            SrgbTopLeftRgba8 {
                width: 2,
                height: 2,
                pixels: [&PIXELS_A, &PIXELS_B][ordinal],
            },
        )
    })
}

fn assert_rejected(
    decoded: &DecodedUv<'_>,
    inputs: &[TextureInput<'_>],
    expected: CharacterSurfaceError,
) {
    assert_eq!(
        CharacterSurface::validate(decoded, *decoded.generation(), inputs).err(),
        Some(expected)
    );
}

#[test]
fn producer_to_surface_keeps_both_seams_and_borrows_pixels_uv_and_identities() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let mut inputs = two_inputs(&decoded);
    let equal_renderer = inputs[0].renderer.clone();
    let equal_mesh = inputs[0].mesh.clone();
    inputs[0].renderer = &equal_renderer;
    inputs[0].mesh = &equal_mesh;
    let surface = CharacterSurface::validate(&decoded, *cache.generation(), &inputs).unwrap();

    assert_eq!(surface.generation(), cache.generation());
    assert_eq!(surface.skin_count(), 2);
    assert_eq!(POSITIONS[0], POSITIONS[3]);
    for (ordinal, input) in inputs.iter().enumerate() {
        let skin = surface.skin(ordinal).unwrap();
        let decoded_skin = decoded.skin(ordinal).unwrap();
        assert_eq!(skin.ordinal, ordinal);
        assert!(std::ptr::eq(skin.uv, decoded_skin.uv));
        assert!(std::ptr::eq(skin.renderer, decoded_skin.renderer));
        assert!(std::ptr::eq(skin.mesh, decoded_skin.mesh));
        assert!(std::ptr::eq(skin.image.pixels, input.image.pixels));
        assert_eq!(skin.sha256, &input.expected_sha256);
        assert_eq!((skin.image.width, skin.image.height), (2, 2));
        assert_ne!(skin.uv[0], skin.uv[3]);
        assert_eq!(skin.uv.len(), UVS[ordinal].len());
        for (pair, expected) in skin.uv.iter().zip(UVS[ordinal]) {
            assert_eq!(pair.map(f32::to_bits), expected.map(f32::to_bits));
        }
    }
    let top_first = &surface.skin(0).unwrap().image.pixels[..8];
    let bottom_first = &surface.skin(0).unwrap().image.pixels[8..];
    assert_eq!(top_first, &[255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(bottom_first, &[0, 0, 255, 255, 64, 32, 16, 255]);
    assert!(surface.skin(2).is_none());
    assert!(surface.skin(usize::MAX).is_none());
}

#[test]
fn one_mesh_matches_an_independent_digest_of_little_endian_width_height_then_pixels() {
    let cache = cache(1);
    let decoded = decoded(&cache);
    let image = SrgbTopLeftRgba8 {
        width: 2,
        height: 1,
        pixels: &[17, 29, 71, 255, 90, 54, 23, 255],
    };
    // SHA-256 of hex 0200000001000000111d47ff5a3617ff, computed with .NET.
    let key = [
        0x90, 0xd0, 0x63, 0x86, 0xac, 0xac, 0xa7, 0x91, 0xbb, 0xf2, 0xfd, 0xd7, 0x3e, 0x3f, 0x80,
        0x6a, 0xb7, 0x94, 0x67, 0x2e, 0xe4, 0x6a, 0x87, 0x64, 0xd9, 0xa8, 0x79, 0x76, 0xf2, 0x60,
        0xc2, 0x51,
    ];
    let original = TextureInput {
        expected_sha256: key,
        ..input(&decoded, 0, image)
    };
    let inputs = [original];
    let surface = CharacterSurface::validate(&decoded, *cache.generation(), &inputs).unwrap();
    assert_eq!(surface.skin_count(), 1);
    assert!(surface.skin(1).is_none());
    assert_eq!(surface.skin(0).unwrap().sha256, &key);

    let same_pixels_with_transposed_dimensions = TextureInput {
        image: SrgbTopLeftRgba8 {
            width: 1,
            height: 2,
            ..image
        },
        ..original
    };
    assert_rejected(
        &decoded,
        &[same_pixels_with_transposed_dimensions],
        CharacterSurfaceError::DigestMismatch { ordinal: 0 },
    );
}

#[test]
fn independently_supplied_generation_and_exact_texture_count_are_required() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let inputs = two_inputs(&decoded);
    let mut wrong_generation = *cache.generation();
    wrong_generation[31] ^= 0x80;
    assert_eq!(
        CharacterSurface::validate(&decoded, wrong_generation, &inputs).err(),
        Some(CharacterSurfaceError::GenerationMismatch)
    );

    let extra = [inputs[0], inputs[1], inputs[0]];
    for wrong_count in [&inputs[..0], &inputs[..1], extra.as_slice()] {
        assert_rejected(
            &decoded,
            wrong_count,
            CharacterSurfaceError::MeshCountMismatch {
                expected: 2,
                received: wrong_count.len(),
            },
        );
    }
}

#[test]
fn equal_size_textures_cannot_follow_swapped_or_repeated_mesh_entries() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let inputs = two_inputs(&decoded);
    let mut swapped = [inputs[1], inputs[0]];
    assert_rejected(
        &decoded,
        &swapped,
        CharacterSurfaceError::OrdinalMismatch {
            expected: 0,
            received: 1,
        },
    );
    let mut duplicate = inputs;
    duplicate[1].ordinal = 0;
    assert_rejected(
        &decoded,
        &duplicate,
        CharacterSurfaceError::OrdinalMismatch {
            expected: 1,
            received: 0,
        },
    );
    swapped[0].ordinal = 0;
    swapped[1].ordinal = 1;
    assert_rejected(
        &decoded,
        &swapped,
        CharacterSurfaceError::RendererMismatch { ordinal: 0 },
    );
    swapped[0].renderer = inputs[0].renderer;
    assert_rejected(
        &decoded,
        &swapped,
        CharacterSurfaceError::MeshMismatch { ordinal: 0 },
    );
}

#[test]
fn all_fields_of_both_object_identities_are_checked() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let inputs = two_inputs(&decoded);
    let mutations: [fn(&mut ObjectIdentity); 5] = [
        |id| id.serialized_file.push_str(".other"),
        |id| id.path_id ^= 1,
        |id| id.class_id ^= 1,
        |id| id.object_bytes ^= 1,
        |id| id.object_sha256[31] ^= 1,
    ];
    for mutate in mutations {
        let mut renderer = inputs[1].renderer.clone();
        let mut mesh = inputs[1].mesh.clone();
        mutate(&mut renderer);
        mutate(&mut mesh);
        let mut renamed_renderer = inputs;
        renamed_renderer[1].renderer = &renderer;
        assert_rejected(
            &decoded,
            &renamed_renderer,
            CharacterSurfaceError::RendererMismatch { ordinal: 1 },
        );
        let mut renamed_mesh = inputs;
        renamed_mesh[1].mesh = &mesh;
        assert_rejected(
            &decoded,
            &renamed_mesh,
            CharacterSurfaceError::MeshMismatch { ordinal: 1 },
        );
    }
}

#[test]
fn equally_sized_replacement_pixels_with_the_original_digest_are_rejected() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let inputs = two_inputs(&decoded);
    let mut changed_pixel = PIXELS_B;
    changed_pixel[PIXELS_B.len() - 2] ^= 1;
    let mut replacement = inputs;
    replacement[1].image.pixels = &changed_pixel;
    assert_rejected(
        &decoded,
        &replacement,
        CharacterSurfaceError::DigestMismatch { ordinal: 1 },
    );

    let mut swapped_images = inputs;
    swapped_images[0].image = inputs[1].image;
    swapped_images[1].image = inputs[0].image;
    assert_rejected(
        &decoded,
        &swapped_images,
        CharacterSurfaceError::DigestMismatch { ordinal: 0 },
    );
}

#[test]
fn nonopaque_last_pixel_of_second_image_is_rejected_with_its_correct_digest() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let mut inputs = two_inputs(&decoded);
    let mut pixels = PIXELS_B;
    pixels[15] = 254;
    inputs[1].image.pixels = &pixels;
    inputs[1].expected_sha256 = expected_digest(inputs[1].image);
    assert_rejected(
        &decoded,
        &inputs,
        CharacterSurfaceError::NonOpaque {
            ordinal: 1,
            pixel: 3,
            alpha: 254,
        },
    );
}

#[test]
fn second_mesh_metadata_is_rejected_before_reading_first_image_pixels() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let mut inputs = two_inputs(&decoded);
    inputs[0].expected_sha256[0] ^= 1;
    assert_rejected(
        &decoded,
        &inputs,
        CharacterSurfaceError::DigestMismatch { ordinal: 0 },
    );
    inputs[1].image.width = 0;
    assert_rejected(
        &decoded,
        &inputs,
        CharacterSurfaceError::ZeroDimension { ordinal: 1 },
    );
    inputs[0].image.pixels = &[0; 16];
    inputs[0].expected_sha256 = expected_digest(inputs[0].image);
    assert_rejected(
        &decoded,
        &inputs,
        CharacterSurfaceError::ZeroDimension { ordinal: 1 },
    );
}

#[test]
fn dimensions_must_be_nonzero_and_checked_even_for_a_short_slice() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let original = two_inputs(&decoded);
    let mut inputs = original;
    for (width, height) in [(0, 2), (2, 0)] {
        inputs[1].image = SrgbTopLeftRgba8 {
            width,
            height,
            ..original[1].image
        };
        assert_rejected(
            &decoded,
            &inputs,
            CharacterSurfaceError::ZeroDimension { ordinal: 1 },
        );
    }
    inputs[1].image = SrgbTopLeftRgba8 {
        width: u32::MAX,
        height: u32::MAX,
        ..original[1].image
    };
    assert_rejected(
        &decoded,
        &inputs,
        CharacterSurfaceError::SizeOverflow { ordinal: 1 },
    );
}

#[test]
fn texture_requires_exactly_four_bytes_per_pixel() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let mut inputs = two_inputs(&decoded);
    for pixels in [&PIXELS_B[..15], &[255; 20][..]] {
        inputs[1].image.pixels = pixels;
        assert_rejected(
            &decoded,
            &inputs,
            CharacterSurfaceError::PixelLengthMismatch {
                ordinal: 1,
                expected: 16,
                received: pixels.len(),
            },
        );
    }
}

#[test]
fn exact_aggregate_texture_budget_is_admitted_and_one_more_pixel_is_rejected() {
    let cache = cache(2);
    let decoded = decoded(&cache);
    let half_budget = 16 * 1024 * 1024;
    let pixels = vec![255; half_budget + 4];
    let image = SrgbTopLeftRgba8 {
        width: 2048,
        height: 2048,
        pixels: &pixels[..half_budget],
    };
    let exact = [input(&decoded, 0, image), input(&decoded, 1, image)];
    let surface = CharacterSurface::validate(&decoded, *cache.generation(), &exact).unwrap();
    assert_eq!(surface.skin_count(), 2);
    for ordinal in 0..2 {
        assert!(std::ptr::eq(
            surface.skin(ordinal).unwrap().image.pixels,
            image.pixels
        ));
    }

    let one_pixel_over = TextureInput {
        image: SrgbTopLeftRgba8 {
            width: 1,
            height: u32::try_from(half_budget / 4 + 1).unwrap(),
            pixels: &pixels,
        },
        ..exact[1]
    };
    assert_rejected(
        &decoded,
        &[exact[0], one_pixel_over],
        CharacterSurfaceError::TextureBudgetExceeded {
            ordinal: 1,
            bytes: 32 * 1024 * 1024 + 4,
        },
    );
}
