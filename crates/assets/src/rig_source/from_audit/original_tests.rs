//! Opt-in original evidence stays on D. Only metadata and digests are published.
use super::*;
use native_engine::rig::{Affine, Pose, Skeleton, SkinBinding, SkinPalette};
use std::{fs::File, io::Read, path::PathBuf, sync::Arc};

fn canonical(report: &CharacterBindingsAudit) -> Vec<u8> {
    let mut bytes = serde_json::to_vec_pretty(report).unwrap();
    bytes.push(b'\n');
    bytes
}
fn native_bindings(source: &SourceRig) -> Vec<Arc<SkinBinding>> {
    let parents: Vec<_> = source.nodes().iter().map(|n| n.parent).collect();
    let skeleton = Skeleton::new(&parents).unwrap();
    let locals: Vec<_> = source
        .nodes()
        .iter()
        .map(|n| {
            Affine::from_trs(n.translation, n.rotation_xyzw, n.scale)
                .unwrap()
                .reflect_z()
                .unwrap()
        })
        .collect();
    let mut pose = Pose::new(skeleton.clone()).unwrap();
    pose.evaluate(&locals, Affine::IDENTITY).unwrap();
    source
        .bindings()
        .iter()
        .map(|source_binding| {
            let binds: Vec<_> = source_binding
                .bind_rows
                .iter()
                .map(|&rows| Affine::from_rows(rows).unwrap().reflect_z().unwrap())
                .collect();
            let binding = SkinBinding::new(
                skeleton.clone(),
                source_binding.renderer_node,
                &source_binding.palette_nodes,
                &binds,
            )
            .unwrap();
            let mut palette = SkinPalette::new(binding.clone()).unwrap();
            assert!(
                palette.matrices().is_err(),
                "Source admission does not evaluate a palette"
            );
            // Explicit CALLER-SELECTED diagnostic frame. This is not a captured
            // Unity Renderer matrix and is not asserted to be its runtime frame.
            let caller_frame = pose.world(source_binding.renderer_node).unwrap();
            palette.update_with_renderer(&pose, caller_frame).unwrap();
            assert_eq!(
                palette.matrices().unwrap().len(),
                source_binding.palette_nodes.len()
            );
            binding
        })
        .collect()
}

