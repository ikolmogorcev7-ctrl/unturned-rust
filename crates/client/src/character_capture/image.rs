use super::{CLEAR, MAX_EXTENT, Result, TINT};
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};

// RGBA8 at the allowed maximum extent plus PNG framing and deflate overhead.
const MAX_ENCODED: u64 = 4 * 1024 * 1024;

fn srgb(value: f32) -> u8 {
    let v = f64::from(value);
    let encoded = if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round() as u8
}

fn matches_rgb(pixel: &[u8; 4], color: &[u8; 3]) -> bool {
    pixel[..3]
        .iter()
        .zip(color)
        .all(|(&a, &b)| a.abs_diff(b) <= 2)
}

fn decode(path: &Path, extent: [u32; 2]) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut input = File::open(path)?;
    let len = input.metadata()?.len();
    if len == 0 || len > MAX_ENCODED {
        return Err("Encoded character PNG exceeds the capture budget or is empty".into());
    }
    let mut bytes = vec![0; usize::try_from(len)?];
    input.read_exact(&mut bytes)?;
    let mut eof = [0];
    if input.read(&mut eof)? != 0 {
        return Err("Character PNG grew during verification".into());
    }
    let mut decoder = png::Decoder::new(Cursor::new(&bytes));
    decoder.set_limits(png::Limits {
        bytes: 8 * 1024 * 1024,
    });
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if extent.contains(&0)
        || extent[0] > MAX_EXTENT[0]
        || extent[1] > MAX_EXTENT[1]
        || [info.width, info.height] != extent
        || info.color_type != png::ColorType::Rgba
        || info.bit_depth != png::BitDepth::Eight
        || info.animation_control.is_some()
    {
        return Err("Expected one RGBA8 character PNG with the presented extent".into());
    }
    let raw_bytes = extent[0] as usize * extent[1] as usize * 4;
    if reader.output_buffer_size() != Some(raw_bytes) {
        return Err("Unexpected character PNG output buffer size".into());
    }
    let mut rgba = vec![0; raw_bytes];
    if reader.next_frame(&mut rgba)?.buffer_size() != raw_bytes {
        return Err("Incomplete character PNG".into());
    }
    reader.finish()?;
    Ok((bytes, rgba))
}

// A world can legitimately hide or clip the whole mesh. Report color
// candidates, leaving visibility to an independent, scene-specific oracle.
pub(super) fn inspect_world(path: &Path, extent: [u32; 2]) -> Result<Value> {
    let (bytes, rgba) = decode(path, extent)?;
    let tint = [srgb(TINT[0]), srgb(TINT[1]), srgb(TINT[2])];
    let candidates = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| matches_rgb(p, &tint))
        .count();
    Ok(json!({"bytes": bytes.len(), "sha256": sha256(&bytes), "tint_candidates": candidates}))
}

/// Validate the locally produced transport and count the two known opaque
/// colors. Independent geometric coverage is checked against the source cache
/// by the acceptance oracle, without deriving expected points from these pixels.
pub(super) fn inspect(path: &Path, extent: [u32; 2]) -> Result<Value> {
    let (bytes, rgba) = decode(path, extent)?;
    let raw_bytes = rgba.len();
    let tint = [srgb(TINT[0]), srgb(TINT[1]), srgb(TINT[2])];
    let clear = [srgb(CLEAR[0]), srgb(CLEAR[1]), srgb(CLEAR[2])];
    let mut tint_pixels = 0usize;
    let mut clear_pixels = 0usize;
    let mut minimum = extent;
    let mut maximum = [0; 2];
    for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] != 255 {
            return Err("Character capture contains non-opaque pixels".into());
        }
        if matches_rgb(pixel, &tint) {
            let x = i as u32 % extent[0];
            let y = i as u32 / extent[0];
            minimum = [minimum[0].min(x), minimum[1].min(y)];
            maximum = [maximum[0].max(x), maximum[1].max(y)];
            tint_pixels += 1;
        } else if matches_rgb(pixel, &clear) {
            clear_pixels += 1;
        } else {
            return Err("Character capture contains colors outside the diagnostic palette".into());
        }
    }
    // At 512x384 require at least 256 opaque mesh pixels and a clear border.
    if tint_pixels < (raw_bytes / 4).div_ceil(768)
        || minimum.contains(&0)
        || maximum[0] + 1 >= extent[0]
        || maximum[1] + 1 >= extent[1]
    {
        return Err("Insufficient character coverage or non-background frame border".into());
    }
    Ok(json!({
        "bytes": bytes.len(), "sha256": sha256(&bytes),
        "tint_pixels": tint_pixels, "background_pixels": clear_pixels,
        "tint_bbox_inclusive": [minimum[0], minimum[1], maximum[0], maximum[1]],
        "rgb_tolerance_u8": 2, "alpha_u8": 255
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inspect_pixels(pixels: &[[u8; 4]]) -> Result<Value> {
        let temp = tempfile::NamedTempFile::new()?;
        let mut encoder = png::Encoder::new(temp.as_file(), 64, 48);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(pixels.as_flattened())?;
        writer.finish()?;
        inspect(temp.path(), [64, 48])
    }

    #[test]
    fn reject_missing_tiny_clipped_and_invalid_silhouettes() {
        let mut pixels = vec![[162, 203, 230, 255]; 64 * 48];
        let mesh = [225, 99, 137, 255];
        assert!(inspect_pixels(&pixels).is_err());
        pixels[65] = mesh;
        assert!(inspect_pixels(&pixels).is_err());
        pixels[66..69].fill(mesh);
        let receipt = inspect_pixels(&pixels).unwrap();
        assert_eq!(receipt["tint_pixels"], 4);
        assert_eq!(receipt["background_pixels"], 3068);
        assert_eq!(receipt["tint_bbox_inclusive"], json!([1, 1, 4, 1]));
        for (index, color) in [
            (0, mesh),
            (63, mesh),
            (3071, mesh),
            (100, [0; 4]),
            (100, [0, 0, 0, 255]),
        ] {
            let mut corrupted = pixels.clone();
            corrupted[index] = color;
            assert!(inspect_pixels(&corrupted).is_err());
        }
    }
}
