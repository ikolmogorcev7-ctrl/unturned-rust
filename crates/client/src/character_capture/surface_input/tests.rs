use super::{PrepareError, PreparedSurface, RESERVE_ATTEMPTS, SelectedMesh, SurfaceMemory};
use native_assets::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_surface::{CharacterSurface, SrgbTopLeftRgba8, TextureInput},
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
    uv_stream::{self, DecodedUv},
};

const ONE: u32 = 1.0_f32.to_bits();
const POSITIONS: [[u32; 3]; 4] = [[0; 3], [ONE, 0, 0], [ONE, ONE, 0], [0, ONE, 0]];
const INDICES: [u32; 6] = [0, 1, 2, 2, 3, 0];
const UV0: [[[f32; 2]; 4]; 2] = [
    [[-0., 0.], [1.25, -0.5], [-2., 0.75], [0.125, 1.5]],
    [
        [0.625, -0.],
        [-0.25, 1.75],
        [1.125, 0.375],
        [f32::from_bits(1), -0.125],
    ],
];
const DIMENSIONS: [[u32; 2]; 2] = [[3, 2], [2, 3]];
const PIXELS: [[u8; 24]; 2] = [
    [
        17, 31, 53, 255, 67, 79, 97, 255, 101, 113, 127, 255, 131, 149, 157, 255, 163, 179, 191,
        255, 199, 211, 223, 255,
    ],
    [
        29, 43, 59, 255, 71, 89, 103, 255, 109, 137, 151, 255, 167, 181, 193, 255, 197, 227, 233,
        255, 239, 241, 251, 255,
    ],
];
const KEYS: [[u8; 32]; 2] = [
    [
        0xfa, 0x9e, 0xf9, 0x30, 0xd7, 0x9f, 0xfd, 0x75, 0x85, 0x5d, 0x2f, 0xbd, 0x4a, 0x51, 0xb2,
        0xef, 0x2f, 0xb3, 0x5d, 0x8f, 0xc1, 0xcd, 0x03, 0x6e, 0xe7, 0xfa, 0x87, 0x33, 0xc0, 0xdd,
        0x39, 0x6c,
    ],
    [
        0xa7, 0x92, 0x25, 0x07, 0x95, 0xd3, 0x91, 0x4d, 0x9d, 0x42, 0x8f, 0xb1, 0x9a, 0x19, 0x7f,
        0xc7, 0x81, 0xa9, 0x1c, 0x6c, 0x00, 0x97, 0x3d, 0x9a, 0x9c, 0x84, 0x68, 0x42, 0x81, 0x0b,
        0x46, 0x9d,
    ],
];
const OLD_KEY: [u8; 32] = [
    0xbe, 0x38, 0x45, 0x89, 0x6d, 0x3e, 0xa0, 0x0b, 0xd9, 0x6f, 0x52, 0xe2, 0xc3, 0x0a, 0xdf, 0x15,
    0xc5, 0x24, 0x83, 0x39, 0x26, 0x1a, 0x6a, 0x0d, 0xb2, 0x06, 0x36, 0x72, 0x19, 0xf8, 0x47, 0xe1,
];

fn identity(path_id: i64, class_id: i32) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: "gpu028.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [0x28; 32],
    }
}

