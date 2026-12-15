use super::*;
use native_assets::{
    cache::character::{
        CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache,
        SkinInput, SubmeshInput,
    },
    character_uv::{CharacterUvView, SkinUvInput},
    rig_source::ObjectIdentity,
};
use tempfile::TempDir;

const BASE: [u8; 8] = [0, 0, 0, 255, 18, 19, 20, 255];
const COORDS: [[[f32; 2]; 3]; 2] = [
    [[0., 0.], [1., 0.], [0., 1.]],
    [[0.875, 0.25], [0.125, 0.75], [-0., 0.5]],
];

fn triangles(count: u32) -> PositionOnlyCharacterCache {
    const ONE: u32 = 1.0_f32.to_bits();
    let id = |path_id, class_id| ObjectIdentity {
        serialized_file: "test.assets".into(),
        path_id,
        class_id,
        object_bytes: 64,
        object_sha256: [5; 32],
    };
    let nodes = (0..count)
        .map(|i| NodeInput {
            transform: id(10 + i64::from(i), 4),
            owner: id(20 + i64::from(i), 1),
            parent: (i != 0).then_some(0),
            translation_bits: [0; 3],
            rotation_bits: [0, 0, 0, ONE],
            scale_bits: [ONE; 3],
        })
        .collect();
    let skins = (0..count)
        .map(|i| SkinInput {
            renderer: id(30 + i64::from(i), 137),
            mesh: id(40 + i64::from(i), 43),
            renderer_node: i,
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
            // This declared source does not exist. The tool must never follow it.
            path: "unopened/test.assets".into(),
            bytes: 4096,
            sha256: [4; 32],
        }],
        nodes,
        skins,
    })
    .unwrap()
}

fn fixture(count: u32) -> (TempDir, Args) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("result")).unwrap();
    let cache = triangles(count);
    let generation = *cache.generation();
    let positions = root.join("positions.bin");
    character::write_to(&cache, fs::File::create(&positions).unwrap()).unwrap();
    let skins: Vec<_> = cache
        .data()
        .skins
        .iter()
        .enumerate()
        .map(|(ordinal, skin)| SkinUvInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            uv: &COORDS[ordinal],
        })
        .collect();
    let view = CharacterUvView::validate(&cache, generation, &skins).unwrap();
    let bytes = uv_stream::encode(&view).unwrap();
    let uv = root.join("mesh.uv");
    fs::write(&uv, &bytes).unwrap();
    let base = root.join("base.raw");
    fs::write(&base, BASE).unwrap();
    let args = Args {
        positions,
        shared_atlas: false,
        generation,
        uv,
        uv_sha256: surface_payload::uv_sha256(&bytes),
        width: 2,
        height: 1,
        base,
        layers: vec![],
        output_dir: "result".into(),
    };
    (dir, args)
}

fn read_back(args: &Args, outputs: &Path) -> Vec<u8> {
    let report = run(args, outputs).unwrap();
    let json = serde_json::to_value(report).unwrap();
    assert_eq!(json["width"], 2);
    assert_eq!(json["height"], 1);
    assert_eq!(json["layers"], args.layers.len());
    let file = fs::read(outputs.join(&args.output_dir).join("colour.rgba")).unwrap();
    let cache =
        character::from_bytes(&fs::read(&args.positions).unwrap(), Some(args.generation)).unwrap();
    let uv = fs::read(&args.uv).unwrap();
    let decoded = uv_stream::decode(&uv, &cache, args.generation).unwrap();
    let colour_key = parse_key(json["colour_sha256"].as_str().unwrap()).unwrap();
    let payload =
        surface_payload::decode(&file, &decoded, colour_key, surface_payload::uv_sha256(&uv))
            .unwrap();
    let restored = payload.validate().unwrap();
    let skin = restored.skin(0).unwrap();
    assert_eq!(hex(*skin.sha256), json["image_sha256"]);
    assert_eq!((skin.image.width, skin.image.height), (2, 1));
    assert_eq!(skin.uv, [[0., 0.], [1., 0.], [0., 1.]]);
    skin.image.pixels.to_vec()
}

