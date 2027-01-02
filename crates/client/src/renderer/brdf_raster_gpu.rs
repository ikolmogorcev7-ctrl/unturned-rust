//! GPU-011 controlled raster calibration. This module is test-only and never
//! participates in game rendering. Unity-derived math and notice are recorded
//! in docs/agents/agent-3/gpu009/SOURCE_MANIFEST.md and gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt.

#[path = "brdf_raster_gpu/fixtures.rs"]
mod fixtures;
#[path = "brdf_raster_gpu/oracle.rs"]
mod oracle;
#[path = "brdf_raster_gpu/vulkan.rs"]
mod vulkan;

use native_assets::source::sha256;
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, fs, path::PathBuf};

const CLEAR: [f32; 4] = [-17.0, -19.0, -23.0, -29.0];
const PASSES: [&str; 4] = ["rgb", "world_position", "unit_normal", "unit_view"];
const FROZEN_CPU: &str = include_str!("../../../../docs/agents/agent-3/gpu011/fixtures.json");

fn compare_cpu_snapshot(actual: &Value, expected: &Value, path: &str) -> Result<(), String> {
    match (actual, expected) {
        (Value::Number(a), Value::Number(e)) => {
            let a = a.as_f64().ok_or("non-f64 CPU snapshot number")?;
            let e = e.as_f64().ok_or("non-f64 frozen number")?;
            if (a - e).abs() > 1e-12 + 2e-12 * e.abs() {
                return Err(format!(
                    "frozen CPU snapshot mismatch at {path}: {a} versus {e}"
                ));
            }
        }
        (Value::Array(a), Value::Array(e)) if a.len() == e.len() => {
            for (index, (a, e)) in a.iter().zip(e).enumerate() {
                compare_cpu_snapshot(a, e, &format!("{path}[{index}]"))?;
            }
        }
        (Value::Object(a), Value::Object(e)) if a.len() == e.len() => {
            for (key, a) in a {
                let e = e
                    .get(key)
                    .ok_or_else(|| format!("missing frozen key {path}.{key}"))?;
                compare_cpu_snapshot(a, e, &format!("{path}.{key}"))?;
            }
        }
        (a, e) if a == e => {}
        _ => return Err(format!("frozen CPU shape/value mismatch at {path}")),
    }
    Ok(())
}

fn verify_frozen(prepared: &[oracle::PreparedFixture]) -> Result<(), String> {
    let expected: Value = serde_json::from_str(FROZEN_CPU).map_err(|e| e.to_string())?;
    let actual = oracle::snapshot(prepared);
    // Bits and acceptance criteria are exact; only recomputed f64 host values
    // permit tiny platform/parser rounding. This is separate from GPU tolerance.
    if actual["criterion"] != expected["criterion"] {
        return Err("frozen uploaded bits/criterion changed".into());
    }
    let a = actual["quantized_inputs"]
        .as_array()
        .ok_or("CPU input array")?;
    let e = expected["quantized_inputs"]
        .as_array()
        .ok_or("frozen input array")?;
    if a.len() != e.len() {
        return Err("frozen input count changed".into());
    }
    for (a, e) in a.iter().zip(e) {
        for field in [
            "name",
            "uniform_words",
            "vertex_words",
            "indices",
            "control_pixel",
        ] {
            if a[field] != e[field] {
                return Err(format!("frozen uploaded {field} changed"));
            }
        }
    }
    compare_cpu_snapshot(&actual, &expected, "cpu")
}

#[derive(Debug, PartialEq, Eq)]
enum TransportError {
    Stride,
    Length,
    NonFinite,
}

// Transport validity is independent of whether finite pixels are numerically
// correct. RowLength=0 copies are tightly packed RGBA32F: exactly16bytes/pixel.
fn decode(
    bytes: &[u8],
    width: u32,
    height: u32,
    stride: usize,
) -> Result<Vec<[f32; 4]>, TransportError> {
    if stride != 16 {
        return Err(TransportError::Stride);
    }
    let length = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .and_then(|pixels| pixels.checked_mul(stride))
        .ok_or(TransportError::Length)?;
    if width == 0 || height == 0 || bytes.len() != length {
        return Err(TransportError::Length);
    }
    let mut values = Vec::with_capacity(length / 16);
    for pixel in bytes.as_chunks::<16>().0 {
        let rgba = std::array::from_fn(|channel| {
            let offset = channel * 4;
            f32::from_le_bytes(pixel[offset..offset + 4].try_into().unwrap())
        });
        if rgba.iter().any(|value| !value.is_finite()) {
            return Err(TransportError::NonFinite);
        }
        values.push(rgba);
    }
    Ok(values)
}