fn cache() -> PositionOnlyCharacterCache {
    let nodes = (0..2)
        .map(|ordinal| NodeInput {
            transform: identity(-1 - ordinal, 4),
            owner: identity(10 + ordinal, 1),
            parent: (ordinal != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        })
        .collect();
    let skins = (0..2_u32)
        .map(|ordinal| SkinInput {
            renderer: identity(100 + i64::from(ordinal), 137),
            mesh: identity(200 + i64::from(ordinal), 43),
            renderer_node: ordinal,
            root_bone_node: 0,
            palette_nodes: vec![0],
            bind_rows_bits: vec![[ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE, 0, 0, 0, 0, ONE]],
            positions_bits: POSITIONS.to_vec(),
            influence_dimension: 2,
            weight_bits: [ONE, 0].repeat(POSITIONS.len()),
            palette_slots: vec![0; POSITIONS.len() * 2],
            source_index_count: 6,
            triangle_indices: INDICES.to_vec(),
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
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: [1; 32],
            graph: [2; 32],
            geometry: [3; 32],
        },
        sources: vec![ManifestInput {
            path: "fixtures/gpu028.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn decoded(cache: &PositionOnlyCharacterCache) -> DecodedUv<'_> {
    let records = std::array::from_fn::<_, 2, _>(|ordinal| {
        let skin = &cache.data().skins[ordinal];
        SkinUvInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            uv: &UV0[ordinal],
        }
    });
    let generation = *cache.generation();
    let uv = CharacterUvView::validate(cache, generation, &records).unwrap();
    let stream = uv_stream::encode(&uv).unwrap();
    uv_stream::decode(&stream, cache, generation).unwrap()
}

fn textures<'a>(
    cache: &'a PositionOnlyCharacterCache,
    pixels: [&'a [u8]; 2],
    keys: [[u8; 32]; 2],
) -> [TextureInput<'a>; 2] {
    std::array::from_fn(|ordinal| {
        let skin = &cache.data().skins[ordinal];
        let [width, height] = DIMENSIONS[ordinal];
        TextureInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            image: SrgbTopLeftRgba8 {
                width,
                height,
                pixels: pixels[ordinal],
            },
            expected_sha256: keys[ordinal],
        }
    })
}

fn selection(cache: &PositionOnlyCharacterCache, ordinal: usize) -> SelectedMesh<'_> {
    let skin = &cache.data().skins[ordinal];
    SelectedMesh {
        generation: *cache.generation(),
        skin_count: cache.data().skins.len(),
        skin_ordinal: ordinal,
        renderer_identity: &skin.renderer,
        mesh_identity: &skin.mesh,
        vertex_count: skin.positions_bits.len(),
    }
}

#[test]
fn owns_only_the_selected_texture_and_preserves_every_uv_and_pixel_after_source_drop() {
    let before = RESERVE_ATTEMPTS.with(std::cell::Cell::get);
    let (generation, owners) = {
        let cache = cache();
        let uv = decoded(&cache);
        let source_pixels = PIXELS.map(|pixels| pixels.to_vec());
        let inputs = textures(&cache, source_pixels.each_ref().map(Vec::as_slice), KEYS);
        let surface = CharacterSurface::validate(&uv, *cache.generation(), &inputs).unwrap();
        let owners = [1, 0].map(|ordinal| {
            let selected = selection(&cache, ordinal);
            let owner = PreparedSurface::prepare(&surface, selected, KEYS[ordinal]).unwrap();
            let original = surface.skin(ordinal).unwrap();
            let retained = owner.view();
            assert_ne!(
                retained.uv0_native_bytes.as_ptr(),
                original.uv.as_ptr().cast::<u8>()
            );
            assert_ne!(
                retained.image.pixels.as_ptr(),
                original.image.pixels.as_ptr()
            );
            owner
        });
        (*cache.generation(), owners)
    };
    assert_eq!(RESERVE_ATTEMPTS.with(std::cell::Cell::get), before + 2);

    for (ordinal, owner) in [1, 0].into_iter().zip(&owners) {
        let first = owner.view();
        for _ in 0..4 {
            let view = owner.view();
            assert_eq!(view.generation, &generation);
            assert_eq!(view.skin_ordinal, ordinal);
            assert_eq!(view.image_key, &KEYS[ordinal]);
            let (words, tail) = view.uv0_native_bytes.as_chunks::<4>();
            assert!(tail.is_empty());
            assert_eq!(words.len(), 8);
            for (bytes, expected) in words.iter().zip(UV0[ordinal].iter().flatten()) {
                assert_eq!(u32::from_ne_bytes(*bytes), expected.to_bits());
            }
            assert_eq!([view.image.width, view.image.height], DIMENSIONS[ordinal]);
            assert_eq!(view.image.pixels, &PIXELS[ordinal]);
            assert!(std::ptr::eq(view.uv0_native_bytes, first.uv0_native_bytes));
            assert!(std::ptr::eq(view.image.pixels, first.image.pixels));
            assert_eq!(
                view.uv0_native_bytes.as_ptr().wrapping_add(32),
                view.image.pixels.as_ptr()
            );
        }
        let memory = owner.memory();
        assert_eq!(
            memory,
            SurfaceMemory {
                uv0_bytes: 32,
                pixel_bytes: 24,
                payload_bytes: 56,
                reserved_bytes: owner.payload.capacity(),
            }
        );
        assert!(memory.reserved_bytes >= memory.payload_bytes);
        println!(
            "GPU028_LEVEL={}",
            serde_json::json!({
                "ordinal": ordinal, "dimensions": DIMENSIONS[ordinal],
                "uv0_bytes": memory.uv0_bytes, "pixel_bytes": memory.pixel_bytes,
                "payload_bytes": memory.payload_bytes, "reserved_bytes": memory.reserved_bytes,
                "reservations": 1, "post_drop_reads": 4,
            })
        );
    }
    assert_eq!(RESERVE_ATTEMPTS.with(std::cell::Cell::get), before + 2);
}

fn reject(
    surface: &CharacterSurface<'_>,
    selected: SelectedMesh<'_>,
    key: [u8; 32],
    error: PrepareError,
) {
    let before = RESERVE_ATTEMPTS.with(std::cell::Cell::get);
    assert_eq!(
        PreparedSurface::prepare(surface, selected, key).err(),
        Some(error)
    );
    assert_eq!(RESERVE_ATTEMPTS.with(std::cell::Cell::get), before);
}

#[test]
fn cross_level_and_count_mismatches_stop_before_reserving() {
    let cache = cache();
    let uv = decoded(&cache);
    let inputs = textures(&cache, [&PIXELS[0], &PIXELS[1]], KEYS);
    let surface = CharacterSurface::validate(&uv, *cache.generation(), &inputs).unwrap();
    let a = selection(&cache, 0);
    let b = selection(&cache, 1);
    assert_eq!(a.vertex_count, b.vertex_count);
    let mut stale_generation = a.generation;
    stale_generation[31] ^= 0x80;
    let cases = [
        (
            SelectedMesh {
                generation: stale_generation,
                ..a
            },
            PrepareError::Generation,
        ),
        (
            SelectedMesh { skin_count: 1, ..a },
            PrepareError::SkinCount {
                expected: 2,
                received: 1,
            },
        ),
        (
            SelectedMesh {
                skin_ordinal: usize::MAX,
                ..a
            },
            PrepareError::MissingSkin {
                ordinal: usize::MAX,
            },
        ),
        (
            SelectedMesh {
                skin_ordinal: 1,
                ..a
            },
            PrepareError::RendererIdentity,
        ),
        (
            SelectedMesh {
                renderer_identity: b.renderer_identity,
                ..a
            },
            PrepareError::RendererIdentity,
        ),
        (
            SelectedMesh {
                mesh_identity: b.mesh_identity,
                ..a
            },
            PrepareError::MeshIdentity,
        ),
        (
            SelectedMesh {
                vertex_count: 3,
                ..a
            },
            PrepareError::VertexCount {
                expected: 4,
                received: 3,
            },
        ),
    ];
    let count = cases.len();
    for (selected, error) in cases {
        reject(&surface, selected, KEYS[0], error);
    }
    println!(
        "GPU028_REJECTED={}",
        serde_json::json!({"cross_level_and_count": count, "reservations": 0})
    );
}

#[test]
fn every_field_of_both_object_identities_is_checked() {
    let cache = cache();
    let uv = decoded(&cache);
    let inputs = textures(&cache, [&PIXELS[0], &PIXELS[1]], KEYS);
    let surface = CharacterSurface::validate(&uv, *cache.generation(), &inputs).unwrap();
    let a = selection(&cache, 0);
    let mutations: [fn(&mut ObjectIdentity); 5] = [
        |id| id.serialized_file.push_str(".old"),
        |id| id.path_id += 20,
        |id| id.class_id += 1,
        |id| id.object_bytes += 1,
        |id| id.object_sha256[31] ^= 1,
    ];
    for change in mutations {
        let mut renderer = a.renderer_identity.clone();
        let mut mesh = a.mesh_identity.clone();
        change(&mut renderer);
        change(&mut mesh);
        reject(
            &surface,
            SelectedMesh {
                renderer_identity: &renderer,
                ..a
            },
            KEYS[0],
            PrepareError::RendererIdentity,
        );
        reject(
            &surface,
            SelectedMesh {
                mesh_identity: &mesh,
                ..a
            },
            KEYS[0],
            PrepareError::MeshIdentity,
        );
    }
    println!(
        "GPU028_REJECTED={}",
        serde_json::json!({"identity_field_mutations": 10, "reservations": 0})
    );
}

#[test]
fn old_but_valid_image_does_not_match_the_selected_key() {
    let cache = cache();
    let uv = decoded(&cache);
    let mut old_pixels = PIXELS[0];
    old_pixels[0] = 18;
    let old = textures(&cache, [&old_pixels, &PIXELS[1]], [OLD_KEY, KEYS[1]]);
    let old_surface = CharacterSurface::validate(&uv, *cache.generation(), &old).unwrap();
    let a = selection(&cache, 0);
    assert_ne!(OLD_KEY, KEYS[0]);
    reject(&old_surface, a, KEYS[0], PrepareError::ImageKey);

    let new = textures(&cache, [&PIXELS[0], &PIXELS[1]], KEYS);
    let new_surface = CharacterSurface::validate(&uv, *cache.generation(), &new).unwrap();
    reject(&new_surface, a, OLD_KEY, PrepareError::ImageKey);
    reject(&new_surface, a, KEYS[1], PrepareError::ImageKey);
    println!(
        "GPU028_REJECTED={}",
        serde_json::json!({"image_key_mismatches": 3, "reservations": 0})
    );
}
