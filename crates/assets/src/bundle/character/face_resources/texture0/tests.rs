use super::fixtures::{Fixture, Spec, collection, fixture};
use super::metadata::{self, Scalar};
use super::pixels;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use unity_rs_core::{
    texture::{TextureReadLimits, read_texture2d},
    type_tree::{TypeTreeReadLimits, TypeValue},
};

fn tree_limits() -> TypeTreeReadLimits {
    TypeTreeReadLimits {
        maximum_depth: 32,
        maximum_values: 4096,
        maximum_array_elements: 4096,
        maximum_string_bytes: 1024,
        maximum_typeless_bytes: 16 * 1024,
        maximum_byte_array_bytes: 16 * 1024,
        maximum_materialized_bytes: 1024 * 1024,
    }
}
fn texture_limits() -> TextureReadLimits {
    TextureReadLimits {
        maximum_dimension: 1024,
        maximum_mip_levels: 11,
        maximum_image_count: 1,
        maximum_string_bytes: 1024,
        maximum_platform_blob_bytes: 4096,
        maximum_payload_bytes: 16 * 1024,
        maximum_output_bytes: 4 * 1024 * 1024,
        maximum_decoder_working_bytes: 16 * 1024 * 1024,
    }
}
fn field<'a>(value: &'a TypeValue, name: &str) -> &'a TypeValue {
    let TypeValue::Object(fields) = value else {
        panic!("expected source object")
    };
    let mut matching = fields.iter().filter(|field| field.name == name);
    let result = &matching.next().expect("field in handwritten source").value;
    assert!(matching.next().is_none(), "fixture field must be unique");
    result
}

#[test]
fn missing_required_header_field_stops_before_dynamic_texture_and_decode_calls() {
    for field in [
        "m_MipsStripped",
        "m_MipCount",
        "m_Width",
        "m_Height",
        "m_CompleteImageSize",
        "m_TextureFormat",
        "m_ImageCount",
        "m_TextureDimension",
    ] {
        let mut input = fixture(&Spec::default());
        input.node_mut(field).name = "renamed header field".into();
        let source = collection(input.file());
        let file = &source.serialized_files()[0].file;
        let dynamic_calls = Cell::new(0);
        let texture_calls = Cell::new(0);
        let decode_calls = Cell::new(0);
        let result =
            metadata::read_with_hook(file, 0, || dynamic_calls.set(dynamic_calls.get() + 1))
                .and_then(|raw| {
                    pixels::read_with_hooks(
                        &source,
                        file,
                        0,
                        &raw,
                        || texture_calls.set(texture_calls.get() + 1),
                        || decode_calls.set(decode_calls.get() + 1),
                    )
                });
        assert_eq!(
            result
                .err()
                .expect("required header field must be rejected"),
            format!("Required texture embedded path {field} missing")
        );
        assert_eq!(
            (dynamic_calls.get(), texture_calls.get(), decode_calls.get()),
            (0, 0, 0),
            "{field}"
        );
    }
}

#[test]
fn embedded_class28_tree_and_public_texture_reader_share_the_same_payload_region() {
    let spec = Spec::default();
    let input = fixture(&spec);
    let source = collection(input.file());
    let file = &source.serialized_files()[0].file;
    let tree = file.object_type_tree(0).unwrap();
    assert_eq!(tree.nodes[0].type_name, "Texture2D");
    assert_eq!(tree.nodes[0].field_name, "Base");
    let values = file
        .read_type_tree_value_with_limits(0, tree_limits())
        .unwrap();
    assert_eq!(field(&values, "m_Width"), &TypeValue::Signed(2));
    assert_eq!(
        field(&values, "m_Name"),
        &TypeValue::String("synthetic texture".into())
    );
    let TypeValue::TypelessData { offset, size } = field(&values, "image data") else {
        panic!("source inline descriptor")
    };
    assert_eq!(*offset, input.offsets["image bytes"] as u64);
    assert_eq!(*size, spec.image.len() as u64);
    let texture = read_texture2d(&source, file, 0, texture_limits()).unwrap();
    let inline = file
        .object_region(0)
        .unwrap()
        .subregion(*offset, *size)
        .unwrap();
    assert_eq!(texture.data.source_offset(), inline.source_offset());
    assert_eq!(texture.data.len(), inline.len());
    assert_eq!(texture.width, 2);
    assert_eq!(texture.height, 2);
    assert_eq!(texture.complete_image_size, 16);
    assert_eq!(texture.image_count, 1);
    assert_eq!(texture.dimension, 2);
}