#[derive(Clone, Debug, Serialize)]
struct ErrorSample {
    fixture: String,
    pass: &'static str,
    pixel: [u32; 2],
    channel: usize,
    actual: f32,
    actual_bits: String,
    expected: f64,
    absolute_error: f64,
    relative_error: Option<f64>,
    allowed_error: f64,
    tolerance_fraction: f64,
}

#[derive(Debug, Serialize)]
struct MathReport {
    samples: usize,
    components: usize,
    clear_pixels: usize,
    wrong_rgb_or_diagnostic: usize,
    wrong_alpha_or_clear: usize,
    worst_absolute: ErrorSample,
    worst_relative: ErrorSample,
    worst_fraction: ErrorSample,
}

fn measure(
    prepared: &oracle::PreparedFixture,
    passes: &[Vec<u8>; 4],
) -> Result<(MathReport, Value), TransportError> {
    let fixture = &prepared.fixture;
    let mut errors = Vec::new();
    let mut wrong_exact = 0;
    let mut trace_passes = Vec::new();
    for (pass, bytes) in passes.iter().enumerate() {
        let image = decode(bytes, fixture.width, fixture.height, 16)?;
        let at = |pixel: [u32; 2]| image[(pixel[1] * fixture.width + pixel[0]) as usize];
        let mut sample_bits = Vec::new();
        for sample in &prepared.samples {
            let actual = at(sample.pixel);
            wrong_exact += usize::from(actual[3].to_bits() != 1.0_f32.to_bits());
            let expected = match pass {
                0 => sample.rgb,
                1 => sample.world_position,
                2 => sample.normal,
                3 => sample.view,
                _ => unreachable!(),
            };
            sample_bits.push(json!({"pixel": sample.pixel,
                "rgba_f32_bits": actual.map(|v| format!("{:08x}", v.to_bits()))}));
            for (channel, (actual, expected)) in
                actual[..3].iter().copied().zip(expected).enumerate()
            {
                let absolute_error = (f64::from(actual) - expected).abs();
                let allowed_error = oracle::allowed_error(pass, expected);
                errors.push(ErrorSample {
                    fixture: fixture.name.clone(),
                    pass: PASSES[pass],
                    pixel: sample.pixel,
                    channel,
                    actual,
                    actual_bits: format!("{:08x}", actual.to_bits()),
                    expected,
                    absolute_error,
                    relative_error: (expected != 0.0).then(|| absolute_error / expected.abs()),
                    allowed_error,
                    tolerance_fraction: absolute_error / allowed_error,
                });
            }
        }
        let mut clear_bits = Vec::new();
        for pixel in &prepared.clear_pixels {
            let actual = at(*pixel);
            wrong_exact += actual
                .iter()
                .zip(CLEAR)
                .filter(|(a, e)| a.to_bits() != e.to_bits())
                .count();
            clear_bits.push(json!({"pixel": pixel,
                "rgba_f32_bits": actual.map(|v| format!("{:08x}", v.to_bits()))}));
        }
        trace_passes
            .push(json!({"pass": PASSES[pass], "samples": sample_bits, "clear": clear_bits}));
    }
    let maximum = |value: fn(&ErrorSample) -> f64| {
        errors
            .iter()
            .max_by(|a, b| value(a).total_cmp(&value(b)))
            .unwrap()
            .clone()
    };
    let report = MathReport {
        samples: prepared.samples.len(),
        components: errors.len(),
        clear_pixels: prepared.clear_pixels.len(),
        wrong_rgb_or_diagnostic: errors.iter().filter(|e| e.tolerance_fraction > 1.0).count(),
        wrong_alpha_or_clear: wrong_exact,
        worst_absolute: maximum(|e| e.absolute_error),
        worst_relative: maximum(|e| e.relative_error.unwrap_or(0.0)),
        worst_fraction: maximum(|e| e.tolerance_fraction),
    };
    Ok((
        report,
        json!({"fixture": fixture.name, "passes": trace_passes}),
    ))
}

fn canonical_hash(source: &str) -> String {
    sha256(source.replace("\r\n", "\n").as_bytes())
}

