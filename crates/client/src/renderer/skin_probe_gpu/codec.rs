//! GPU-012 private test-only little-endian wire codec. No Rust memory casts.
//! The complete bounded raw input is checked before decoded geometry is retained.
//! Authority: docs/contracts/GPU_SKIN_POSITIONS_V1.md; no production scene DTO.

use super::oracle;

pub(super) const VERSION: u32 = 1;
pub(super) const HEADER_BYTES: usize = 16;
pub(super) const PALETTE_STRIDE: usize = 64;
pub(super) const VERTEX_STRIDE: usize = 48;
pub(super) const OUTPUT_STRIDE: usize = 16;
pub(super) const CAPACITY: usize = 1024;
pub(super) const MAX_PALETTE: usize = 256;
pub(super) const OUTPUT_BYTES: usize = CAPACITY * OUTPUT_STRIDE;
pub(super) const MAX_FIXTURES: usize = 16;
pub(super) const MAX_READBACK_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub(super) struct RawVertex {
    pub position: [f32; 3],
    pub indices: [u32; 4],
    pub weights: [f32; 4],
}

#[derive(Clone, Debug)]
pub(super) struct Pack {
    pub header: [u8; HEADER_BYTES],
    pub palette: Vec<u8>,
    pub vertices: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(super) struct Validated {
    pub vertex_count: usize,
    pub palette_count: usize,
    pub palette: Vec<[f32; 16]>,
    pub vertices: Vec<RawVertex>,
}

/// Products are checked independently of count validity, permitting executable
/// overflow negatives even on hosts where the u32 wire count fits usize.
pub(super) fn payload_lengths(vertices: usize, palette: usize) -> Result<[usize; 4], String> {
    let vertex_bytes = vertices
        .checked_mul(VERTEX_STRIDE)
        .ok_or("vertex byte overflow")?;
    let palette_bytes = palette
        .checked_mul(PALETTE_STRIDE)
        .ok_or("palette byte overflow")?;
    if !(1..=CAPACITY).contains(&vertices) || !(1..=MAX_PALETTE).contains(&palette) {
        return Err("skin count outside VERSION1 limits".into());
    }
    HEADER_BYTES
        .checked_add(palette_bytes)
        .and_then(|v| v.checked_add(vertex_bytes))
        .and_then(|v| v.checked_add(OUTPUT_BYTES))
        .ok_or("payload sum overflow")?;
    Ok([HEADER_BYTES, palette_bytes, vertex_bytes, OUTPUT_BYTES])
}

pub(super) fn planned_readback_bytes(fixture_count: usize) -> Result<usize, String> {
    let bytes = fixture_count
        .checked_mul(OUTPUT_BYTES)
        .and_then(|v| v.checked_mul(2))
        .ok_or("planned repeated readback overflow")?;
    if !(1..=MAX_FIXTURES).contains(&fixture_count) || bytes > MAX_READBACK_BYTES {
        return Err("planned fixture/readback limit before Vulkan".into());
    }
    Ok(bytes)
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn scalar(bytes: &[u8], offset: usize) -> f32 {
    f32::from_bits(word(bytes, offset))
}
fn matrix(bytes: &[u8]) -> [f32; 16] {
    std::array::from_fn(|i| scalar(bytes, i * 4))
}
fn vertex(bytes: &[u8]) -> RawVertex {
    RawVertex {
        position: std::array::from_fn(|i| scalar(bytes, i * 4)),
        indices: std::array::from_fn(|i| word(bytes, 16 + i * 4)),
        weights: std::array::from_fn(|i| scalar(bytes, 32 + i * 4)),
    }
}

fn validate_vertex(palette: &[[f32; 16]], vertex: RawVertex) -> Result<(), String> {
    if vertex
        .indices
        .iter()
        .any(|&index| index > u32::from(u16::MAX))
    {
        return Err("raw skin index is not zero-extended u16".into());
    }
    if !vertex.position.iter().all(|value| value.is_finite()) {
        return Err("nonfinite wire position".into());
    }
    let mut sum = 0.0f64;
    for (&index, &weight) in vertex.indices.iter().zip(&vertex.weights) {
        if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
            return Err("wire weight finite/range policy".into());
        }
        if weight > 0.0 && index as usize >= palette.len() {
            return Err("positive wire weight requires valid palette index".into());
        }
        sum += f64::from(weight);
    }
    if (sum - 1.0).abs() > 1e-4 {
        return Err("wire weights must retain sum within1e-4".into());
    }
    // The independent oracle validates numerical input domain, unchanged f32
    // weight sums, active indices, and all declared f32/FMA arithmetic schedules.
    oracle::evaluate(palette, vertex.position, vertex.indices, vertex.weights)?;
    Ok(())
}

pub(super) fn validate(
    header: &[u8],
    palette: &[u8],
    vertices: &[u8],
) -> Result<Validated, String> {
    if header.len() != HEADER_BYTES {
        return Err("header length must be exactly16".into());
    }
    if word(header, 0) != VERSION || word(header, 12) != 0 {
        return Err("header version/reserved".into());
    }
    let vertex_count = usize::try_from(word(header, 4)).map_err(|_| "vertex count conversion")?;
    let palette_count = usize::try_from(word(header, 8)).map_err(|_| "palette count conversion")?;
    let sizes = payload_lengths(vertex_count, palette_count)?;
    if palette.len() != sizes[1] || vertices.len() != sizes[2] {
        return Err("palette/vertex exact payload length or stride mismatch".into());
    }
    // Bounded scratch is16KiB on the stack, not retained decoded geometry. No
    // output/vertex Vec is allocated until EVERY matrix and vertex has passed.
    let mut stack_palette = [[0.0f32; 16]; MAX_PALETTE];
    for (target, bytes) in stack_palette
        .iter_mut()
        .zip(palette.as_chunks::<PALETTE_STRIDE>().0)
    {
        *target = matrix(bytes);
    }
    let checked_palette = &stack_palette[..palette_count];
    oracle::validate_palette(checked_palette)?;
    for bytes in vertices.as_chunks::<VERTEX_STRIDE>().0 {
        if word(bytes, 12) != 0 {
            return Err("position padding must be canonical+0".into());
        }
        validate_vertex(checked_palette, vertex(bytes))?;
    }
    Ok(Validated {
        vertex_count,
        palette_count,
        palette: checked_palette.to_vec(),
        vertices: vertices
            .as_chunks::<VERTEX_STRIDE>()
            .0
            .iter()
            .map(|bytes| vertex(bytes))
            .collect(),
    })
}

pub(super) fn pack(palette: &[[f32; 16]], vertices: &[RawVertex]) -> Result<Pack, String> {
    let sizes = payload_lengths(vertices.len(), palette.len())?;
    oracle::validate_palette(palette)?;
    for &value in vertices {
        validate_vertex(palette, value)?;
    }
    let mut header = [0; HEADER_BYTES];
    for (offset, value) in [
        (0, VERSION),
        (4, vertices.len() as u32),
        (8, palette.len() as u32),
        (12, 0),
    ] {
        header[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut palette_bytes = Vec::with_capacity(sizes[1]);
    for matrix in palette {
        for value in matrix {
            palette_bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut vertex_bytes = Vec::with_capacity(sizes[2]);
    for value in vertices {
        for component in value.position {
            vertex_bytes.extend_from_slice(&component.to_le_bytes());
        }
        vertex_bytes.extend_from_slice(&0u32.to_le_bytes());
        for index in value.indices {
            vertex_bytes.extend_from_slice(&index.to_le_bytes());
        }
        for weight in value.weights {
            vertex_bytes.extend_from_slice(&weight.to_le_bytes());
        }
    }
    Ok(Pack {
        header,
        palette: palette_bytes,
        vertices: vertex_bytes,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TransportError {
    Count,
    Stride,
    Length { expected: usize, actual: usize },
    NonFinite { vertex: usize, coordinate: usize },
    Subnormal { vertex: usize, coordinate: usize },
    Padding { vertex: usize, bits: u32 },
}

pub(super) fn decode_output(
    bytes: &[u8],
    count: usize,
    stride: usize,
) -> Result<Vec<[f32; 3]>, TransportError> {
    if !(1..=CAPACITY).contains(&count) {
        return Err(TransportError::Count);
    }
    if stride != OUTPUT_STRIDE {
        return Err(TransportError::Stride);
    }
    let expected = count.checked_mul(stride).ok_or(TransportError::Count)?;
    if bytes.len() != expected {
        return Err(TransportError::Length {
            expected,
            actual: bytes.len(),
        });
    }
    // Validate the entire active payload first. Tail/canary bytes deliberately
    // are not active transport and must be checked separately by the host owner.
    for (index, bytes) in bytes.as_chunks::<OUTPUT_STRIDE>().0.iter().enumerate() {
        let padding = word(bytes, 12);
        if padding != 0 {
            return Err(TransportError::Padding {
                vertex: index,
                bits: padding,
            });
        }
        for coordinate in 0..3 {
            let value = scalar(bytes, coordinate * 4);
            if !value.is_finite() {
                return Err(TransportError::NonFinite {
                    vertex: index,
                    coordinate,
                });
            }
            if value != 0.0 && !value.is_normal() {
                return Err(TransportError::Subnormal {
                    vertex: index,
                    coordinate,
                });
            }
        }
    }
    Ok(bytes
        .as_chunks::<OUTPUT_STRIDE>()
        .0
        .iter()
        .map(|bytes| std::array::from_fn(|c| scalar(bytes, c * 4)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Pack {
        let identity = native_engine::rig::Affine::IDENTITY.to_cols();
        pack(
            &[identity],
            &[RawVertex {
                position: [1.0, 2.0, 3.0],
                indices: [0, 65535, 65535, 65535],
                weights: [1.0, 0.0, -0.0, 0.0],
            }],
        )
        .unwrap()
    }
    fn replace(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn manual_wire_layout_roundtrip_preserves_negative_zero_and_sentinels() {
        let packed = example();
        assert_eq!(
            packed.header,
            [1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(packed.palette.len(), 64);
        assert_eq!(packed.vertices.len(), 48);
        assert_eq!(word(&packed.vertices, 12), 0);
        assert_eq!(word(&packed.vertices, 20), 65535);
        assert_eq!(word(&packed.vertices, 40), (-0.0f32).to_bits());
        let checked = validate(&packed.header, &packed.palette, &packed.vertices).unwrap();
        assert_eq!(checked.vertex_count, 1);
        assert_eq!(checked.palette_count, 1);
        assert_eq!(
            checked.palette[0],
            native_engine::rig::Affine::IDENTITY.to_cols()
        );
        assert_eq!(
            checked.vertices[0].weights[2].to_bits(),
            (-0.0f32).to_bits()
        );
        assert_eq!(checked.vertices[0].indices, [0, 65535, 65535, 65535]);
        assert_eq!(
            payload_lengths(1024, 256).unwrap().iter().sum::<usize>(),
            81936
        );
        assert_eq!(planned_readback_bytes(16).unwrap(), 524288);
        for zero_lane in 0..4 {
            let mut raw = RawVertex {
                position: [-0.0, 2.0, 3.0],
                indices: [65535; 4],
                weights: [-0.0; 4],
            };
            let active = (zero_lane + 1) % 4;
            raw.indices[active] = 0;
            raw.weights[active] = 1.0;
            let mut matrix = native_engine::rig::Affine::IDENTITY.to_cols();
            matrix[3] = -0.0;
            matrix[4] = -0.0;
            let bytes = pack(&[matrix], &[raw]).unwrap();
            let decoded = validate(&bytes.header, &bytes.palette, &bytes.vertices).unwrap();
            assert_eq!(decoded.vertices[0].indices[zero_lane], 65535);
            assert_eq!(
                decoded.vertices[0].weights[zero_lane].to_bits(),
                (-0.0f32).to_bits()
            );
            assert_eq!(word(&bytes.palette, 12), (-0.0f32).to_bits());
            assert_eq!(decoded.palette[0][4].to_bits(), (-0.0f32).to_bits());
            assert_eq!(
                decoded.vertices[0].position[0].to_bits(),
                (-0.0f32).to_bits()
            );
        }
    }

    #[test]
    fn raw_invalid_inputs_fail_without_vulkan_or_retained_geometry() {
        let source = example();
        let reject = |p: Pack| assert!(validate(&p.header, &p.palette, &p.vertices).is_err());
        for (offset, values) in [
            (0, vec![0, 2, u32::MAX]),
            (4, vec![0, 1025, u32::MAX]),
            (8, vec![0, 257, u32::MAX]),
            (12, vec![1, u32::MAX]),
        ] {
            for value in values {
                let mut p = source.clone();
                replace(&mut p.header, offset, value);
                reject(p);
            }
        }
        assert!(validate(&source.header[..15], &source.palette, &source.vertices).is_err());
        let mut header = source.header.to_vec();
        header.push(0);
        assert!(validate(&header, &source.palette, &source.vertices).is_err());
        for palette in [true, false] {
            for missing in [true, false] {
                let mut p = source.clone();
                let bytes = if palette {
                    &mut p.palette
                } else {
                    &mut p.vertices
                };
                if missing {
                    bytes.pop();
                } else {
                    bytes.push(0);
                }
                reject(p);
            }
        }
        for value in [(-0.0f32).to_bits(), 1] {
            let mut p = source.clone();
            replace(&mut p.vertices, 12, value);
            reject(p);
        }
        // All indices are u16-extended, even when their corresponding weight0.
        let mut p = source.clone();
        replace(&mut p.vertices, 20, 65536);
        reject(p);
        let mut p = source.clone();
        replace(&mut p.vertices, 16, 1);
        reject(p);
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            65.0,
            2.0f32.powi(-13),
            f32::from_bits(1),
        ] {
            let mut p = source.clone();
            replace(&mut p.vertices, 0, value.to_bits());
            reject(p);
        }
        for value in [
            f32::NAN,
            f32::INFINITY,
            -0.5,
            1.1,
            0.0,
            0.5,
            2.0f32.powi(-17),
        ] {
            let mut p = source.clone();
            replace(&mut p.vertices, 32, value.to_bits());
            reject(p);
        }
        let mut p = source.clone();
        replace(&mut p.vertices, 32, (1.0 - 2.0f32.powi(-17)).to_bits());
        replace(&mut p.vertices, 36, 2.0f32.powi(-17).to_bits());
        replace(&mut p.vertices, 20, 0);
        reject(p); // Sum1 and valid indices: specifically outside positive-weight domain.
        // Legal per-weight domain but sum outside the unchanged f64 tolerance.
        let mut p = source.clone();
        replace(&mut p.vertices, 36, 0.0002f32.to_bits());
        replace(&mut p.vertices, 20, 0);
        reject(p);
        for (offset, value) in [
            (0, f32::NAN),
            (0, f32::INFINITY),
            (0, 17.0),
            (0, 2.0f32.powi(-13)),
            (12, 0.001),
            (60, 0.999),
            (0, 0.0),
            (48, 65.0),
            (48, 2.0f32.powi(-13)),
        ] {
            let mut p = source.clone();
            replace(&mut p.palette, offset, value.to_bits());
            reject(p);
        }
        assert!(payload_lengths(usize::MAX, 1).is_err());
        assert!(payload_lengths(1, usize::MAX).is_err());
        for count in [0, 17, usize::MAX] {
            assert!(planned_readback_bytes(count).is_err());
        }
    }

    #[test]
    fn active_output_transport_validates_exact_padding_and_normal_values() {
        let mut bytes = [0u8; 16];
        replace(&mut bytes, 0, (-0.0f32).to_bits());
        let decoded = decode_output(&bytes, 1, 16).unwrap();
        assert_eq!(decoded[0][0].to_bits(), (-0.0f32).to_bits());
        assert_eq!(decode_output(&bytes, 0, 16), Err(TransportError::Count));
        assert_eq!(decode_output(&bytes, 1025, 16), Err(TransportError::Count));
        assert_eq!(decode_output(&bytes, 1, 12), Err(TransportError::Stride));
        assert!(matches!(
            decode_output(&bytes[..15], 1, 16),
            Err(TransportError::Length { .. })
        ));
        let mut extra = bytes.to_vec();
        extra.push(0);
        assert!(matches!(
            decode_output(&extra, 1, 16),
            Err(TransportError::Length { .. })
        ));
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut bad = bytes;
            replace(&mut bad, 0, value.to_bits());
            assert!(matches!(
                decode_output(&bad, 1, 16),
                Err(TransportError::NonFinite { .. })
            ));
        }
        let mut bad = bytes;
        replace(&mut bad, 4, 1);
        assert!(matches!(
            decode_output(&bad, 1, 16),
            Err(TransportError::Subnormal { .. })
        ));
        for padding in [1, (-0.0f32).to_bits(), f32::NAN.to_bits()] {
            let mut bad = bytes;
            replace(&mut bad, 12, padding);
            assert!(matches!(
                decode_output(&bad, 1, 16),
                Err(TransportError::Padding { .. })
            ));
        }
    }
}