#[test]
#[ignore = "Explicit original root/C010 baseline and isolated Agent1; source admission plus CPU diagnostic, not animation"]
fn original_source_rig_admission_preserves_c010_and_engine_contract() {
    assert_eq!(std::env::var("UNTURNED_AGENT_ID").as_deref(), Ok("1"));
    let root = PathBuf::from(
        std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("Explicit read-only original root"),
    );
    let scratch = PathBuf::from(std::env::var_os("TEMP").expect("Agent1 scratch on D"));
    let outputs =
        PathBuf::from(std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("Agent1 outputs on D"));
    let baseline = PathBuf::from(
        std::env::var_os("UNTURNED_C010_BASELINE_REPORT").expect("Explicit accepted C010 baseline"),
    );
    let prefix = std::env::var("UNTURNED_RIG_SOURCE_PREFIX").expect("Fresh result prefix");
    assert!(
        !prefix.is_empty()
            && prefix.len() <= 64
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    );
    let file = File::open(baseline).unwrap();
    assert!(file.metadata().unwrap().len() < 1024 * 1024);
    let mut accepted = Vec::new();
    file.take(1024 * 1024).read_to_end(&mut accepted).unwrap();
    assert!(accepted.len() < 1024 * 1024);
    let proof = rig_matrix_layout::read_original_layout(&root, &scratch).unwrap();
    let mut first_report = audit_original_character_bindings(&root, &scratch).unwrap();
    let first = project(&first_report, &proof).unwrap();
    assert!(
        canonical(&first_report) == accepted,
        "C010/C009/C008 canonical bytes differ; original payload omitted"
    );
    assert_eq!(first.nodes().len(), 30);
    assert_eq!(first.bindings().len(), 2);
    assert!(first.bindings().iter().all(|b| b.bind_rows.len() == 16));
    let admitted = *first.content_generation();
    // Companion order is not identity. Restoring it preserves canonical output.
    first_report.original.mesh_preflights.reverse();
    first_report.root_bones.bindings.reverse();
    assert_eq!(
        project(&first_report, &proof).unwrap().content_generation(),
        &admitted
    );
    first_report.original.mesh_preflights.reverse();
    first_report.root_bones.bindings.reverse();
    let generation = std::mem::replace(
        &mut first_report.root_bones.graph_fingerprint,
        "0".repeat(64),
    );
    assert!(project(&first_report, &proof).is_err());
    first_report.root_bones.graph_fingerprint = generation;
    let record = first_report.original.mesh_preflights.pop().unwrap();
    assert!(project(&first_report, &proof).is_err());
    first_report.original.mesh_preflights.push(record);
    first_report.root_bones.bindings[0]
        .join
        .palette_nodes
        .swap(0, 1);
    assert!(project(&first_report, &proof).is_err());
    first_report.root_bones.bindings[0]
        .join
        .palette_nodes
        .swap(0, 1);
    let old = std::mem::replace(
        &mut first_report.original.character.skins[0].mesh.object_sha256,
        "0".repeat(64),
    );
    assert!(project(&first_report, &proof).is_err());
    first_report.original.character.skins[0].mesh.object_sha256 = old;
    first_report.original.character.nodes[0].local_rotation_xyzw[3] = 2.0;
    assert!(project(&first_report, &proof).is_err());
    assert_eq!(
        first.content_generation(),
        &admitted,
        "Already admitted data is isolated from mutable audit"
    );
    drop(first_report);
    let (second, second_report) = read_original(&root, &scratch).unwrap();
    assert!(
        canonical(&second_report) == accepted,
        "Fresh public entrypoint C010 bytes differ; original payload omitted"
    );
    assert_eq!(first.content_generation(), second.content_generation());
    assert_eq!(first.graph_generation(), second.graph_generation());
    let a = native_bindings(&first);
    let b = native_bindings(&second);
    assert!(
        !Arc::ptr_eq(&a[0], &b[0]),
        "Same content does not reuse runtime binding identity"
    );
    let metadata = serde_json::json!({
        "task":"CHAR-RIG-001B1","proof":"source-bound raw Unity TRS and authored row-major f32 binds; CPU explicit-frame diagnostic only",
        "graph_generation":first.graph_generation().iter().map(|v|format!("{v:02x}")).collect::<String>(),
        "content_generation":first.content_generation().iter().map(|v|format!("{v:02x}")).collect::<String>(),
        "nodes":first.nodes().len(),"bindings":first.bindings().len(),"binds_each":16,
        "baseline_bytes":accepted.len(),"baseline_sha256":format!("{:x}",Sha256::digest(&accepted)),
        "fresh_imports":2,"metadata_only_layout_proof_before_numeric":true,
        "c010_c009_c008_unchanged":true,"admission_failures_verified":true,
        "engine_bridge":"Skeleton/Pose/SkinBinding/SkinPalette; from_trs/from_rows and one Z reflection",
        "renderer_frame":"CallerSelectedDiagnosticNodeFrame; not CapturedUnityRendererFrame",
        "pose":"SerializedDefaultsBeforeRuntime; not bind/idle/clip sample",
        "geometry":"No original PreparedSkin; source positions absent; decoded padded influences not admitted",
        "runtime_publication":false,"original_numeric_payloads_exported":false
    });
    crate::source_io::save_json_new(
        &metadata,
        &root,
        &outputs.join(format!("{prefix}.json")),
        64 * 1024,
    )
    .unwrap();
    eprintln!(
        "RIG001B1 original PASS:30nodes/2bindings/32authored binds,2fresh source imports/C010 bytes retained; explicit-frame CPU diagnostic only"
    );
}
