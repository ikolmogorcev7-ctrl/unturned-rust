//! Host-only checks of recorded bytes. No expected geometry comes from readback.
use super::oracle::PreparedPose;
use serde::Serialize;

pub(super) const EXTENT: usize = 64;
pub(super) const IMAGE_BYTES: usize = EXTENT * EXTENT * 16;
pub(super) const CLEAR: [f32; 4] = [-17.0, -19.0, -23.0, -29.0];

#[derive(Clone, Debug, Serialize)]
pub(super) struct ErrorRow {
    pub pixel: [usize; 2],
    pub mode: usize,
    pub channel: usize,
    pub actual: f32,
    pub actual_bits: String,
    pub expected: f64,
    pub gate: f64,
    pub absolute_error: f64,
    pub relative_error: Option<f64>,
    pub fraction: f64,
}

#[derive(Debug, Serialize)]
pub(super) struct Report {
    pub numeric_checks: usize,
    pub exact_checks: usize,
    pub numeric_failures: usize,
    pub exact_failures: usize,
    pub worst_absolute: ErrorRow,
    pub worst_relative: ErrorRow,
    pub worst_fraction: ErrorRow,
    #[serde(skip)]
    pub rows: Vec<ErrorRow>,
}

pub(super) fn gate(mode: usize, expected: f64) -> f64 {
    super::oracle::allowed_error(mode, expected)
}

fn word(image: &[u8], pixel: [usize; 2], channel: usize) -> u32 {
    let offset = ((pixel[1] * EXTENT + pixel[0]) * 4 + channel) * 4;
    u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap())
}

pub(super) fn check(images: &[Vec<u8>; 3], pose: &PreparedPose) -> Result<Report, String> {
    for image in images {
        if image.len() != IMAGE_BYTES {
            return Err("transport: exact image length/stride".into());
        }
        for bytes in image.as_chunks::<4>().0 {
            if !f32::from_le_bytes(*bytes).is_finite() {
                return Err("transport: nonfinite image output".into());
            }
        }
    }
    if pose.samples.is_empty() || pose.samples.len() > 256 || pose.clear_pixels.is_empty() {
        return Err("inventory: empty/excessive frozen masks".into());
    }
    let mut rows = Vec::new();
    let mut exact_checks = 0;
    let mut exact_failures = 0;
    for (mode, image) in images.iter().enumerate() {
        for sample in &pose.samples {
            if sample.pixel.iter().any(|&v| v >= EXTENT) {
                return Err("inventory: sample pixel out of range".into());
            }
            let expected = [sample.world, sample.uv_depth, sample.color][mode];
            for (channel, &expected) in expected.iter().enumerate() {
                if !expected.is_finite() {
                    return Err("inventory: nonfinite frozen expected".into());
                }
                let bits = word(image, sample.pixel, channel);
                let actual = f32::from_bits(bits);
                let absolute_error = (f64::from(actual) - expected).abs();
                let tolerance = gate(mode, expected);
                rows.push(ErrorRow {
                    pixel: sample.pixel,
                    mode,
                    channel,
                    actual,
                    actual_bits: format!("{bits:08x}"),
                    expected,
                    gate: tolerance,
                    absolute_error,
                    relative_error: (expected != 0.0).then(|| absolute_error / expected.abs()),
                    fraction: absolute_error / tolerance,
                });
            }
            exact_checks += 1;
            exact_failures += usize::from(word(image, sample.pixel, 3) != 1.0f32.to_bits());
        }
        for &pixel in &pose.clear_pixels {
            if pixel.iter().any(|&v| v >= EXTENT) {
                return Err("inventory: clear pixel out of range".into());
            }
            for (channel, clear) in CLEAR.iter().enumerate() {
                exact_checks += 1;
                exact_failures += usize::from(word(image, pixel, channel) != clear.to_bits());
            }
        }
    }
    let maximum = |value: fn(&ErrorRow) -> f64| {
        rows.iter()
            .max_by(|a, b| value(a).total_cmp(&value(b)))
            .unwrap()
            .clone()
    };
    Ok(Report {
        numeric_checks: rows.len(),
        exact_checks,
        numeric_failures: rows.iter().filter(|v| v.fraction > 1.0).count(),
        exact_failures,
        worst_absolute: maximum(|v| v.absolute_error),
        worst_relative: maximum(|v| v.relative_error.unwrap_or(0.0)),
        worst_fraction: maximum(|v| v.fraction),
        rows,
    })
}

pub(super) fn require_pass(report: &Report) -> Result<(), String> {
    if report.numeric_failures != 0 {
        return Err("numeric: frozen raster gate failed".into());
    }
    if report.exact_failures != 0 {
        return Err("coverage: exact alpha/clear failed".into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn synthetic_images(pose: &PreparedPose) -> [Vec<u8>; 3] {
    let clear: Vec<_> = CLEAR.into_iter().flat_map(f32::to_le_bytes).collect();
    let mut images = std::array::from_fn(|_| clear.repeat(EXTENT * EXTENT));
    for sample in &pose.samples {
        for (mode, values) in [sample.world, sample.uv_depth, sample.color]
            .into_iter()
            .enumerate()
        {
            for (channel, value) in values.into_iter().chain([1.0]).enumerate() {
                let offset = ((sample.pixel[1] * EXTENT + sample.pixel[0]) * 4 + channel) * 4;
                images[mode][offset..offset + 4].copy_from_slice(&(value as f32).to_le_bytes());
            }
        }
    }
    images
}
