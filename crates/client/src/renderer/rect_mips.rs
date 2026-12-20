//! Exact rectangular RGBA8 layout and area-filtered mip construction.
//! The inherited square path is retained verbatim for v1/legacy compatibility.
use super::{Result, TextureEncoding, linear_to_srgb_byte};

pub(crate) const MAX_RECT_MIP_UPLOAD_BYTES: usize = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RectMipLevel {
    pub width: u32,
    pub height: u32,
    pub offset: usize,
    pub layer_bytes: usize,
}
pub(crate) struct RectMipChain {
    pub levels: Vec<RectMipLevel>,
    pub bytes: Vec<u8>,
}

pub(super) fn interface_plane(width: u32, height: u32, source: &[&[u8]]) -> Result<RectMipChain> {
    let [base] = source else {
        return Err("Expected one UI atlas".into());
    };
    // Share all existing dimension, arithmetic and base image limits.
    let (mut levels, _) = rect_mip_layout(width, height, 1)?;
    levels.truncate(1);
    if base.len() != levels[0].layer_bytes {
        return Err("Invalid UI atlas byte count".into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(base.len())?;
    bytes.extend_from_slice(base);
    Ok(RectMipChain { levels, bytes })
}

pub(crate) fn rect_mip_layout(
    width: u32,
    height: u32,
    layers: u32,
) -> Result<(Vec<RectMipLevel>, usize)> {
    if width == 0 || height == 0 || layers == 0 {
        return Err("Texture mip chain requires nonempty dimensions and layers".into());
    }
    let (mut width, mut height, mut total) = (width, height, 0usize);
    let mut levels = Vec::new();
    levels.try_reserve_exact(width.max(height).ilog2() as usize + 1)?;
    loop {
        let layer_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or("Rectangular mip size overflow")?;
        let bytes = layer_bytes
            .checked_mul(layers as usize)
            .ok_or("Rectangular mip layer overflow")?;
        if levels.is_empty() && bytes > native_assets::cache::MAX_TEXTURE_BYTES {
            return Err("Texture base image byte budget exceeded".into());
        }
        let next = total
            .checked_add(bytes)
            .ok_or("Rectangular mip offset overflow")?;
        if next > MAX_RECT_MIP_UPLOAD_BYTES {
            return Err("Rectangular mip byte budget exceeded".into());
        }
        levels.push(RectMipLevel {
            width,
            height,
            offset: total,
            layer_bytes,
        });
        total = next;
        if width == 1 && height == 1 {
            break;
        }
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    Ok((levels, total))
}
pub(crate) fn rect_mip_upload_bytes(width: u32, height: u32, layers: u32) -> Result<usize> {
    Ok(rect_mip_layout(width, height, layers)?.1)
}

pub(crate) fn build_rect_encoded_mips(
    width: u32,
    height: u32,
    layers: &[&[u8]],
    encoding: TextureEncoding,
) -> Result<RectMipChain> {
    let layer_count = u32::try_from(layers.len())?;
    let (levels, total) = rect_mip_layout(width, height, layer_count)?;
    if layers
        .iter()
        .any(|source| source.len() != levels[0].layer_bytes)
    {
        return Err("Texture mip source length differs from its dimensions".into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(total)?;
    bytes.resize(total, 0);
    for (layer, source) in layers.iter().enumerate() {
        let offset = layer * levels[0].layer_bytes;
        bytes[offset..offset + source.len()].copy_from_slice(source);
    }
    let decoded: [f64; 256] = std::array::from_fn(|byte| {
        if encoding == TextureEncoding::LinearRgba8Data {
            return byte as f64;
        }
        let encoded = byte as f64 / 255.;
        if encoded <= 0.040_45 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        }
    });
    for pair in levels.windows(2) {
        let [source, target] = [pair[0], pair[1]];
        let (before, after) = bytes.split_at_mut(target.offset);
        for layer in 0..layer_count as usize {
            let source_offset = source.offset + layer * source.layer_bytes;
            let input = &before[source_offset..source_offset + source.layer_bytes];
            let target_offset = layer * target.layer_bytes;
            let output = &mut after[target_offset..target_offset + target.layer_bytes];
            // Both axes have independent integer coverage. This includes NPOT
            // borders and dimensions that have already reached one texel.
            let denominator = f64::from(source.width) * f64::from(source.height);
            for y in 0..target.height {
                let (sh, th) = (u64::from(source.height), u64::from(target.height));
                let (y0, y1) = (u64::from(y) * sh, u64::from(y + 1) * sh);
                for x in 0..target.width {
                    let (sw, tw) = (u64::from(source.width), u64::from(target.width));
                    let (x0, x1) = (u64::from(x) * sw, u64::from(x + 1) * sw);
                    let mut color = [0.; 4];
                    for sy in y0 / th..y1.div_ceil(th) {
                        let wy = y1.min((sy + 1) * th) - y0.max(sy * th);
                        for sx in x0 / tw..x1.div_ceil(tw) {
                            let wx = x1.min((sx + 1) * tw) - x0.max(sx * tw);
                            let weight = wx as f64 * wy as f64 / denominator;
                            let pixel = ((sy * sw + sx) * 4) as usize;
                            for channel in 0..3 {
                                color[channel] += decoded[input[pixel + channel] as usize] * weight;
                            }
                            color[3] += f64::from(input[pixel + 3]) * weight;
                        }
                    }
                    let pixel = ((y * target.width + x) * 4) as usize;
                    for channel in 0..3 {
                        output[pixel + channel] = match encoding {
                            TextureEncoding::SrgbColor => linear_to_srgb_byte(color[channel]),
                            TextureEncoding::LinearRgba8Data => color[channel].round() as u8,
                        };
                    }
                    output[pixel + 3] = color[3].round() as u8;
                }
            }
        }
    }
    Ok(RectMipChain { levels, bytes })
}

#[test]
fn ui_has_no_unread_mips_and_preserves_every_source_byte() {
    let data: Vec<_> = (0..60).collect();
    let ui = interface_plane(5, 3, &[&data]).unwrap();
    assert_eq!(ui.levels.len(), 1);
    assert_eq!(ui.bytes, data);
    assert_eq!(ui.levels[0].layer_bytes, 60);
    assert_eq!(rect_mip_upload_bytes(5, 3, 1).unwrap(), 72);
    assert!(interface_plane(5, 3, &[&data[..59]]).is_err());
    assert!(interface_plane(0, 3, &[&[]]).is_err());
    assert!(interface_plane(5, 3, &[&data, &data]).is_err());
    assert!(interface_plane(u32::MAX, u32::MAX, &[&data]).is_err());
}
