//! GPU-006 CPU references use authored RGBA8 bytes and hand-derived area
//! averages. They do not sample the shader or use the production transfer
//! helpers to compute expected pixels.
use super::*;

const ENCODINGS: [TextureEncoding; 2] =
    [TextureEncoding::SrgbColor, TextureEncoding::LinearRgba8Data];

#[test]
fn rectangular_layout_keeps_both_dimensions_and_level_major_array_offsets() {
    for (width, height, expected) in [
        (3, 5, [(3, 5), (1, 2), (1, 1)]),
        (5, 3, [(5, 3), (2, 1), (1, 1)]),
    ] {
        let (levels, bytes) = rect_mip_layout(width, height, 2).unwrap();
        assert_eq!(bytes, 144);
        assert_eq!(
            levels
                .iter()
                .map(|m| (m.width, m.height))
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            levels.iter().map(|m| m.offset).collect::<Vec<_>>(),
            [0, 120, 136]
        );
        assert_eq!(
            levels.iter().map(|m| m.layer_bytes).collect::<Vec<_>>(),
            [60, 8, 4]
        );
        assert_eq!(rect_mip_upload_bytes(width, height, 2).unwrap(), bytes);
    }
}

#[test]
fn one_texel_axis_remains_one_until_the_other_axis_reaches_one() {
    for (width, height, expected) in [
        (1, 7, vec![(1, 7), (1, 3), (1, 1)]),
        (7, 1, vec![(7, 1), (3, 1), (1, 1)]),
        (1, 8, vec![(1, 8), (1, 4), (1, 2), (1, 1)]),
        (8, 1, vec![(8, 1), (4, 1), (2, 1), (1, 1)]),
        (1, 1, vec![(1, 1)]),
    ] {
        let (levels, bytes) = rect_mip_layout(width, height, 1).unwrap();
        assert_eq!(
            levels
                .iter()
                .map(|m| (m.width, m.height))
                .collect::<Vec<_>>(),
            expected
        );
        let expected_bytes = match width.max(height) {
            1 => 4,
            7 => 44,
            8 => 60,
            _ => unreachable!(),
        };
        assert_eq!(bytes, expected_bytes);
        assert_eq!(levels.last().unwrap().layer_bytes, 4);
    }
}

#[test]
fn skinny_layout_uses_exact_sum_instead_of_the_square_four_thirds_bound() {
    // This is a layout-only test: neither the 32 MiB base nor its 64 MiB mip
    // payload is allocated. A 1 x 2^23 chain has (2^24 - 1) RGBA8 texels.
    for (width, height) in [(1, 8_388_608), (8_388_608, 1)] {
        let (levels, bytes) = rect_mip_layout(width, height, 1).unwrap();
        assert_eq!(levels.len(), 24);
        assert_eq!(levels[0].layer_bytes, 33_554_432);
        assert_eq!(bytes, 67_108_860);
        assert_eq!(levels.last().unwrap().offset, 67_108_856);
        assert!(bytes > MAX_MIP_UPLOAD_BYTES);
        assert!(bytes <= MAX_RECT_MIP_UPLOAD_BYTES);
    }
    let (_, bytes) = rect_mip_layout(1, 4_194_304, 2).unwrap();
    assert_eq!(bytes, 67_108_856);
    assert_eq!(MAX_RECT_MIP_UPLOAD_BYTES, 64 * 1024 * 1024);
    assert!(rect_mip_layout(1, 8_388_609, 1).is_err());
    assert!(rect_mip_layout(8_388_608, 1, 2).is_err());
}

#[test]
fn rectangular_checker_filters_rgb_in_its_encoding_and_alpha_linearly() {
    // Each 2x2 source area contains two black and two white texels. The next
    // 1x2 level is therefore exactly half intensity in both rows; its 1x1
    // child stays constant. sRGB encode(0.5)=188, round(255/2)=128.
    let checker = [[0, 0, 0, 0], [255, 255, 255, 255]].concat().repeat(4);
    for (encoding, expected) in [
        (TextureEncoding::SrgbColor, [188, 188, 188, 128]),
        (TextureEncoding::LinearRgba8Data, [128, 128, 128, 128]),
    ] {
        let chain = build_rect_encoded_mips(2, 4, &[checker.as_slice()], encoding).unwrap();
        assert_eq!(chain.bytes.len(), 44);
        assert_eq!(&chain.bytes[..32], checker);
        assert_eq!(
            chain
                .levels
                .iter()
                .map(|m| (m.width, m.height))
                .collect::<Vec<_>>(),
            [(2, 4), (1, 2), (1, 1)]
        );
        for pixel in chain.bytes[32..].as_chunks::<4>().0 {
            assert_eq!(pixel, &expected);
        }
    }
}