#[test]
fn public_boolean_is_nonzero_logical_and_float32_retains_source_bits() {
    for bits in [0x8000_0000, 0x7fc0_1234, 0x7f80_0000] {
        let input = fixture(&Spec {
            readable: 2,
            preprocessed: 255,
            mip_bias_bits: bits,
            ..Spec::default()
        });
        let file = input.file();
        let values = file
            .read_type_tree_value_with_limits(0, tree_limits())
            .unwrap();
        assert_eq!(field(&values, "m_IsReadable"), &TypeValue::Boolean(true));
        assert_eq!(
            field(&values, "m_IsPreProcessed"),
            &TypeValue::Boolean(true)
        );
        let TypeValue::Float32(value) = field(field(&values, "m_TextureSettings"), "m_MipBias")
        else {
            panic!("expected source Float32")
        };
        assert_eq!(value.to_bits(), bits);
    }
}

#[test]
fn production_metadata_retains_presence_raw_float_bits_and_unknown_sampler_codes() {
    let input = fixture(&Spec {
        readable: 2,
        preprocessed: 255,
        alpha_optional: 2,
        mip_bias_bits: 0x7fc0_1234,
        ..Spec::default()
    });
    let raw = metadata::read(&input.file(), 0).unwrap();
    let record = |path: &str| raw.fields.iter().find(|field| field.path == path).unwrap();
    assert!(matches!(
        record("m_IsReadable").value,
        Some(Scalar::LogicalBoolean(true))
    ));
    assert!(matches!(
        record("m_IsPreProcessed").value,
        Some(Scalar::LogicalBoolean(true))
    ));
    assert!(matches!(
        record("m_IsAlphaChannelOptional").value,
        Some(Scalar::LogicalBoolean(true))
    ));
    assert!(matches!(
        record("m_TextureSettings/m_MipBias").value,
        Some(Scalar::Float32Bits(0x7fc0_1234))
    ));
    assert_eq!(
        record("m_TextureSettings/m_MipBias").schema_type.as_deref(),
        Some("float")
    );
    assert_eq!(record("m_TextureSettings/m_MipBias").schema_bytes, Some(4));
    assert!(matches!(
        record("m_ColorSpace").value,
        Some(Scalar::Signed(17))
    ));
    assert!(matches!(
        record("m_TextureSettings/m_WrapW").value,
        Some(Scalar::Signed(3))
    ));
    let absent = record("m_AlphaIsTransparency");
    assert!(!absent.present);
    assert!(absent.schema_type.is_none());
    assert!(absent.schema_bytes.is_none());
    assert!(
        absent.value.is_none(),
        "absent source flag must not become default false"
    );
    assert_eq!(raw.fields[0].path, "m_Name");
    assert!(serde_json::to_string(&raw).unwrap().contains("Float32Bits"));
}

#[test]
fn production_metadata_hashes_only_source_inline_and_blob_evidence() {
    let spec = Spec {
        blob: vec![0x0a, 0x80, 0xff],
        ..Spec::default()
    };
    let input = fixture(&spec);
    let raw = metadata::read(&input.file(), 0).unwrap();
    assert_eq!(raw.target_platform, 19);
    assert_eq!(raw.image.kind, "TypelessData");
    assert_eq!(raw.image.offset, Some(input.offsets["image bytes"] as u64));
    assert_eq!(raw.image.size, 16);
    assert_eq!(
        raw.image.sha256,
        format!("{:x}", Sha256::digest(&spec.image))
    );
    let blob = raw.platform_blob.as_ref().unwrap();
    assert_eq!(blob.kind, "ByteArray");
    assert_eq!(blob.offset, None);
    assert_eq!(blob.size, 3);
    assert_eq!(
        blob.sha256,
        format!("{:x}", Sha256::digest([0x0a, 0x80, 0xff]))
    );
    let stream = raw.stream.as_ref().unwrap();
    assert_eq!(
        (stream.offset, stream.size, stream.path.as_str()),
        (0, 0, "")
    );
    assert_eq!(raw.layout_sha256.len(), 64);
}

#[test]
fn public_rgba32_oracle_retains_channels_alpha_and_unflipped_source_row_order() {
    let source = collection(fixture(&Spec::default()).file());
    let texture = read_texture2d(
        &source,
        &source.serialized_files()[0].file,
        0,
        texture_limits(),
    )
    .unwrap();
    let decoded = texture.decode_mip_rgba8(0, texture_limits()).unwrap();
    assert_eq!((decoded.width, decoded.height), (2, 2));
    assert_eq!(
        decoded.pixels,
        [
            1, 2, 3, 4, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120
        ]
    );
}

