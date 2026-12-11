//! GPU-013 test-only accepted skin compute -> same-buffer indexed graphics.
//! No ordinary client/scene code calls this calibration path.
#[path = "skin_draw_gpu/codec.rs"]
mod codec;
#[path = "skin_draw_gpu/fixtures.rs"]
mod fixtures;
#[path = "skin_draw_gpu/oracle.rs"]
mod oracle;
#[path = "skin_draw_gpu/readback.rs"]
mod readback;
#[path = "skin_draw_gpu/vulkan.rs"]
mod vulkan;

use super::skin_probe_gpu as accepted;
use native_assets::source::sha256;
use serde_json::{Value, json};
use std::{error::Error, fs, path::PathBuf};

const BASE: &str = "5d737d4d5c8b2235036d9b1ad5caf7e64eef1fa3ae89ad8a5e8d2363fd1f7a25";
const FROZEN: &str = include_str!("../../../../docs/agents/agent-3/gpu013/fixtures.json");

fn prepared() -> Result<Vec<oracle::PreparedScene>, String> {
    let scenes = fixtures::scenes()?;
    let live = oracle::prepare(&scenes)?;
    let frozen: Value = serde_json::from_str(FROZEN).map_err(|e| e.to_string())?;
    oracle::decode_frozen(live, &frozen)
}

fn canonical(source: &str) -> String {
    sha256(source.replace("\r\n", "\n").as_bytes())
}
fn sources() -> Value {
    json!({
        "accepted_gpu012":accepted::draw_sources(),
        "draw_codec_sha256":canonical(include_str!("skin_draw_gpu/codec.rs")),
        "draw_fixtures_source_sha256":canonical(include_str!("skin_draw_gpu/fixtures.rs")),
        "draw_oracle_sha256":canonical(include_str!("skin_draw_gpu/oracle.rs")),
        "draw_readback_sha256":canonical(include_str!("skin_draw_gpu/readback.rs")),
        "draw_host_sha256":canonical(include_str!("skin_draw_gpu/vulkan.rs")),
        "frozen_sha256":canonical(FROZEN),
        "graphics_wgsl_sha256":canonical(include_str!("skin_draw.wgsl")),
        "vertex_spirv_sha256":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/skin_draw_vs_main.spv"))),
        "fragment_spirv_sha256":sha256(include_bytes!(concat!(env!("OUT_DIR"),"/skin_draw_fs_main.spv"))),
        "compiler":"Naga27.0.3 Options::default, core f32/u32, PUSH_CONSTANT only for graphics mode; one backend clip Y flip"
    })
}

fn write_optional(variable: &str, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    if let Some(path) = std::env::var_os(variable) {
        fs::write(PathBuf::from(path), bytes)?;
    }
    Ok(())
}

fn raw_payload(scene: usize, pose: usize, kind: &str, bytes: &[u8]) -> Value {
    // Bounded lines survive CI log transport. These are ACTUAL words, never
    // expected values. Repeats are represented by their complete identity check.
    let hash = sha256(bytes);
    let chunks = bytes.len().div_ceil(4096);
    for (sequence, chunk) in bytes.chunks(4096).enumerate() {
        let hex: String = chunk.iter().map(|b| format!("{b:02x}")).collect();
        println!(
            "GPU013_RAW_CHUNK={}",
            json!({"scene":scene,"pose":pose,"kind":kind,"sequence":sequence,"chunks":chunks,"bytes":bytes.len(),"sha256":hash,"hex":hex})
        );
    }
    json!({"kind":kind,"bytes":bytes.len(),"sha256":hash})
}

fn direct_check(
    gpu: &[[f32; 3]],
    cpu: &[[f32; 3]],
    expected: &[accepted::DrawSkinExpected],
) -> Result<Value, String> {
    if gpu.len() != cpu.len() || gpu.len() != expected.len() {
        return Err("direct position inventory".into());
    }
    let mut worst = 0.0f64;
    let mut max_abs = 0.0f64;
    let mut differences = 0;
    for ((gpu, cpu), &(_, _, t)) in gpu.iter().zip(cpu).zip(expected) {
        for coordinate in 0..3 {
            let error = (f64::from(gpu[coordinate]) - f64::from(cpu[coordinate])).abs();
            let fraction = error / (2.0 * t[coordinate]);
            if !fraction.is_finite() || fraction > 1.0 {
                return Err("numeric: direct GPU-engine2T".into());
            }
            worst = worst.max(fraction);
            max_abs = max_abs.max(error);
            differences += usize::from(gpu[coordinate].to_bits() != cpu[coordinate].to_bits());
        }
    }
    Ok(
        json!({"coordinates":gpu.len()*3,"max_absolute_error":max_abs,"max_fraction_of_2T":worst,"differing_words":differences}),
    )
}