fn sources() -> Value {
    json!({
        "kernel_utf8_lf_sha256": canonical_hash(include_str!("brdf_shared.wgsl")),
        "raster_utf8_lf_sha256": canonical_hash(include_str!("brdf_raster.wgsl")),
        "compute_wrapper_utf8_lf_sha256": canonical_hash(include_str!("brdf_probe.wgsl")),
        "cpu_oracle_utf8_lf_sha256": canonical_hash(include_str!("brdf_raster_gpu/oracle.rs")),
        "fixtures_source_utf8_lf_sha256": canonical_hash(include_str!("brdf_raster_gpu/fixtures.rs")),
        "frozen_cpu_utf8_lf_sha256": canonical_hash(FROZEN_CPU),
        "vertex_spirv_sha256": sha256(include_bytes!(concat!(env!("OUT_DIR"), "/brdf_raster_vs_main.spv"))),
        "fragment_spirv_sha256": sha256(include_bytes!(concat!(env!("OUT_DIR"), "/brdf_raster_fs_main.spv"))),
        "compute_spirv_sha256": sha256(include_bytes!(concat!(env!("OUT_DIR"), "/brdf_probe_cs_main.spv"))),
        "unity_brdf_sha256": "abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054",
        "compiler": "naga27.0.3 Options::default, PUSH_CONSTANT capability; once clipY flip, positive viewport",
        "glam": "0.30.10, perspective_rh * look_at_rh, NativeWorld, depth0..1"
    })
}

fn write_optional(variable: &str, value: &Value) -> Result<(), Box<dyn Error>> {
    if let Some(path) = std::env::var_os(variable) {
        fs::write(PathBuf::from(path), serde_json::to_vec(value)?)?;
    }
    Ok(())
}

fn repeated_readback_budget(prepared: &[oracle::PreparedFixture]) -> Result<usize, String> {
    let bytes = prepared
        .iter()
        .try_fold(0usize, |total, p| {
            total
                .checked_add(p.budgets.raw_readback_bytes)
                .ok_or("readback sum overflow")
        })?
        .checked_mul(2)
        .ok_or("repeat readback overflow")?;
    if bytes > oracle::MAX_READBACK_BYTES {
        return Err("four-pass readback INCLUDING repeats exceeds4MiB before Vulkan".into());
    }
    Ok(bytes)
}