fn dxt5_pattern() -> Vec<u8> {
    let mut block = vec![255, 0];
    let mut alpha = 0_u64;
    let mut colors = 0_u32;
    for pixel in 0..16 {
        alpha |= (pixel % 8) << (3 * pixel);
        let x = pixel % 4;
        let y = pixel / 4;
        colors |= (((x + y) % 4) as u32) << (2 * pixel);
    }
    block.extend_from_slice(&alpha.to_le_bytes()[..6]);
    block.extend_from_slice(&[0x00, 0xf8, 0xe0, 0x07]); // RGB565 red, green
    block.extend_from_slice(&colors.to_le_bytes());
    block
}
const DXT5_RGBA: [u8; 64] = [
    255, 0, 0, 255, 0, 255, 0, 0, 170, 85, 0, 218, 85, 170, 0, 182, 0, 255, 0, 145, 170, 85, 0,
    109, 85, 170, 0, 72, 255, 0, 0, 36, 170, 85, 0, 255, 85, 170, 0, 0, 255, 0, 0, 218, 0, 255, 0,
    182, 85, 170, 0, 145, 255, 0, 0, 109, 0, 255, 0, 72, 170, 85, 0, 36,
];

fn dxt5_fixture(width: i32, height: i32, image: Vec<u8>) -> Fixture {
    fixture(&Spec {
        width,
        height,
        complete_size: image.len() as u32,
        format: 12,
        image,
        ..Spec::default()
    })
}

#[test]
fn public_dxt5_oracle_has_independent_color_alpha_interpolation_and_row_order() {
    let source = collection(dxt5_fixture(4, 4, dxt5_pattern()).file());
    let texture = read_texture2d(
        &source,
        &source.serialized_files()[0].file,
        0,
        texture_limits(),
    )
    .unwrap();
    assert_eq!(texture.format.0, 12);
    let decoded = texture.decode_mip_rgba8(0, texture_limits()).unwrap();
    assert_eq!((decoded.width, decoded.height), (4, 4));
    assert_eq!(decoded.pixels, DXT5_RGBA);
}

#[test]
fn public_dxt5_partial_block_edge_crops_padding_without_vertical_flip() {
    let mut encoded = dxt5_pattern();
    encoded.extend_from_slice(&[17, 0, 0, 0, 0, 0, 0, 0, 0x1f, 0x00, 0x1f, 0x00, 0, 0, 0, 0]);
    let source = collection(dxt5_fixture(5, 3, encoded).file());
    let texture = read_texture2d(
        &source,
        &source.serialized_files()[0].file,
        0,
        texture_limits(),
    )
    .unwrap();
    let decoded = texture.decode_mip_rgba8(0, texture_limits()).unwrap();
    assert_eq!((decoded.width, decoded.height), (5, 3));
    let expected = [
        255, 0, 0, 255, 0, 255, 0, 0, 170, 85, 0, 218, 85, 170, 0, 182, 0, 0, 255, 17, 0, 255, 0,
        145, 170, 85, 0, 109, 85, 170, 0, 72, 255, 0, 0, 36, 0, 0, 255, 17, 170, 85, 0, 255, 85,
        170, 0, 0, 255, 0, 0, 218, 0, 255, 0, 182, 0, 0, 255, 17,
    ];
    assert_eq!(decoded.pixels, expected);
}

#[test]
fn production_rgba32_odd_width_oracle_keeps_all_channels_alpha_and_source_rows() {
    let expected = vec![
        1, 2, 3, 4, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170,
        180, 190, 200,
    ];
    let source = collection(
        fixture(&Spec {
            width: 3,
            height: 2,
            complete_size: 24,
            image: expected.clone(),
            ..Spec::default()
        })
        .file(),
    );
    let file = &source.serialized_files()[0].file;
    let raw = metadata::read(file, 0).unwrap();
    let texture_calls = Cell::new(0);
    let decode_calls = Cell::new(0);
    let decoded = pixels::read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || texture_calls.set(texture_calls.get() + 1),
        || decode_calls.set(decode_calls.get() + 1),
    )
    .unwrap();
    assert_eq!((decoded.image.width, decoded.image.height), (3, 2));
    assert_eq!(decoded.image.pixels, expected);
    assert_eq!(texture_calls.get(), 1);
    assert_eq!(decode_calls.get(), 1);
    let report = serde_json::to_value(&decoded.report).unwrap();
    assert_eq!(
        report["encoded_sha256"],
        format!("{:x}", Sha256::digest(&expected))
    );
    assert_eq!(
        report["rgba_sha256"],
        format!("{:x}", Sha256::digest(&expected))
    );
    assert_eq!(report["rgba_bytes"], 24);
    assert_eq!(report["format_code"], 4);
}