fn recorded_host_faults(
    frame: &vulkan::Frame,
    pose: &oracle::PreparedPose,
    count: usize,
) -> Result<Value, String> {
    let active = &frame.positions_active;
    let mut faults = 0;
    for (offset, word) in [(0, f32::NAN.to_bits()), (12, (-0.0f32).to_bits())] {
        let mut bad = active.clone();
        bad[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        if accepted::draw_decode_output(&bad, count, 16).is_ok() {
            return Err("fault: malformed position accepted".into());
        }
        faults += 1;
    }
    for trailing in [false, true] {
        let mut bad = active.clone();
        if trailing {
            bad.push(0);
        } else {
            bad.pop();
        }
        if accepted::draw_decode_output(&bad, count, 16).is_ok() {
            return Err("fault: position length accepted".into());
        }
        faults += 1;
    }
    if accepted::draw_decode_output(active, count, 12).is_ok() {
        return Err("fault: wrong position stride accepted".into());
    }
    faults += 1;
    let mut bad = active.clone();
    bad[..4].copy_from_slice(&123.0f32.to_le_bytes());
    let decoded = accepted::draw_decode_output(&bad, count, 16)?;
    if accepted::draw_measure("recorded finite fault", &decoded, &pose.skin)?["failures"] == 0 {
        return Err("fault: finite wrong position accepted".into());
    }
    faults += 1;
    let prefix = frame
        .positions_guarded
        .len()
        .checked_sub(16384 + 64)
        .ok_or("guard inventory")?;
    for offset in [0, frame.positions_guarded.len() - 1, prefix + count * 16] {
        if offset >= prefix + 16384 && offset != frame.positions_guarded.len() - 1 {
            continue;
        }
        let mut bad = frame.positions_guarded.clone();
        bad[offset] ^= 1;
        if vulkan::check_output_guards(&bad, prefix, count).is_ok() {
            return Err("fault: position prefix/suffix/tail accepted".into());
        }
        faults += 1;
    }
    for offset in [
        0,
        frame.staging_guarded_bytes.len() - 1,
        vulkan::PASS_STRIDE,
        vulkan::PASS_STRIDE * 2,
    ] {
        let mut bad = frame.staging_guarded_bytes.clone();
        bad[offset] ^= 1;
        if vulkan::check_image_guards(&bad).is_ok() {
            return Err("fault: staging guard accepted".into());
        }
        faults += 1;
    }
    for (input, &payload_offset) in frame
        .input_guarded_bytes
        .iter()
        .zip(&frame.input_payload_offsets)
    {
        for offset in [0, payload_offset, input.len() - 1] {
            let mut bad = input.clone();
            bad[offset] ^= 1;
            if vulkan::check_input_bytes(&bad, input).is_ok() {
                return Err("fault: changed input/guard accepted".into());
            }
            faults += 1;
        }
    }
    let p = pose.samples[0].pixel;
    for (mode, channel) in [(0, 0), (1, 0), (1, 2), (2, 0)] {
        let mut bad = frame.images.clone();
        let offset = ((p[1] * 64 + p[0]) * 4 + channel) * 4;
        bad[mode][offset..offset + 4].copy_from_slice(&123.0f32.to_le_bytes());
        if !readback::require_pass(&readback::check(&bad, pose)?)
            .unwrap_err()
            .starts_with("numeric:")
        {
            return Err("fault: numerical image category".into());
        }
        faults += 1;
    }
    for (pixel, channel) in [(p, 3), (pose.clear_pixels[0], 0)] {
        let mut bad = frame.images.clone();
        let offset = ((pixel[1] * 64 + pixel[0]) * 4 + channel) * 4;
        bad[0][offset..offset + 4].copy_from_slice(&0.0f32.to_le_bytes());
        if !readback::require_pass(&readback::check(&bad, pose)?)
            .unwrap_err()
            .starts_with("coverage:")
        {
            return Err("fault: exact image category".into());
        }
        faults += 1;
    }
    for kind in 0..3 {
        let mut bad = frame.images.clone();
        match kind {
            0 => {
                bad[0].pop();
            }
            1 => bad[0].push(0),
            _ => bad[0][..4].copy_from_slice(&f32::INFINITY.to_le_bytes()),
        }
        if !readback::check(&bad, pose)
            .unwrap_err()
            .starts_with("transport:")
        {
            return Err("fault: image transport category".into());
        }
        faults += 1;
    }
    Ok(
        json!({"faults_rejected":faults,"source":"recorded HOST readback bytes only; no invalid GPU commands"}),
    )
}

fn run() -> Result<(), Box<dyn Error>> {
    let prepared = prepared()?;
    let draws: Vec<_> = prepared.iter().map(|p| p.draw.clone()).collect();
    let plan = codec::validate_plan(&draws)?;
    println!(
        "GPU013_SOURCE_MANIFEST={}",
        json!({"task":"GPU-013","base":BASE,
        "head":std::env::var("GPU013_HEAD_SHA").ok(),"sources":sources(),"plan":plan})
    );
    let probe = vulkan::DrawProbe::new()?;
    let mut reports = Vec::new();
    let mut actuals = Vec::new();
    let mut comparisons = Vec::new();
    let mut fault_report = Value::Null;
    for (scene_index, scene) in prepared.iter().enumerate() {
        let rendered = probe.render_scene(&scene.draw)?;
        if rendered.frames.len() != 4 {
            return Err("inventory: expected A/B/A/B frames".into());
        }
        // Retain actual bytes BEFORE numerical/fault comparisons can fail. A
        // failed calibration remains evidence; it never becomes a new expected.
        let retained = if rendered.repeat_bit_identical == [true, true] {
            2
        } else {
            4
        };
        for (frame_index, frame) in rendered.frames.iter().take(retained).enumerate() {
            let pose_index = frame_index % 2;
            let engine = &scene.scene.poses[pose_index].engine_positions;
            let mut payloads = vec![raw_payload(
                scene_index,
                frame_index,
                "positions_capacity",
                &frame.positions_capacity,
            )];
            for (mode, bytes) in frame.images.iter().enumerate() {
                payloads.push(raw_payload(
                    scene_index,
                    frame_index,
                    &format!("image{mode}"),
                    bytes,
                ));
            }
            if let Some(dir) = std::env::var_os("GPU013_RAW_DIR") {
                let mut raw = frame.positions_capacity.clone();
                for image in &frame.images {
                    raw.extend_from_slice(image);
                }
                fs::write(
                    PathBuf::from(dir).join(format!(
                        "scene{scene_index}-pose{pose_index}-frame{frame_index}.bin"
                    )),
                    raw,
                )?;
            }
            let actual = json!({"scene":scene_index,"pose":pose_index,"frame":frame_index,"payloads":payloads,
                "engine_actual_xyz_words":engine.iter().flat_map(|p|p.iter()).map(|v|format!("{:08x}",v.to_bits())).collect::<Vec<_>>(),
                "engine_actual_is_expected":false});
            println!("GPU013_ACTUAL_MANIFEST={actual}");
            actuals.push(actual);
        }
        if rendered.repeat_bit_identical != [true, true] {
            return Err("repeat: host complete inventory".into());
        }
        if scene_index == 0 {
            fault_report = recorded_host_faults(
                &rendered.frames[0],
                &scene.poses[0],
                scene.scene.positions.len(),
            )?;
        }
        for (frame_index, frame) in rendered.frames.iter().enumerate() {
            let pose_index = frame_index % 2;
            let pose = &scene.poses[pose_index];
            let gpu = accepted::draw_decode_output(
                &frame.positions_active,
                scene.scene.positions.len(),
                16,
            )?;
            let gpu_math = accepted::draw_measure(&scene.scene.name, &gpu, &pose.skin)?;
            let engine = &scene.scene.poses[pose_index].engine_positions;
            let engine_math = accepted::draw_measure(&scene.scene.name, engine, &pose.skin)?;
            if gpu_math["failures"] != 0 || engine_math["failures"] != 0 {
                return Err("numeric: accepted GPU012 gate failed".into());
            }
            let direct = direct_check(&gpu, engine, &pose.skin)?;
            let raster = readback::check(&frame.images, pose)?;
            readback::require_pass(&raster)?;
            if !frame.guards_ok || !frame.input_unchanged {
                return Err("guard/input: recorded frame integrity".into());
            }
            if frame_index >= 2 {
                let first = &rendered.frames[pose_index];
                if frame.positions_capacity != first.positions_capacity
                    || frame.images != first.images
                    || frame.positions_guarded != first.positions_guarded
                {
                    return Err("repeat: same pose full positions/images/guards differ".into());
                }
            }
            let image_hashes: Vec<_> = frame.images.iter().map(|b| sha256(b)).collect();
            let position_hash = sha256(&frame.positions_capacity);
            reports.push(json!({"scene":scene.scene.name,"frame":frame_index,"pose":pose_index,
                "gpu012_gpu":gpu_math,"gpu012_engine":engine_math,"direct2T":direct,"raster":raster,
                "guards_ok":frame.guards_ok,"input_unchanged":frame.input_unchanged,
                "repeat_checked":frame_index>=2,"positions_capacity_sha256":position_hash,
                "positions_guarded_sha256":sha256(&frame.positions_guarded),"image_sha256":image_hashes,
                "host":frame.budgets,"resource_identity":frame.resource_identity,
                "staging_guarded_sha256":sha256(&frame.staging_guarded_bytes),
                "input_guarded_sha256":frame.input_guarded_bytes.iter().map(|b|sha256(b)).collect::<Vec<_>>(),
                "scene_allocations":rendered.budgets,"scene_resource_identity":rendered.resource_identity}));
            comparisons.push(json!({"scene":scene.scene.name,"frame":frame_index,"pose":pose_index,"rows":raster.rows}));
        }
    }
    let device = probe.finish()?; // Validation is checked through teardown.
    let receipt = json!({"task":"GPU-013","base":BASE,"head":std::env::var("GPU013_HEAD_SHA").ok(),
        "sources":sources(),"planned_raw_readback_bytes":plan,"device":device,"frames":reports,
        "actual_manifest":actuals,"recorded_host_faults":fault_report,"same_buffer":"compute descriptor3 and vertex binding0: same VkBuffer and payload offset, asserted in recording",
        "original_pose_or_performance_proof":false});
    write_optional(
        "GPU013_COMPARISONS_PATH",
        serde_json::to_string(&comparisons)?.as_bytes(),
    )?;
    write_optional(
        "GPU013_RECEIPT_PATH",
        serde_json::to_string(&receipt)?.as_bytes(),
    )?;
    println!("GPU013_DRAW_JSON={}", serde_json::to_string(&receipt)?);
    Ok(())
}

#[test]
fn cpu_reference_is_frozen_before_dispatch() {
    let scenes = fixtures::scenes().unwrap();
    let prepared = oracle::prepare(&scenes).unwrap();
    for scene in &prepared {
        for (pose, source) in scene.poses.iter().zip(&scene.scene.poses) {
            let report =
                accepted::draw_measure(&scene.scene.name, &source.engine_positions, &pose.skin)
                    .unwrap();
            assert_eq!(
                report["failures"], 0,
                "engine CPU must pass accepted GPU012 T before freeze"
            );
        }
    }
    if std::env::var_os("GPU013_FREEZE_PATH").is_some() {
        write_optional(
            "GPU013_FREEZE_PATH",
            serde_json::to_string(&oracle::snapshot(&prepared))
                .unwrap()
                .as_bytes(),
        )
        .unwrap();
    } else {
        let frozen: Value = serde_json::from_str(FROZEN).unwrap();
        oracle::decode_frozen(prepared, &frozen).unwrap();
    }
}

#[test]
#[ignore = "Vulkan GPU013 compute-to-indexed-draw calibration; requires -Gpu and Khronos/syncvalidation"]
fn skin_compute_buffer_is_consumed_by_indexed_draw() {
    run().unwrap();
}

#[test]
fn host_faults_separate_transport_math_and_coverage() {
    let prepared = prepared().unwrap();
    let pose = &prepared[0].poses[0];
    let valid = readback::synthetic_images(pose);
    readback::require_pass(&readback::check(&valid, pose).unwrap()).unwrap();
    for (mode, channel) in [(0, 0), (1, 0), (1, 2), (2, 0)] {
        let mut bad = valid.clone();
        let p = pose.samples[0].pixel;
        let offset = ((p[1] * 64 + p[0]) * 4 + channel) * 4;
        bad[mode][offset..offset + 4].copy_from_slice(&123.0f32.to_le_bytes());
        let report = readback::check(&bad, pose).unwrap();
        assert!(
            readback::require_pass(&report)
                .unwrap_err()
                .starts_with("numeric:")
        );
    }
    for append in [false, true] {
        let mut bad = valid.clone();
        if append {
            bad[0].push(0);
        } else {
            bad[0].pop();
        }
        assert!(
            readback::check(&bad, pose)
                .unwrap_err()
                .starts_with("transport:")
        );
    }
    let p = pose.samples[0].pixel;
    let offset = (p[1] * 64 + p[0]) * 16;
    let mut bad = valid.clone();
    bad[0][offset..offset + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(
        readback::check(&bad, pose)
            .unwrap_err()
            .starts_with("transport:")
    );
    for (pixel, channel) in [(p, 3), (pose.clear_pixels[0], 0)] {
        let mut bad = valid.clone();
        let offset = ((pixel[1] * 64 + pixel[0]) * 4 + channel) * 4;
        bad[0][offset..offset + 4].copy_from_slice(&0.0f32.to_le_bytes());
        assert!(
            readback::require_pass(&readback::check(&bad, pose).unwrap())
                .unwrap_err()
                .starts_with("coverage:")
        );
    }
}