#[test]
fn cli_preserves_order_and_publishes_verified_mixed_and_opaque_pixels() {
    let (dir, input) = fixture(1);
    let root = dir.path();
    let lower = root.join("lower.raw");
    let upper = root.join("upper.raw");
    let bottom = [255, 255, 255, 128, 2, 3, 4, 255];
    let top = [65, 66, 67, 0, 91, 92, 93, 255];
    fs::write(&lower, bottom).unwrap();
    fs::write(&upper, top).unwrap();
    let args = Args::try_parse_from([
        "compose_surface",
        "--positions",
        input.positions.to_str().unwrap(),
        "--generation",
        &hex(input.generation),
        "--uv",
        input.uv.to_str().unwrap(),
        "--uv-sha256",
        &hex(input.uv_sha256),
        "--width",
        "2",
        "--height",
        "1",
        "--base",
        input.base.to_str().unwrap(),
        "--layer",
        lower.to_str().unwrap(),
        "--layer",
        upper.to_str().unwrap(),
        "--output-dir",
        "result",
    ])
    .unwrap();
    assert_eq!(
        read_back(&args, root),
        [188, 188, 188, 255, 91, 92, 93, 255]
    );
    assert_eq!(fs::read(lower).unwrap(), bottom);
    assert_eq!(fs::read(upper).unwrap(), top);
    assert_eq!(fs::read(input.base).unwrap(), BASE);
}

#[test]
fn no_layers_round_trips_and_existing_output_is_never_replaced() {
    let (dir, args) = fixture(1);
    assert_eq!(read_back(&args, dir.path()), BASE);
    let result = dir.path().join("result/colour.rgba");
    let original = fs::read(&result).unwrap();
    fs::write(&args.base, [255; 8]).unwrap();
    assert!(run(&args, dir.path()).is_err());
    assert_eq!(fs::read(result).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path().join("result")).unwrap().count(), 1);
}

fn rejected(args: &Args, root: &Path) -> String {
    let error = run(args, root).unwrap_err();
    assert_eq!(fs::read_dir(root.join("result")).unwrap().count(), 0);
    error.to_string()
}

#[test]
fn atlas_requires_explicit_opt_in_and_exactly_two_meshes() {
    let (dir, args) = fixture(2);
    assert!(rejected(&args, dir.path()).contains("pairs are unsupported"));
    let (dir, mut args) = fixture(1);
    args.shared_atlas = true;
    assert!(rejected(&args, dir.path()).contains("requires exactly two meshes"));
}

#[test]
fn shared_atlas_preserves_both_uv_sets_and_checks_the_file_and_image_keys() {
    let (dir, mut args) = fixture(2);
    args.shared_atlas = true;
    let layer = dir.path().join("shirt.raw");
    fs::write(&layer, [255, 255, 255, 128, 13, 14, 15, 255]).unwrap();
    args.layers.push(layer);
    let report = run(&args, dir.path()).unwrap();
    assert_eq!((report.width, report.height, report.layers), (2, 1, 1));
    let path = dir.path().join("result/colour.rgba");
    let file = fs::read(&path).unwrap();
    assert_eq!(file.len(), 76 + 2 * (44 + BASE.len()));
    let cache =
        character::from_bytes(&fs::read(&args.positions).unwrap(), Some(args.generation)).unwrap();
    let uv = fs::read(&args.uv).unwrap();
    let decoded = uv_stream::decode(&uv, &cache, args.generation).unwrap();
    let key = parse_key(&report.colour_sha256).unwrap();
    let payload = surface_payload::decode(&file, &decoded, key, args.uv_sha256).unwrap();
    let restored = payload.validate().unwrap();
    assert_eq!(restored.skin_count(), 2);
    for (ordinal, coordinates) in COORDS.iter().enumerate() {
        let skin = restored.skin(ordinal).unwrap();
        assert_eq!(skin.ordinal, ordinal);
        assert_eq!(skin.mesh, &cache.data().skins[ordinal].mesh);
        assert_eq!(skin.renderer, &cache.data().skins[ordinal].renderer);
        assert_eq!(skin.uv.len(), coordinates.len());
        assert!(
            skin.uv
                .iter()
                .zip(coordinates)
                .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits))
        );
        assert_eq!(skin.image.pixels, [188, 188, 188, 255, 13, 14, 15, 255]);
        assert_eq!(hex(*skin.sha256), report.image_sha256);
    }

    let mut corrupt = file.clone();
    let last_red = corrupt.len() - 4;
    corrupt[last_red] ^= 1;
    assert!(matches!(
        surface_payload::decode(&corrupt, &decoded, key, args.uv_sha256),
        Err(surface_payload::SurfacePayloadError::ColourDigestMismatch)
    ));
    // Even a new outer digest cannot make changed pixels match the second key.
    let new_key = parse_key(&native_assets::source::sha256(&corrupt)).unwrap();
    let damaged = surface_payload::decode(&corrupt, &decoded, new_key, args.uv_sha256).unwrap();
    assert!(matches!(
        damaged.validate(),
        Err(native_assets::character_surface::CharacterSurfaceError::DigestMismatch { ordinal: 1 })
    ));

    args.layers.clear();
    assert!(run(&args, dir.path()).is_err());
    assert_eq!(fs::read(path).unwrap(), file);
}