#[test]
fn production_rgba32_validates_all_mips_but_decodes_only_resident_mip_zero() {
    let mut image = Spec::default().image;
    image.extend_from_slice(&[251, 252, 253, 254]); // 1x1 mip1, not part of the output
    let source = collection(
        fixture(&Spec {
            complete_size: 20,
            mips: 2,
            image: image.clone(),
            ..Spec::default()
        })
        .file(),
    );
    let file = &source.serialized_files()[0].file;
    let raw = metadata::read(file, 0).unwrap();
    let decoded = pixels::read(&source, file, 0, &raw).unwrap();
    assert_eq!(decoded.image.pixels, Spec::default().image);
    let report = serde_json::to_value(&decoded.report).unwrap();
    assert_eq!(report["mip_count"], 2);
    assert_eq!(report["mip0_encoded_bytes"], 16);
    assert_eq!(report["encoded_bytes"], 20);
    assert_eq!(
        report["encoded_sha256"],
        format!("{:x}", Sha256::digest(image))
    );
    assert_eq!(report["rgba_bytes"], 16);
    assert_eq!(report["mips"].as_array().unwrap().len(), 2);
    assert_eq!(report["counters"]["decoder_calls"], 1);
}

fn pixel_refusal(input: &Fixture, expected_texture_calls: u32, message: &str) {
    let source = collection(input.file());
    let file = &source.serialized_files()[0].file;
    let raw = metadata::read(file, 0).unwrap();
    let texture_calls = Cell::new(0);
    let decode_calls = Cell::new(0);
    let error = pixels::read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || texture_calls.set(texture_calls.get() + 1),
        || decode_calls.set(decode_calls.get() + 1),
    )
    .err()
    .expect("profile refusal, never metadata-only pixel success");
    assert!(error.contains(message), "expected {message:?}: {error}");
    assert_eq!(texture_calls.get(), expected_texture_calls, "{error}");
    assert_eq!(decode_calls.get(), 0, "{error}");
    assert!(error.contains("decode_calls=0"), "{error}");
}

#[test]
fn production_profile_rejects_bad_shapes_counts_mips_and_codec_before_texture_or_decoder() {
    for (spec, message) in [
        (
            Spec {
                width: 0,
                ..Spec::default()
            },
            "positive dimensions",
        ),
        (
            Spec {
                height: 0,
                ..Spec::default()
            },
            "positive dimensions",
        ),
        (
            Spec {
                width: -1,
                ..Spec::default()
            },
            "negative",
        ),
        (
            Spec {
                width: 1025,
                ..Spec::default()
            },
            "positive dimensions",
        ),
        (
            Spec {
                mips: 0,
                ..Spec::default()
            },
            "InvalidMipCount",
        ),
        (
            Spec {
                mips: 3,
                ..Spec::default()
            },
            "InvalidMipCount",
        ),
        (
            Spec {
                mips: 12,
                ..Spec::default()
            },
            "InvalidMipCount",
        ),
        (
            Spec {
                stripped: 1,
                ..Spec::default()
            },
            "StrippedMipsNotAdmitted",
        ),
        (
            Spec {
                image_count: 0,
                ..Spec::default()
            },
            "Single2DSurfaceRequired",
        ),
        (
            Spec {
                image_count: 2,
                ..Spec::default()
            },
            "Single2DSurfaceRequired",
        ),
        (
            Spec {
                dimension: 3,
                ..Spec::default()
            },
            "Single2DSurfaceRequired",
        ),
        (
            Spec {
                complete_size: 15,
                ..Spec::default()
            },
            "complete-image-size mismatch",
        ),
        (
            Spec {
                format: 45,
                ..Spec::default()
            },
            "UnsupportedExactFormat",
        ),
    ] {
        pixel_refusal(&fixture(&spec), 0, message);
    }
}

