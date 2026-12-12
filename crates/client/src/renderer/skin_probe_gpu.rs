//! GPU-012 private test-only native position skinning calibration.
//! Contract: docs/contracts/GPU_SKIN_POSITIONS_V1.md. No game path calls this.

#[path = "skin_probe_gpu/codec.rs"]
mod codec;
#[path = "skin_probe_gpu/fixtures.rs"]
mod fixtures;
#[path = "skin_probe_gpu/oracle.rs"]
mod oracle;
#[path = "skin_probe_gpu/vulkan.rs"]
mod vulkan;

use native_assets::source::sha256;
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, fs, path::PathBuf};

const FROZEN: &str = include_str!("../../../../docs/agents/agent-3/gpu012/fixtures.json");
const BASE: &str = "b634ab4417729dc8ed8decbf9aee72819742cfd6a189a76e27febf9eb11526fb";

// GPU-013's test-only bridge calls the accepted implementation. Neither the old
// codec/oracle modules nor the standalone GPU-012 fixture path are changed.
pub(super) type DrawSkinExpected = ([f64; 3], [f64; 3], [f64; 3]);

pub(super) fn draw_pack(
    palette: &[[f32; 16]],
    positions: &[[f32; 3]],
    indices: &[[u16; 4]],
    weights: &[[f32; 4]],
) -> Result<[Vec<u8>; 3], String> {
    if positions.len() != indices.len() || positions.len() != weights.len() {
        return Err("draw skin channel counts".into());
    }
    let vertices: Vec<_> = positions
        .iter()
        .zip(indices)
        .zip(weights)
        .map(|((&position, &indices), &weights)| codec::RawVertex {
            position,
            indices: indices.map(u32::from),
            weights,
        })
        .collect();
    let pack = codec::pack(palette, &vertices)?;
    Ok([pack.header.to_vec(), pack.palette, pack.vertices])
}

pub(super) fn draw_validate(header: &[u8], palette: &[u8], vertices: &[u8]) -> Result<(), String> {
    codec::validate(header, palette, vertices).map(|_| ())
}

pub(super) fn draw_evaluate(
    palette: &[[f32; 16]],
    position: [f32; 3],
    indices: [u32; 4],
    weights: [f32; 4],
) -> Result<DrawSkinExpected, String> {
    let v = oracle::evaluate(palette, position, indices, weights)?;
    Ok((v.xyz, v.s, v.t))
}

pub(super) fn draw_decode_output(
    bytes: &[u8],
    count: usize,
    stride: usize,
) -> Result<Vec<[f32; 3]>, String> {
    codec::decode_output(bytes, count, stride).map_err(|e| format!("GPU012 transport: {e:?}"))
}

pub(super) fn draw_measure(
    name: &str,
    positions: &[[f32; 3]],
    expected: &[DrawSkinExpected],
) -> Result<Value, String> {
    let expected: Vec<_> = expected
        .iter()
        .map(|&(xyz, s, t)| oracle::Expected { xyz, s, t })
        .collect();
    serde_json::to_value(measure(name, positions, &expected)?).map_err(|e| e.to_string())
}

pub(super) fn draw_sources() -> Value {
    sources()
}

fn compare_snapshot(actual: &Value, frozen: &Value, path: &str) -> Result<(), String> {
    match (actual, frozen) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().ok_or("CPU number")?;
            let b = b.as_f64().ok_or("frozen number")?;
            if (a - b).abs() > 1e-12 + 2e-12 * b.abs() {
                return Err(format!("CPU snapshot changed at {path}: {a} versus {b}"));
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                compare_snapshot(a, b, &format!("{path}[{i}]"))?;
            }
        }
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            for (key, a) in a {
                compare_snapshot(
                    a,
                    b.get(key).ok_or_else(|| format!("missing {path}.{key}"))?,
                    &format!("{path}.{key}"),
                )?;
            }
        }
        (a, b) if a == b => {}
        _ => return Err(format!("CPU snapshot shape/value changed at {path}")),
    }
    Ok(())
}

