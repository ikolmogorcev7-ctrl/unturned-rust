//! GPU-010 standalone test-only numeric compute calibration, not scene rendering.
//! Source/license: docs/agents/agent-3/gpu009/SOURCE_MANIFEST.md and the preserved
//! docs/agents/agent-3/gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt (MIT, Unity 2016).

#[path = "brdf_probe_gpu/checks.rs"]
mod checks;
#[path = "brdf_probe_gpu/vulkan.rs"]
mod vulkan;

use super::{brdf_probe_contract as wire, brdf_reference::Input};
use serde::Serialize;
use serde_json::{Value, json};
use std::{error::Error, fs, path::PathBuf};

// Fixed before GPU execution. See gpu010/F32_CRITERION.md for quantization,
// source cancellation/rsqrt/FMA analysis. This is NOT GPU009's f64 tolerance.
const GPU_ABSOLUTE: f64 = 2e-5;
const GPU_RELATIVE: f64 = 3e-4;
const FIXTURES: &str = include_str!("../../../../docs/agents/agent-3/gpu009/fixtures.json");

#[derive(Clone, Debug)]
struct Case {
    id: String,
    input: Input,
    expected: Value,
}

fn cases() -> Vec<Case> {
    assert!(FIXTURES.len() <= 262144);
    let data: Value = serde_json::from_str(FIXTURES).expect("independent fixture JSON");
    assert_eq!(data["schema"], "gpu009-brdf1-independent-v1");
    let values = data["cases"].as_array().expect("cases");
    assert_eq!(values.len(), 28);
    values
        .iter()
        .map(|case| Case {
            id: case["id"].as_str().expect("case id").to_owned(),
            input: serde_json::from_value(case["input"].clone()).expect("typed input"),
            expected: case["expected"].clone(),
        })
        .collect()
}

fn expected_component(case: &Case, name: &str) -> f64 {
    let value = match name.split_once('.') {
        Some((field, lane)) => {
            let index = match lane {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => panic!("unknown root component lane"),
            };
            case.expected[field][index].as_f64()
        }
        None => case.expected[name].as_f64(),
    }
    .expect("finite independent numeric expected");
    assert!(value.is_finite());
    value
}

#[derive(Clone, Debug, Serialize)]
struct ComponentError {
    case: String,
    component: String,
    actual: f32,
    actual_bits: String,
    expected: f64,
    absolute_error: f64,
    allowed_error: f64,
    tolerance_fraction: f64,
}

#[derive(Debug, Serialize)]
struct MathReport {
    case_count: usize,
    component_count: usize,
    wrong_math_components: usize,
    worst_absolute: ComponentError,
    worst_fraction: ComponentError,
    components: Vec<ComponentError>,
}

#[derive(Debug)]
enum CheckError {
    MalformedWire(wire::ProbeError),
}

// Decode before math: reserved/nonfinite/trailing bytes are malformed wire,
// whereas a valid finite buffer can still contain entirely wrong arithmetic.
fn measure(
    header: wire::ProbeHeader,
    bytes: &[u8],
    cases: &[Case],
) -> Result<MathReport, CheckError> {
    let decoded = wire::decode_readback(header, bytes).map_err(CheckError::MalformedWire)?;
    assert_eq!(decoded.len(), cases.len());
    let mut components = Vec::with_capacity(cases.len() * wire::ACTIVE_COMPONENT_COUNT);
    for (case, output) in cases.iter().zip(decoded) {
        for component in output.components() {
            let expected = expected_component(case, component.name);
            let absolute_error = (f64::from(component.value) - expected).abs();
            let allowed_error = GPU_ABSOLUTE + GPU_RELATIVE * expected.abs();
            components.push(ComponentError {
                case: case.id.clone(),
                component: component.name.to_owned(),
                actual: component.value,
                actual_bits: format!("{:08x}", component.value.to_bits()),
                expected,
                absolute_error,
                allowed_error,
                tolerance_fraction: absolute_error / allowed_error,
            });
        }
    }
    let worst_absolute = components
        .iter()
        .max_by(|a, b| a.absolute_error.total_cmp(&b.absolute_error))
        .expect("nonempty batch")
        .clone();
    let worst_fraction = components
        .iter()
        .max_by(|a, b| a.tolerance_fraction.total_cmp(&b.tolerance_fraction))
        .expect("nonempty batch")
        .clone();
    Ok(MathReport {
        case_count: cases.len(),
        component_count: components.len(),
        wrong_math_components: components
            .iter()
            .filter(|c| c.tolerance_fraction > 1.0)
            .count(),
        worst_absolute,
        worst_fraction,
        components,
    })
}