#[test]
fn malformed_second_uv_record_fails_even_with_fresh_digests_before_pixels() {
    let (dir, mut args) = fixture(2);
    args.shared_atlas = true;
    args.base = dir.path().join("must-not-open");
    let original = fs::read(&args.uv).unwrap();
    let second = 44 + 8 + COORDS[0].len() * 8;
    for (offset, value, reason) in [
        (second, 0, "ordinal 1"),
        (second + 4, 2, "skin 1 needs 3"),
        (
            second + 8 + 5 * 4,
            f32::NAN.to_bits(),
            "non-finite UV at skin 1",
        ),
    ] {
        let mut bytes = original.clone();
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        let end = bytes.len() - 32;
        let digest = surface_payload::uv_sha256(&bytes[..end]);
        bytes[end..].copy_from_slice(&digest);
        fs::write(&args.uv, &bytes).unwrap();
        args.uv_sha256 = surface_payload::uv_sha256(&bytes);
        assert!(rejected(&args, dir.path()).contains(reason));
    }
    let mut swapped = original;
    let end = swapped.len() - 32;
    swapped[44..end].rotate_left(second - 44);
    let digest = surface_payload::uv_sha256(&swapped[..end]);
    swapped[end..].copy_from_slice(&digest);
    fs::write(&args.uv, &swapped).unwrap();
    args.uv_sha256 = surface_payload::uv_sha256(&swapped);
    assert!(rejected(&args, dir.path()).contains("ordinal 0"));
    fs::write(&args.uv, &swapped[..second]).unwrap();
    assert!(rejected(&args, dir.path()).contains("length"));
}

#[test]
fn independent_keys_and_internal_uv_checksum_are_required() {
    let (dir, mut args) = fixture(1);
    args.generation[0] ^= 1;
    assert!(rejected(&args, dir.path()).contains("generation mismatch"));
    args.generation[0] ^= 1;
    args.uv_sha256[1] ^= 1;
    assert!(rejected(&args, dir.path()).contains("UV file SHA-256"));
    let mut uv = fs::read(&args.uv).unwrap();
    *uv.last_mut().unwrap() ^= 1;
    fs::write(&args.uv, &uv).unwrap();
    args.uv_sha256 = surface_payload::uv_sha256(&uv);
    assert!(rejected(&args, dir.path()).contains("UV stream SHA-256"));
    for key in [
        "0".repeat(63),
        "1".repeat(65),
        "A".repeat(64),
        "я".repeat(32),
    ] {
        assert!(parse_key(&key).is_err());
    }
}

#[test]
fn bounded_dimensions_total_and_layer_count() {
    for shared in [false, true] {
        assert_eq!(image_bytes(2048, 1024, 3, shared).unwrap(), 8 * 1024 * 1024);
        assert!(image_bytes(2048, 1024, 4, shared).is_err());
        assert!(image_bytes(2048, 1025, 3, shared).is_err());
        assert!(image_bytes(1, 1, 5, shared).is_err());
        assert!(image_bytes(u32::MAX, u32::MAX, 0, shared).is_err());
        assert!(image_bytes(0, 4, 0, shared).is_err());
        assert!(image_bytes(4, 0, 0, shared).is_err());
    }
}