fn bit_vector(value: &Value, field: &str) -> Result<[f64; 3], String> {
    let values = value[field]
        .as_array()
        .ok_or_else(|| format!("missing {field}"))?;
    if values.len() != 3 {
        return Err("frozen coordinate count".into());
    }
    let mut result = [0.0; 3];
    for (out, v) in result.iter_mut().zip(values) {
        let word = v.as_str().ok_or("frozen f64 word")?;
        if word.len() != 16 {
            return Err("frozen f64 word length".into());
        }
        *out = f64::from_bits(u64::from_str_radix(word, 16).map_err(|e| e.to_string())?);
        if !out.is_finite() {
            return Err("frozen nonfinite f64".into());
        }
    }
    Ok(result)
}

fn frozen_expected(fixtures: &[fixtures::Fixture]) -> Result<Vec<Vec<oracle::Expected>>, String> {
    let frozen: Value = serde_json::from_str(FROZEN).map_err(|e| e.to_string())?;
    let snapshot = oracle::snapshot(fixtures)?;
    compare_snapshot(&snapshot, &frozen, "snapshot")?;
    let cases = frozen["fixtures"].as_array().ok_or("frozen fixtures")?;
    if cases.len() != fixtures.len() {
        return Err("frozen fixture inventory".into());
    }
    let live = snapshot["fixtures"].as_array().ok_or("live fixtures")?;
    let mut result = Vec::new();
    for ((case, actual), fixture) in cases.iter().zip(live).zip(fixtures) {
        for field in [
            "name",
            "vertex_count",
            "palette_count",
            "header_words",
            "palette_words",
            "vertex_words",
        ] {
            if case[field] != actual[field] {
                return Err(format!(
                    "frozen exact field changed: {}.{field}",
                    fixture.name
                ));
            }
        }
        let expected = case["expected"].as_array().ok_or("frozen expected")?;
        if expected.len() != fixture.positions.len() {
            return Err("frozen vertex inventory".into());
        }
        result.push(
            expected
                .iter()
                .map(|v| {
                    Ok(oracle::Expected {
                        xyz: bit_vector(v, "xyz_bits")?,
                        s: bit_vector(v, "s_bits")?,
                        t: bit_vector(v, "t_bits")?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?,
        );
    }
    Ok(result)
}

fn pack_fixture(f: &fixtures::Fixture) -> Result<codec::Pack, String> {
    if f.positions.len() != f.indices.len() || f.positions.len() != f.weights.len() {
        return Err("fixture channel counts".into());
    }
    let vertices: Vec<_> = f
        .positions
        .iter()
        .zip(&f.indices)
        .zip(&f.weights)
        .map(|((&position, &indices), &weights)| codec::RawVertex {
            position,
            indices: indices.map(u32::from),
            weights,
        })
        .collect();
    codec::pack(&f.palette, &vertices)
}

fn execution_budget(packs: &[codec::Pack]) -> Result<usize, String> {
    for packed in packs {
        codec::validate(&packed.header, &packed.palette, &packed.vertices)?;
    }
    codec::planned_readback_bytes(packs.len())
}

fn verify_upload_words(packs: &[codec::Pack]) -> Result<(), String> {
    let frozen: Value = serde_json::from_str(FROZEN).map_err(|e| e.to_string())?;
    let cases = frozen["fixtures"].as_array().ok_or("frozen upload cases")?;
    if cases.len() != packs.len() {
        return Err("frozen upload inventory".into());
    }
    for (pack, case) in packs.iter().zip(cases) {
        for (field, bytes) in [
            ("header_words", pack.header.as_slice()),
            ("palette_words", pack.palette.as_slice()),
            ("vertex_words", pack.vertices.as_slice()),
        ] {
            let words = case[field].as_array().ok_or("frozen upload words")?;
            if words.len() * 4 != bytes.len() {
                return Err(format!("frozen {field} byte count"));
            }
            for (raw, expected) in bytes.as_chunks::<4>().0.iter().zip(words) {
                let expected = u32::from_str_radix(expected.as_str().ok_or("frozen word")?, 16)
                    .map_err(|e| e.to_string())?;
                if u32::from_le_bytes(*raw) != expected {
                    return Err(format!("actual codec {field} differs from frozen upload"));
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
struct ErrorSample {
    fixture: String,
    vertex: usize,
    coordinate: usize,
    actual: f32,
    actual_bits: String,
    expected: f64,
    s: f64,
    t: f64,
    absolute_error: f64,
    relative_error: Option<f64>,
    tolerance_fraction: f64,
}
#[derive(Debug, Serialize)]
struct MathReport {
    coordinates: usize,
    failures: usize,
    worst_absolute: ErrorSample,
    worst_relative: ErrorSample,
    worst_fraction: ErrorSample,
}
fn measure(
    name: &str,
    positions: &[[f32; 3]],
    expected: &[oracle::Expected],
) -> Result<MathReport, String> {
    if positions.len() != expected.len() || positions.is_empty() {
        return Err("math vertex counts".into());
    }
    let mut errors = Vec::with_capacity(positions.len() * 3);
    for (vertex, (actual, expected)) in positions.iter().zip(expected).enumerate() {
        for (coordinate, actual) in actual.iter().copied().enumerate() {
            if !(actual == 0.0 || actual.is_normal()) {
                return Err("non-normal/nonfinite math input".into());
            }
            let reference = expected.xyz[coordinate];
            let s = expected.s[coordinate];
            let t = expected.t[coordinate];
            if !reference.is_finite() || !s.is_finite() || !t.is_finite() || t <= 0.0 {
                return Err("invalid frozen gate".into());
            }
            let absolute_error = (f64::from(actual) - reference).abs();
            errors.push(ErrorSample {
                fixture: name.into(),
                vertex,
                coordinate,
                actual,
                actual_bits: format!("{:08x}", actual.to_bits()),
                expected: reference,
                s,
                t,
                absolute_error,
                relative_error: (reference != 0.0).then(|| absolute_error / reference.abs()),
                tolerance_fraction: absolute_error / t,
            });
        }
    }
    let maximum = |f: fn(&ErrorSample) -> f64| {
        errors
            .iter()
            .max_by(|a, b| f(a).total_cmp(&f(b)))
            .unwrap()
            .clone()
    };
    Ok(MathReport {
        coordinates: errors.len(),
        failures: errors.iter().filter(|v| v.tolerance_fraction > 1.0).count(),
        worst_absolute: maximum(|v| v.absolute_error),
        worst_relative: maximum(|v| v.relative_error.unwrap_or(0.0)),
        worst_fraction: maximum(|v| v.tolerance_fraction),
    })
}

fn canonical_hash(value: &str) -> String {
    sha256(value.replace("\r\n", "\n").as_bytes())
}
fn sources() -> Value {
    json!({
        "codec_utf8_lf_sha256":canonical_hash(include_str!("skin_probe_gpu/codec.rs")),
        "oracle_utf8_lf_sha256":canonical_hash(include_str!("skin_probe_gpu/oracle.rs")),
        "fixtures_source_utf8_lf_sha256":canonical_hash(include_str!("skin_probe_gpu/fixtures.rs")),
        "frozen_expected_utf8_lf_sha256":canonical_hash(FROZEN),
        "shader_utf8_lf_sha256":canonical_hash(include_str!("skin_probe.wgsl")),
        "spirv_sha256":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/skin_probe_cs_main.spv"))),
        "engine_rig_utf8_lf_sha256":canonical_hash(include_str!("../../../engine/src/rig.rs")),
        "engine_affine_utf8_lf_sha256":canonical_hash(include_str!("../../../engine/src/rig/affine.rs")),
        "engine_skin_utf8_lf_sha256":canonical_hash(include_str!("../../../engine/src/rig/skin.rs")),
        "compiler":"Naga27.0.3 Options::default, core f32/u32; no optional arithmetic features"
    })
}
fn save(variable: &str, value: &Value) -> Result<(), Box<dyn Error>> {
    if let Some(path) = std::env::var_os(variable) {
        fs::write(PathBuf::from(path), serde_json::to_vec(value)?)?;
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures::fixtures()?;
    let expected = frozen_expected(&fixtures)?;
    let packs = fixtures
        .iter()
        .map(pack_fixture)
        .collect::<Result<Vec<_>, _>>()?;
    let readback_bytes = execution_budget(&packs)?;
    verify_upload_words(&packs)?;
    let cpu = fixtures
        .iter()
        .zip(&expected)
        .map(|(f, e)| measure(&f.name, &f.engine_positions, e))
        .collect::<Result<Vec<_>, _>>()?;
    if cpu.iter().any(|r| r.failures != 0) {
        return Err("engine CPU failed frozenT before Vulkan".into());
    }
    let probe = vulkan::SkinProbe::new()?;
    let mut reports = Vec::new();
    let mut traces = Vec::new();
    let mut failures = 0;
    let mut faults = false;
    for (((f, pack), expected), cpu) in fixtures.iter().zip(packs).zip(expected).zip(cpu) {
        let dispatch = probe.dispatch(&pack.header, &pack.palette, &pack.vertices)?;
        let actual = codec::decode_output(&dispatch.active_bytes, f.positions.len(), 16)
            .map_err(|e| format!("GPU012 malformed output: {e:?}"))?;
        let gpu = measure(&f.name, &actual, &expected)?;
        let mut direct_max = 0.0f64;
        for ((gpu, cpu), e) in actual.iter().zip(&f.engine_positions).zip(&expected) {
            for ((gpu, cpu), t) in gpu.iter().zip(cpu).zip(&e.t) {
                direct_max = direct_max.max((f64::from(*gpu) - f64::from(*cpu)).abs() / (2.0 * t));
            }
        }
        failures += gpu.failures + cpu.failures + usize::from(direct_max > 1.0);
        if reports.is_empty() {
            let mut bad = dispatch.active_bytes.clone();
            bad[..4].copy_from_slice(&((expected[0].xyz[0] + 1.0) as f32).to_le_bytes());
            assert_eq!(
                measure(
                    &f.name,
                    &codec::decode_output(&bad, f.positions.len(), 16).unwrap(),
                    &expected
                )?
                .failures,
                1
            );
            bad[..4].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(codec::decode_output(&bad, f.positions.len(), 16).is_err());
            let mut bad = dispatch.active_bytes.clone();
            bad[12..16].copy_from_slice(&(-0.0f32).to_le_bytes());
            assert!(codec::decode_output(&bad, f.positions.len(), 16).is_err());
            assert!(codec::decode_output(&dispatch.active_bytes, f.positions.len(), 32).is_err());
            assert!(
                codec::decode_output(
                    &dispatch.active_bytes[..dispatch.active_bytes.len() - 1],
                    f.positions.len(),
                    16
                )
                .is_err()
            );
            for offset in [
                0,
                dispatch.guarded_output_bytes.len() - 1,
                dispatch.prefix_guard_bytes + f.positions.len() * 16,
            ] {
                let mut bad = dispatch.guarded_output_bytes.clone();
                bad[offset] ^= 1;
                assert!(
                    vulkan::check_output_guards(
                        &bad,
                        dispatch.prefix_guard_bytes,
                        f.positions.len()
                    )
                    .is_err()
                );
            }
            faults = true;
        }
        let repeat = probe.dispatch(&pack.header, &pack.palette, &pack.vertices)?;
        let identical = dispatch.output_capacity_bytes == repeat.output_capacity_bytes
            && dispatch.guarded_output_bytes == repeat.guarded_output_bytes;
        assert!(
            identical
                && dispatch.guards_ok
                && repeat.guards_ok
                && dispatch.input_unchanged
                && repeat.input_unchanged,
            "GPU012 repeat/guard/input failure"
        );
        traces.push(json!({"fixture":f.name,"active_words":dispatch.active_bytes.as_chunks::<4>().0.iter().map(|v|format!("{:08x}",u32::from_le_bytes(*v))).collect::<Vec<_>>(),
            "engine_xyz_words":f.engine_positions.iter().flat_map(|p|p.iter()).map(|v|format!("{:08x}",v.to_bits())).collect::<Vec<_>>(),
            "full_capacity_sha256":sha256(&dispatch.output_capacity_bytes),"guarded_output_sha256":sha256(&dispatch.guarded_output_bytes)}));
        reports.push(json!({"fixture":f.name,"vertices":f.positions.len(),"palette_entries":f.palette.len(),"gpu":gpu,"engine_cpu":cpu,
            "direct_gpu_engine_max_fraction_of_2T":direct_max,"repeat_bit_identical":identical,"guards_ok":dispatch.guards_ok,"input_unchanged":dispatch.input_unchanged,
            "untouched_tail_bytes":dispatch.untouched_tail_bytes,"budgets":dispatch.budgets,"repeat_budgets":repeat.budgets,
            "prefix_guard_bytes":dispatch.prefix_guard_bytes,"suffix_guard_bytes":dispatch.suffix_guard_bytes,
            "upload_sha256":{"header":sha256(&pack.header),"palette":sha256(&pack.palette),"vertices":sha256(&pack.vertices)}}));
    }
    let device = probe.finish()?;
    let actual = json!({"task":"GPU-012","head":std::env::var("GPU012_HEAD_SHA").ok(),"sources":sources(),"fixtures":traces});
    let receipt = json!({"task":"GPU-012","base":BASE,"head":std::env::var("GPU012_HEAD_SHA").ok(),"sources":sources(),"device":device,
        "planned_full_capacity_readback_bytes_including_repeats":readback_bytes,"fixtures":reports,"math_failures":failures,"fault_injections_verified":faults,
        "criterion":"frozen T=2e-6+gamma64*S, u=2^-24, gamma64=64*u/(1-64*u); engine sameT; direct<=2T","original_pose_or_performance_proof":false});
    save("GPU012_ACTUAL_PATH", &actual)?;
    save("GPU012_RECEIPT_PATH", &receipt)?;
    println!("GPU012_ACTUAL_JSON={}", serde_json::to_string(&actual)?);
    println!("GPU012_SKIN_JSON={}", serde_json::to_string(&receipt)?);
    assert_eq!(
        failures, 0,
        "GPU012 wrong math; finite valid wire decoded (see receipt)"
    );
    Ok(())
}

#[test]
#[ignore = "requires compute/Khronos+syncvalidation; tools/dev.ps1 -Agent3 -Gpu"]
fn skin_positions_match_frozen_independent_reference() {
    run().expect("GPU012 unavailable capability/validation is NOT a passing skip");
}

#[test]
fn gpu012_cpu_snapshot_and_engine_crosscheck() {
    let fixtures = fixtures::fixtures().unwrap();
    let snapshot = oracle::snapshot(&fixtures).unwrap();
    if let Some(path) = std::env::var_os("GPU012_FREEZE_PATH") {
        let path = PathBuf::from(path);
        assert!(path.starts_with(r"D:\UnturnedRust\agents\agent-3\outputs"));
        fs::write(path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        for f in &fixtures {
            let expected = f
                .positions
                .iter()
                .zip(&f.indices)
                .zip(&f.weights)
                .map(|((&p, &i), &w)| oracle::evaluate(&f.palette, p, i.map(u32::from), w).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(
                measure(&f.name, &f.engine_positions, &expected)
                    .unwrap()
                    .failures,
                0
            );
        }
    } else {
        let frozen = frozen_expected(&fixtures).unwrap();
        let packs = fixtures
            .iter()
            .map(pack_fixture)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        verify_upload_words(&packs).unwrap();
        assert_eq!(execution_budget(&packs).unwrap(), 327680);
        for (f, e) in fixtures.iter().zip(frozen) {
            assert_eq!(
                measure(&f.name, &f.engine_positions, &e).unwrap().failures,
                0
            );
        }
    }
    println!(
        "GPU012_CPU_SUMMARY={}",
        json!({"fixtures":fixtures.len(),"vertices":fixtures.iter().map(|f|f.positions.len()).collect::<Vec<_>>(),"discrimination":snapshot["discrimination"],"domain":snapshot["domain"]})
    );
}