#[test]
fn external_inline_conflict_empty_payload_and_platform_blob_are_pre_texture_refusals() {
    for inline in [false, true] {
        let spec = Spec {
            image: if inline {
                Spec::default().image
            } else {
                Vec::new()
            },
            stream_offset: 123,
            stream_size: 456,
            stream_path: "not-opened.resS".into(),
            ..Spec::default()
        };
        pixel_refusal(
            &fixture(&spec),
            0,
            "ExternalPayloadNotAdmitted(path=\"not-opened.resS\",size=456,offset=123)",
        );
    }
    pixel_refusal(
        &fixture(&Spec {
            image: Vec::new(),
            complete_size: 0,
            ..Spec::default()
        }),
        0,
        "InlinePayloadNotAdmitted",
    );
    pixel_refusal(
        &fixture(&Spec {
            blob: vec![0x80],
            ..Spec::default()
        }),
        0,
        "PlatformBlobNotAdmitted",
    );
}

#[test]
fn truncated_extra_or_missing_resident_mip_bytes_never_reach_decoder() {
    for (bytes, mips) in [(15, 1), (17, 1), (16, 2)] {
        let spec = Spec {
            complete_size: bytes,
            image: vec![7; bytes as usize],
            mips,
            ..Spec::default()
        };
        // Header and encoded Region agree; the ordinary public mip layout then
        // proves whether every declared level fits and consumes the exact data.
        pixel_refusal(&fixture(&spec), 1, "Texture0 pixel refusal");
    }
}

#[test]
fn raw_public_header_mismatch_refuses_after_reader_and_before_decode() {
    let source = collection(fixture(&Spec::default()).file());
    let file = &source.serialized_files()[0].file;
    let mut raw = metadata::read(file, 0).unwrap();
    // Test-only dishonest intermediate evidence, never a public proof token.
    raw.fields
        .iter_mut()
        .find(|field| field.path == "m_Width")
        .unwrap()
        .value = Some(Scalar::Signed(3));
    let texture_calls = Cell::new(0);
    let decode_calls = Cell::new(0);
    let error = pixels::read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || texture_calls.set(texture_calls.get() + 1),
        || decode_calls.set(decode_calls.get() + 1),
    )
    .err()
    .unwrap();
    assert!(
        error.contains("Raw/public Texture2D header mismatch"),
        "{error}"
    );
    assert_eq!(texture_calls.get(), 1);
    assert_eq!(decode_calls.get(), 0);
}

#[test]
fn inline_hash_mismatch_refuses_before_public_texture_reader() {
    let source = collection(fixture(&Spec::default()).file());
    let file = &source.serialized_files()[0].file;
    let mut raw = metadata::read(file, 0).unwrap();
    raw.image.sha256 = "0".repeat(64);
    let texture_calls = Cell::new(0);
    let decode_calls = Cell::new(0);
    let error = pixels::read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || texture_calls.set(texture_calls.get() + 1),
        || decode_calls.set(decode_calls.get() + 1),
    )
    .err()
    .unwrap();
    assert!(error.contains("Raw inline Region SHA mismatch"), "{error}");
    assert_eq!(texture_calls.get(), 0);
    assert_eq!(decode_calls.get(), 0);
}

#[test]
fn equal_bytes_at_a_different_object_offset_cannot_replace_the_public_inline_region() {
    use super::fixtures::Node;

    let mut input = fixture(&Spec::default());
    // Both ranges are fully described source fields. An unexplained payload
    // tail would stop metadata admission before reaching the Region guard.
    let duplicate = Spec::default().image;
    let mut node = Node::new("TypelessData", "duplicate image data", 1, -1);
    node.flags = 0x4000;
    input.nodes.push(node);
    input.nodes.push(Node::new("int", "size", 2, 4));
    input.nodes.push(Node::new("UInt8", "data", 2, 1));
    input
        .payload
        .extend_from_slice(&(duplicate.len() as i32).to_le_bytes());
    let appended_offset = input.payload.len();
    input.payload.extend_from_slice(&duplicate);
    let source = collection(input.file());
    let file = &source.serialized_files()[0].file;
    let mut raw = metadata::read(file, 0).unwrap();
    assert_ne!(raw.image.offset, Some(appended_offset as u64));
    raw.image.offset = Some(appended_offset as u64);
    let texture_calls = Cell::new(0);
    let decode_calls = Cell::new(0);
    let error = pixels::read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || texture_calls.set(texture_calls.get() + 1),
        || decode_calls.set(decode_calls.get() + 1),
    )
    .err()
    .unwrap();
    assert!(error.contains("Public inline Region differs"), "{error}");
    assert_eq!(texture_calls.get(), 1);
    assert_eq!(decode_calls.get(), 0);
}
