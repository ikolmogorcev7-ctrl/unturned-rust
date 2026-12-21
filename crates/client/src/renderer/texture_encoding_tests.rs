//! Independent byte references for GPU-003. The fixtures are synthetic RGBA8;
//! linear data is four scalar channels, not a normal-map packing convention.
use super::*;

const ENCODINGS: [TextureEncoding; 2] =
    [TextureEncoding::SrgbColor, TextureEncoding::LinearRgba8Data];

#[test]
fn checker_selects_explicit_format_and_rgb_transfer_but_never_gamma_alpha() {
    let checker = [
        0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0,
    ];
    for (encoding, format, expected) in [
        (
            TextureEncoding::SrgbColor,
            vk::Format::R8G8B8A8_SRGB,
            [188, 188, 188, 128],
        ),
        (
            TextureEncoding::LinearRgba8Data,
            vk::Format::R8G8B8A8_UNORM,
            [128, 128, 128, 128],
        ),
    ] {
        assert_eq!(encoding.format(), format);
        let chain = build_encoded_mips(2, &[checker.as_slice()], encoding).unwrap();
        assert_eq!(
            chain.levels.iter().map(|m| m.side).collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(chain.bytes.len(), 20);
        assert_eq!(&chain.bytes[..16], checker);
        assert_eq!(&chain.bytes[16..], expected);
    }
}

#[test]
fn linear_data_averages_all_channels_without_gamma_or_vector_normalization() {
    let pixels = [
        0, 16, 128, 0, 128, 80, 128, 64, 0, 16, 128, 128, 128, 80, 128, 255,
    ];
    let linear =
        build_encoded_mips(2, &[pixels.as_slice()], TextureEncoding::LinearRgba8Data).unwrap();
    assert_eq!(&linear.bytes[..16], pixels);
    assert_eq!(&linear.bytes[16..], [64, 48, 128, 112]);

    let srgb = build_encoded_mips(2, &[pixels.as_slice()], TextureEncoding::SrgbColor).unwrap();
    // Independent sRGB reference: encode((decode(0) + decode(128/255)) / 2).
    assert_eq!(srgb.bytes[16], 92);
    assert_eq!(srgb.bytes[18], 128);
    assert_eq!(srgb.bytes[19], 112);
}

#[test]
fn odd_dimensions_include_the_last_row_and_column_for_both_encodings() {
    let mut pixels = [0, 0, 0, 0].repeat(9);
    pixels[32..].copy_from_slice(&[255, 255, 255, 255]);
    for (encoding, rgb) in [
        (TextureEncoding::SrgbColor, 94),
        (TextureEncoding::LinearRgba8Data, 28),
    ] {
        let chain = build_encoded_mips(3, &[pixels.as_slice()], encoding).unwrap();
        assert_eq!(
            chain.levels.iter().map(|m| m.side).collect::<Vec<_>>(),
            [3, 1]
        );
        assert_eq!(chain.bytes.len(), 40);
        assert_eq!(&chain.bytes[..36], pixels);
        // The sole white border texel contributes 1/9; alpha is round(255/9).
        assert_eq!(&chain.bytes[36..], [rgb, rgb, rgb, 28]);
    }
}

#[test]
fn every_encoding_preserves_independent_layers_through_the_complete_chain() {
    let colors = [[16, 32, 64, 96], [128, 128, 128, 128], [255, 0, 200, 64]];
    let layers = colors.map(|color| color.repeat(16));
    let sources = layers.each_ref().map(Vec::as_slice);
    for encoding in ENCODINGS {
        let chain = build_encoded_mips(4, &sources, encoding).unwrap();
        assert_eq!(chain.bytes.len(), 252);
        assert_eq!(
            chain.levels.iter().map(|m| m.offset).collect::<Vec<_>>(),
            [0, 192, 240]
        );
        for level in &chain.levels {
            for (layer, expected) in colors.iter().enumerate() {
                let offset = level.offset + layer * level.layer_bytes;
                for pixel in chain.bytes[offset..offset + level.layer_bytes]
                    .as_chunks::<4>()
                    .0
                {
                    assert_eq!(
                        pixel, expected,
                        "{encoding:?}, mip {}, layer {layer}",
                        level.side
                    );
                }
            }
        }
    }
}

#[test]
fn encoded_sources_reject_bad_lengths_empty_layouts_overflow_and_budget_excess() {
    let empty: &[u8] = &[];
    let valid = [128u8; 16];
    let truncated = [128u8; 15];
    let short = [0u8; 3];
    let long = [0u8; 5];
    let over_budget = [empty; 9];
    for encoding in ENCODINGS {
        assert!(build_encoded_mips(0, &[empty], encoding).is_err());
        assert!(build_encoded_mips(1, &[], encoding).is_err());
        for source in [empty, short.as_slice(), long.as_slice()] {
            assert!(build_encoded_mips(1, &[source], encoding).is_err());
        }
        assert!(
            build_encoded_mips(2, &[valid.as_slice(), truncated.as_slice()], encoding).is_err()
        );
        // Invalid dimensions/budget are checked with tiny borrowed inputs;
        // no large dummy pixel buffers are required for these negative cases.
        assert!(build_encoded_mips(u32::MAX, &[empty], encoding).is_err());
        assert!(build_encoded_mips(1024, &over_budget, encoding).is_err());
    }
    let (levels, bytes) = mip_layout(1024, 8).unwrap();
    assert_eq!(levels.len(), 11);
    assert_eq!(bytes, 44_739_232);
    assert!(bytes <= MAX_MIP_UPLOAD_BYTES);
    assert!(mip_layout(1024, 9).is_err());
    assert!(mip_layout(u32::MAX, u32::MAX).is_err());
}