fn run() -> Result<(), Box<dyn Error>> {
    // All fixture, math and aggregate-budget checks finish before Vulkan exists.
    let prepared = oracle::prepare(&fixtures::fixtures())?;
    verify_frozen(&prepared)?;
    let execution_raw_readback_bytes = repeated_readback_budget(&prepared)?;
    let probe = vulkan::RasterProbe::new()?;
    let mut reports = Vec::new();
    let mut traces = Vec::new();
    let mut math_failures = 0;
    let mut fault_checks = false;
    for fixture in &prepared {
        let upload = vulkan::RasterUpload {
            width: fixture.fixture.width,
            height: fixture.fixture.height,
            vertices: fixture.fixture.vertex_bytes(),
            indices: fixture.fixture.indices.clone(),
            uniform: fixture
                .fixture
                .uniform_bytes()
                .try_into()
                .expect("uniform160"),
            clear: CLEAR,
        };
        let frame = probe.render(&upload)?;
        let (report, trace) = measure(fixture, &frame.passes)
            .map_err(|error| format!("GPU011 malformed readback: {error:?}"))?;
        if reports.is_empty() {
            let pixel = fixture.samples[0].pixel;
            let offset = ((pixel[1] * upload.width + pixel[0]) * 16) as usize;
            let mut wrong = frame.passes.clone();
            wrong[0][offset..offset + 4]
                .copy_from_slice(&((fixture.samples[0].rgb[0] + 1.0) as f32).to_le_bytes());
            assert!(measure(fixture, &wrong).unwrap().0.wrong_rgb_or_diagnostic > 0);
            wrong[0][offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(matches!(
                measure(fixture, &wrong),
                Err(TransportError::NonFinite)
            ));
            fault_checks = true;
        }
        let repeat = probe.render(&upload)?;
        let identical = frame.passes == repeat.passes;
        math_failures += report.wrong_rgb_or_diagnostic + report.wrong_alpha_or_clear;
        assert!(
            identical
                && frame.guards_ok
                && repeat.guards_ok
                && frame.input_unchanged
                && repeat.input_unchanged,
            "GPU011 repeat/guard/input failure"
        );
        reports.push(json!({"fixture": fixture.fixture.name, "math": report,
            "repeat_bit_identical": identical, "guards_ok": frame.guards_ok,
            "input_unchanged": frame.input_unchanged, "budgets": frame.budgets,
            "repeat_budgets": repeat.budgets,
            "actual_upload_sha256": {"vertex": sha256(&upload.vertices),
                "indices": sha256(&fixture.fixture.index_bytes()), "uniform": sha256(&upload.uniform)}}));
        traces.push(trace);
    }
    let device = probe.finish()?;
    let actual = json!({"task": "GPU-011", "head": std::env::var("GPU011_HEAD_SHA").ok(),
        "meaning": "GPU actual bits only; CPU expected is a separate frozen fixture",
        "source_hashes": sources(), "fixtures": traces});
    let receipt = json!({"task": "GPU-011", "base": "93bd0bd48466f07117c967902ac4d1e060051df25360f51bdc296d330e47bd44",
        "head": std::env::var("GPU011_HEAD_SHA").ok(), "device": device,
        "source_hashes": sources(), "fixtures": reports,
        "fault_injections_verified": fault_checks, "math_failures": math_failures,
        "execution_raw_readback_bytes_including_repeats": execution_raw_readback_bytes,
        "original_runtime_or_golden_proof": false});
    write_optional("GPU011_ACTUAL_PATH", &actual)?;
    write_optional("GPU011_RECEIPT_PATH", &receipt)?;
    println!("GPU011_ACTUAL_JSON={}", serde_json::to_string(&actual)?);
    println!("GPU011_RASTER_JSON={}", serde_json::to_string(&receipt)?);
    assert_eq!(
        math_failures, 0,
        "GPU011 wrong-math failure; finite wire decoded (see receipt)"
    );
    Ok(())
}

#[test]
#[ignore = "requires graphics/RGBA32F/Khronos+syncvalidation; tools/dev.ps1 -Agent3 -Gpu"]
fn brdf1_raster_matches_independent_pixel_reference() {
    run().expect("GPU011 capability/validation absence is NOT a passing skip");
}

#[test]
fn rgba32f_transport_is_separate_from_wrong_math() {
    assert!(decode(&[0; 16], 1, 1, 16).is_ok());
    assert_eq!(decode(&[0; 16], 1, 1, 32), Err(TransportError::Stride));
    assert_eq!(decode(&[0; 15], 1, 1, 16), Err(TransportError::Length));
    assert_eq!(decode(&[0; 17], 1, 1, 16), Err(TransportError::Length));
    assert_eq!(
        decode(&[], u32::MAX, u32::MAX, 16),
        Err(TransportError::Length)
    );
    let mut bad = [0; 16];
    bad[..4].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert_eq!(decode(&bad, 1, 1, 16), Err(TransportError::NonFinite));
}

#[test]
fn gpu011_cpu_frozen_snapshot_matches_without_gpu() {
    let prepared = oracle::prepare(&fixtures::fixtures()).unwrap();
    verify_frozen(&prepared).unwrap();
    assert_eq!(repeated_readback_budget(&prepared).unwrap(), 1_474_560);
    let mut excessive = prepared[..1].to_vec();
    excessive[0].budgets.raw_readback_bytes = oracle::MAX_READBACK_BYTES / 2 + 1;
    assert!(repeated_readback_budget(&excessive).is_err());
    let fixture = &prepared[0];
    let pixels = (fixture.fixture.width * fixture.fixture.height) as usize;
    let mut passes: [Vec<u8>; 4] = std::array::from_fn(|_| {
        (0..pixels)
            .flat_map(|_| CLEAR.into_iter().flat_map(f32::to_le_bytes))
            .collect()
    });
    for (pass, bytes) in passes.iter_mut().enumerate() {
        for sample in &fixture.samples {
            let expected = [
                sample.rgb,
                sample.world_position,
                sample.normal,
                sample.view,
            ][pass];
            let offset =
                ((sample.pixel[1] * fixture.fixture.width + sample.pixel[0]) * 16) as usize;
            for (channel, value) in expected.into_iter().chain([1.0]).enumerate() {
                bytes[offset + channel * 4..offset + channel * 4 + 4]
                    .copy_from_slice(&(value as f32).to_le_bytes());
            }
        }
    }
    let report = measure(fixture, &passes).unwrap().0;
    assert_eq!(
        report.wrong_rgb_or_diagnostic + report.wrong_alpha_or_clear,
        0
    );
    let pixel = fixture.samples[0].pixel;
    let offset = ((pixel[1] * fixture.fixture.width + pixel[0]) * 16) as usize;
    passes[0][offset..offset + 4]
        .copy_from_slice(&((fixture.samples[0].rgb[0] + 1.0) as f32).to_le_bytes());
    assert_eq!(
        measure(fixture, &passes).unwrap().0.wrong_rgb_or_diagnostic,
        1
    );
    passes[0][offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(matches!(
        measure(fixture, &passes),
        Err(TransportError::NonFinite)
    ));
}
