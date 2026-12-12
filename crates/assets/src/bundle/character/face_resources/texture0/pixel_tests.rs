use super::super::{
    fixtures::{Spec, collection, fixture},
    metadata,
};
use super::*;
use std::cell::Cell;

fn output_header(width: u32, height: u32) -> Header {
    Header {
        width,
        height,
        complete: 0,
        format: 0,
        mips: 1,
        stripped: 0,
        images: 1,
        dimension: 2,
        rgba_bytes: u64::from(width) * u64::from(height) * 4,
    }
}

#[test]
fn postdecode_retention_admits_exact_output_cap_but_rejects_spare_capacity_plus_one() {
    // This tests the post-return Vec guard, not a decoded-format oracle. An
    // encoded fixture of this linear shape would exceed the16KiB object cap.
    let h = output_header(1024, 1024);
    let bytes = usize::try_from(MAX_OUTPUT).unwrap();
    let exact = RgbaImage {
        width: h.width,
        height: h.height,
        pixels: vec![0; bytes],
    };
    assert_eq!(exact.pixels.capacity(), bytes);
    validate_image(&exact, &h).unwrap();
    drop(exact);

    let mut excess_capacity = Vec::with_capacity(bytes + 1);
    excess_capacity.resize(bytes, 0);
    let oversized = RgbaImage {
        width: h.width,
        height: h.height,
        pixels: excess_capacity,
    };
    assert_eq!(oversized.pixels.len(), bytes);
    assert!(oversized.pixels.capacity() > bytes);
    let message = validate_image(&oversized, &h).unwrap_err();
    assert!(message.contains("capacity") && message.contains(&MAX_OUTPUT.to_string()));
}

#[test]
fn postdecode_shape_and_length_are_verified_without_repairing_the_image() {
    let h = output_header(2, 1);
    let mut image = RgbaImage {
        width: 1,
        height: 2,
        pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
    };
    let original = image.pixels.clone(); // Small handwritten fixture, not production retention.
    assert!(validate_image(&image, &h).is_err());
    assert_eq!(image.pixels, original);
    image.width = 2;
    image.height = 1;
    validate_image(&image, &h).unwrap();
    image.pixels.push(9);
    let message = validate_image(&image, &h).unwrap_err();
    assert!(message.contains("len=9") && message.contains("/8"));
    assert_eq!(image.pixels.last(), Some(&9));
}

#[test]
fn malformed_source_shape_error_preserves_measured_signed_values_and_zero_calls() {
    let source = collection(
        fixture(&Spec {
            width: -7,
            height: 33,
            ..Spec::default()
        })
        .file(),
    );
    let file = &source.serialized_files()[0].file;
    let raw = metadata::read(file, 0).unwrap();
    let textures = Cell::new(0);
    let decodes = Cell::new(0);
    let message = match read_with_hooks(
        &source,
        file,
        0,
        &raw,
        || textures.set(textures.get() + 1),
        || decodes.set(decodes.get() + 1),
    ) {
        Ok(_) => panic!("negative source width was admitted"),
        Err(e) => e,
    };
    assert_eq!((textures.get(), decodes.get()), (0, 0));
    assert!(
        message.contains("width=-7")
            && message.contains("height=33")
            && message.contains("format=4")
    );
    assert!(message.contains("texture_calls=0") && message.contains("decode_calls=0"));
    assert!(message.contains("inline_bytes=16") && message.contains("payload_cap=16384"));
}