#[test]
fn asymmetric_npot_edges_contribute_with_rational_area_weights_in_both_axes() {
    for (width, height) in [(3, 5), (5, 3)] {
        let mut pixels = vec![0; width * height * 4];
        // Transposed fixtures have the same two coarse texels: green first,
        // red second. The one occupied texel covers 1/(3*2.5)=2/15 of its
        // coarse footprint. Non-square indexing or dropped edges changes it.
        let (green, red) = if width == 3 {
            ((2, 0), (0, 4))
        } else {
            ((0, 2), (4, 0))
        };
        let green = (green.1 * width + green.0) * 4;
        let red = (red.1 * width + red.0) * 4;
        pixels[green..green + 4].copy_from_slice(&[0, 255, 0, 255]);
        pixels[red..red + 4].copy_from_slice(&[255, 0, 0, 128]);
        for (encoding, coarse_rgb, last_rgb) in [
            (TextureEncoding::SrgbColor, 102, 73),
            (TextureEncoding::LinearRgba8Data, 34, 17),
        ] {
            let chain = build_rect_encoded_mips(
                width as u32,
                height as u32,
                &[pixels.as_slice()],
                encoding,
            )
            .unwrap();
            assert_eq!(chain.bytes.len(), 72);
            assert_eq!(&chain.bytes[..60], pixels);
            // RGB: encode(2/15)=102 or round(255*2/15)=34. Alpha: the
            // green value is round(255*2/15)=34; red is round(128*2/15)=17.
            assert_eq!(
                &chain.bytes[60..68],
                [0, coarse_rgb, 0, 34, coarse_rgb, 0, 0, 17]
            );
            // The final mip filters the quantized previous level; each RGB
            // occupies one half. Alpha is round((34+17)/2)=26, without gamma.
            assert_eq!(&chain.bytes[68..], [last_rgb, last_rgb, 0, 26]);
        }
    }
}

#[test]
fn odd_one_dimensional_border_texels_are_not_lost() {
    let pixels = [0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
    for (width, height) in [(1, 3), (3, 1)] {
        for (encoding, rgb) in [
            (TextureEncoding::SrgbColor, 156),
            (TextureEncoding::LinearRgba8Data, 85),
        ] {
            let chain = build_rect_encoded_mips(width, height, &[&pixels], encoding).unwrap();
            assert_eq!(chain.bytes.len(), 16);
            assert_eq!(&chain.bytes[..12], pixels);
            // The last texel is 1/3 of the entire area, including alpha.
            assert_eq!(&chain.bytes[12..], [rgb, rgb, rgb, 85]);
        }
    }
}

#[test]
fn rectangular_array_layers_remain_independent_at_every_level() {
    let colors = [[16, 32, 64, 96], [128, 128, 128, 128], [255, 0, 200, 64]];
    let sources = colors.map(|color| color.repeat(15));
    let layers = sources.each_ref().map(Vec::as_slice);
    for (width, height) in [(3, 5), (5, 3)] {
        for encoding in ENCODINGS {
            let chain = build_rect_encoded_mips(width, height, &layers, encoding).unwrap();
            assert_eq!(chain.bytes.len(), 216);
            assert_eq!(
                chain.levels.iter().map(|m| m.offset).collect::<Vec<_>>(),
                [0, 180, 204]
            );
            for level in &chain.levels {
                for (layer, color) in colors.iter().enumerate() {
                    let start = level.offset + layer * level.layer_bytes;
                    for pixel in chain.bytes[start..start + level.layer_bytes]
                        .as_chunks::<4>()
                        .0
                    {
                        assert_eq!(pixel, color, "{width}x{height}, {encoding:?}, layer{layer}");
                    }
                }
            }
        }
    }
}

#[test]
fn square_wrapper_matches_the_rectangular_builder_byte_for_byte() {
    for side in [1, 2, 3, 5, 8] {
        let first: Vec<_> = (0..side * side)
            .flat_map(|i| {
                [
                    ((i * 37 + 13) % 256) as u8,
                    ((i * 19 + 64) % 256) as u8,
                    ((i * 83 + 121) % 256) as u8,
                    ((i * 53 + 7) % 256) as u8,
                ]
            })
            .collect();
        let second: Vec<_> = first.iter().map(|byte| 255 - byte).collect();
        let layers = [first.as_slice(), second.as_slice()];
        for encoding in ENCODINGS {
            let square = build_encoded_mips(side, &layers, encoding).unwrap();
            let rectangle = build_rect_encoded_mips(side, side, &layers, encoding).unwrap();
            assert_eq!(rectangle.bytes, square.bytes, "side{side}, {encoding:?}");
            assert_eq!(rectangle.levels.len(), square.levels.len());
            for (rect, legacy) in rectangle.levels.iter().zip(&square.levels) {
                assert_eq!((rect.width, rect.height), (legacy.side, legacy.side));
                assert_eq!(rect.offset, legacy.offset);
                assert_eq!(rect.layer_bytes, legacy.layer_bytes);
            }
        }
    }
}

#[test]
fn malformed_rectangular_sources_and_oversized_layouts_fail_with_tiny_inputs() {
    let empty: &[u8] = &[];
    let valid = [128u8; 60];
    let short = [128u8; 59];
    let long = [128u8; 61];
    for encoding in ENCODINGS {
        assert!(build_rect_encoded_mips(0, 1, &[empty], encoding).is_err());
        assert!(build_rect_encoded_mips(1, 0, &[empty], encoding).is_err());
        assert!(build_rect_encoded_mips(3, 5, &[], encoding).is_err());
        for invalid in [empty, short.as_slice(), long.as_slice()] {
            assert!(build_rect_encoded_mips(3, 5, &[invalid], encoding).is_err());
            // A valid first layer cannot hide a malformed later layer.
            assert!(build_rect_encoded_mips(3, 5, &[valid.as_slice(), invalid], encoding).is_err());
        }
        assert!(build_rect_encoded_mips(u32::MAX, u32::MAX, &[empty], encoding).is_err());
        assert!(build_rect_encoded_mips(1, 8_388_609, &[empty], encoding).is_err());
    }
    assert!(rect_mip_layout(0, 1, 1).is_err());
    assert!(rect_mip_layout(1, 0, 1).is_err());
    assert!(rect_mip_layout(1, 1, 0).is_err());
    assert!(rect_mip_layout(u32::MAX, u32::MAX, u32::MAX).is_err());
    assert!(rect_mip_layout(1, 1, u32::MAX).is_err());
}