#[test]
fn shared_output_counts_twice_but_layers_are_read_once() {
    const MIB: usize = 1024 * 1024;
    assert_eq!(image_bytes(4096, 2048, 0, false).unwrap(), 32 * MIB);
    assert_eq!(image_bytes(2048, 2048, 1, true).unwrap(), 16 * MIB);
    assert!(image_bytes(2048, 2048, 2, true).is_err());
    let (dir, mut args) = fixture(2);
    args.shared_atlas = true;
    args.width = 4 * 1024 * 1024 + 1;
    args.positions = dir.path().join("must-not-open");
    assert!(rejected(&args, dir.path()).contains("atlas records"));
}

#[test]
fn wrong_dimensions_lengths_and_translucent_base_publish_nothing() {
    let (dir, mut args) = fixture(1);
    args.width = 3;
    assert!(rejected(&args, dir.path()).contains("length"));
    args.width = 2;
    let last = dir.path().join("last.raw");
    args.layers = vec![args.base.clone(), last.clone()];
    for size in [7, 9] {
        fs::write(&last, vec![0; size]).unwrap();
        assert!(rejected(&args, dir.path()).contains("last.raw"));
    }
    fs::write(last, BASE).unwrap();
    fs::write(&args.base, [0; 8]).unwrap();
    let error = run(&args, dir.path()).unwrap_err();
    assert_eq!(
        error.downcast_ref::<surface_layers::LayerError>(),
        Some(&surface_layers::LayerError::BaseNotOpaque { pixel: 0, alpha: 0 })
    );
    assert!(!dir.path().join("result/colour.rgba").exists());
}

#[test]
fn fourth_layer_is_allowed_but_a_fifth_is_rejected_before_publication() {
    let (dir, mut args) = fixture(1);
    args.layers = vec![args.base.clone(); 5];
    assert!(rejected(&args, dir.path()).contains("at most four"));
    args.layers.pop();
    assert_eq!(read_back(&args, dir.path()), BASE);
}

#[test]
fn short_or_long_files_fail_before_reading_buffers() {
    let (dir, args) = fixture(1);
    for path in [&args.positions, &args.uv, &args.base] {
        let saved = fs::read(path).unwrap();
        let limit = if path == &args.positions {
            character::MAX_FILE_BYTES
        } else {
            saved.len()
        };
        for size in [1, limit + 1] {
            fs::File::create(path)
                .unwrap()
                .set_len(size as u64)
                .unwrap();
            assert!(rejected(&args, dir.path()).contains("length"));
        }
        fs::write(path, saved).unwrap();
    }
}

#[test]
fn growth_and_truncation_after_open_are_rejected() {
    let (dir, args) = fixture(1);
    for size in [7, 9] {
        fs::write(&args.base, BASE).unwrap();
        let input = Input::open(&args.base, 8..=8).unwrap();
        fs::write(&args.base, vec![0; size]).unwrap();
        assert!(input.read().is_err());
    }
    assert!(Input::open(dir.path(), 0..=usize::MAX).is_err());
}

#[test]
fn only_a_plain_direct_child_of_outputs_is_allowed() {
    let (dir, mut args) = fixture(1);
    for invalid in [
        "",
        ".",
        "..",
        "../result",
        "a/b",
        r"a\b",
        "name:stream",
        "result.",
        "/tmp",
    ] {
        args.output_dir = invalid.into();
        rejected(&args, dir.path());
    }
    args.output_dir = dir.path().join("result").display().to_string();
    rejected(&args, dir.path());
    assert!(output_directory(Path::new("relative"), "result").is_err());
}

#[cfg(unix)]
#[test]
fn links_cannot_redirect_the_directory_or_output_file() {
    use std::os::unix::fs::symlink;
    let (dir, mut args) = fixture(1);
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), dir.path().join("redirect")).unwrap();
    args.output_dir = "redirect".into();
    rejected(&args, dir.path());
    args.output_dir = "result".into();
    let target = outside.path().join("missing");
    symlink(&target, dir.path().join("result/colour.rgba")).unwrap();
    assert!(run(&args, dir.path()).is_err());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}