fn run() -> Result<(), Box<dyn Error>> {
    let fixtures = cases();
    let probe = vulkan::ComputeProbe::new()?;
    let mut batches = Vec::new();
    let mut complete_28 = None;
    let mut failures = 0;
    let mut fault_injections_verified = false;
    for count in [1, 28, 64] {
        let selected: Vec<_> = (0..count)
            .map(|i| fixtures[i % fixtures.len()].clone())
            .collect();
        let inputs: Vec<_> = selected.iter().map(|case| case.input).collect();
        let packed = wire::pack_inputs(&inputs)?;
        let dispatch = probe.dispatch(&packed.header().to_bytes(), packed.bytes())?;
        assert!(dispatch.guards_ok);
        let report = measure(packed.header(), &dispatch.active_bytes, &selected)
            .unwrap_or_else(|error| panic!("GPU010 malformed GPU wire: {error:?}"));
        failures += report.wrong_math_components;
        if count == 28 {
            assert_eq!(report.component_count, 952);
            complete_28 = Some(dispatch.active_bytes.clone());
            if report.wrong_math_components == 0 {
                // Change a single finite active value, keeping valid wire. It
                // must fail math; no shader output is used as an expected value.
                let mut wrong_math = dispatch.active_bytes.clone();
                let wrong =
                    expected_component(&selected[0], "one_minus_reflectivity") as f32 + 0.01;
                wrong_math[16..20].copy_from_slice(&wrong.to_le_bytes());
                assert_eq!(
                    measure(packed.header(), &wrong_math, &selected)
                        .unwrap()
                        .wrong_math_components,
                    1
                );
                let mut bad_padding = dispatch.active_bytes.clone();
                bad_padding[12..16].copy_from_slice(&(-0.0_f32).to_le_bytes());
                assert!(matches!(
                    measure(packed.header(), &bad_padding, &selected),
                    Err(CheckError::MalformedWire(_))
                ));
                fault_injections_verified = true;
            }
        }
        // Full 952-component record retained for the independent positive pack.
        let components = if count == 28 {
            Some(&report.components)
        } else {
            None
        };
        batches.push(json!({
            "case_count": count, "component_count": report.component_count,
            "wrong_math_components": report.wrong_math_components,
            "guards_ok": dispatch.guards_ok,
            "input_unchanged": dispatch.input_unchanged,
            "untouched_tail_bytes": dispatch.untouched_tail_bytes,
            "prefix_guard_bytes": dispatch.prefix_guard_bytes,
            "suffix_guard_bytes": dispatch.suffix_guard_bytes,
            "worst_absolute": report.worst_absolute, "worst_fraction": report.worst_fraction,
            "components": components,
        }));
    }
    let packed = wire::pack_inputs(&fixtures.iter().map(|case| case.input).collect::<Vec<_>>())?;
    let repeated = probe.dispatch(&packed.header().to_bytes(), packed.bytes())?;
    let repeat_bit_identical = Some(&repeated.active_bytes) == complete_28.as_ref();
    assert!(
        repeat_bit_identical && repeated.guards_ok,
        "repeat dispatch changed values/guards"
    );
    let device = probe.finish()?; // Includes validation errors during teardown.
    let quantized: Vec<_> = packed.bytes().as_chunks::<{wire::INPUT_CASE_BYTES}>().0.iter()
        .zip(&fixtures).map(|(bytes, case)| json!({
            "case": case.id,
            "input_words_f32_bits": bytes.as_chunks::<4>().0.iter().map(|word| format!("{:08x}", u32::from_le_bytes(*word))).collect::<Vec<_>>()
        })).collect();
    let receipt = json!({
        "task": "GPU-010", "base": "40b5cb19de211301a79f7325bec31db36adb0a9fde892fa2242638f22c3df553",
        "implementation_head": std::env::var("GPU010_HEAD_SHA").ok(),
        "abi_version": wire::VERSION, "device": device,
        "criterion": {"absolute": GPU_ABSOLUTE, "relative": GPU_RELATIVE,
            "formula": "abs(GPU-independent_f64)<=absolute+relative*abs(independent_f64)",
            "reference": "GPU009 independent Decimal28 fixtures; not shader-derived"},
        "repeat_28_bit_identical": repeat_bit_identical, "batches": batches,
        "fault_injections_verified": fault_injections_verified,
        "source_brdf_sha256": "abed4236a788bf9a6e8ac05abf7206f32901e45f49059af2f4480a629b950054",
        "independent_fixture_sha256_utf8_lf": "b07a0babf2c81b6eae43a9f974da7aa454f270e76a6fb4c86cdaf042a801cb87",
        "quantized_inputs": quantized,
        "shader_spv_path": concat!(env!("OUT_DIR"), "/brdf_probe_cs_main.spv"),
        "original_runtime_or_golden_proof": false,
    });
    let serialized = serde_json::to_string(&receipt)?;
    if let Some(path) = std::env::var_os("GPU010_RECEIPT_PATH") {
        fs::write(PathBuf::from(path), &serialized)?;
    }
    println!("GPU010_BRDF_JSON={serialized}");
    assert_eq!(
        failures, 0,
        "GPU010 wrong-math failure; wire decoded but numerical criterion failed (see receipt)"
    );
    Ok(())
}

#[test]
#[ignore = "requires Vulkan compute + Khronos validation and synchronization validation; tools/dev.ps1 -Gpu"]
fn brdf1_compute_matches_independent_reference() {
    run().expect(
        "GPU010 unavailable capability/validation or dispatch failure is NOT a passing skip",
    );
}
