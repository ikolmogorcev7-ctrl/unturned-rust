//! Character presentation for live scenes and optional snapshot diagnostics.
mod artifact;
pub(crate) use artifact::capture_destination;
pub(crate) mod equipment;
mod image;
pub(crate) mod outfit;
mod surface;
#[cfg(test)]
mod surface_gpu_tests;
mod surface_input;
mod surface_light;
pub(crate) use surface_light::SurfaceLight;
mod window;
pub(crate) mod world;

use crate::character_cpu::CaptureMesh;
use crate::renderer::{CharacterMeshInput, CharacterPlan, Renderer};
use native_assets::rig_source::ObjectIdentity;
use serde_json::{Value, json};
use std::{error::Error, path::Path, sync::Arc};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const TINT: [f32; 4] = [0.75, 0.125, 0.25, 1.0];
const CLEAR: [f32; 4] = [0.36, 0.60, 0.79, 1.0];
const REQUESTED: [u32; 2] = [512, 384];
const MAX_EXTENT: [u32; 2] = [1024, 768];

fn hex(bytes: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(64);
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to a String is infallible");
    }
    text
}

fn identity(object: &ObjectIdentity) -> Value {
    json!({
        "serialized_file": object.serialized_file,
        "path_id": object.path_id.to_string(),
        "class_id": object.class_id,
        "object_bytes": object.object_bytes,
        "object_sha256": hex(&object.object_sha256)
    })
}

fn build_plan(mesh: &mut CaptureMesh, lit: bool) -> Result<(Arc<CharacterPlan>, usize)> {
    build_outfitted_plan(mesh, lit, None)
}
fn build_outfitted_plan(
    mesh: &mut CaptureMesh,
    lit: bool,
    outfit: Option<&mut outfit::Outfit>,
) -> Result<(Arc<CharacterPlan>, usize)> {
    let mut indices = mesh.take_indices();
    let (added, sizes) = outfit
        .map(|o| o.extend_indices(&mut indices))
        .transpose()?
        .unwrap_or_default();
    let index_count = indices.len();
    let vertices = mesh.positions()?.len() + added;
    let create = if lit {
        CharacterPlan::new_lit_surface
    } else {
        CharacterPlan::new
    };
    let mut plan = create(
        mesh.generation,
        &[CharacterMeshInput {
            vertex_count: vertices,
            indices: &indices,
            tint: TINT,
        }],
    )?;
    if lit {
        plan.set_normal_count(mesh.normals().len())?;
    }
    plan.set_held_ranges(&sizes)?;
    Ok((Arc::new(plan), index_count))
}

pub(crate) fn run(mut mesh: CaptureMesh, destination: &Path, validation: bool) -> Result<Value> {
    let (plan, index_count) = build_plan(&mut mesh, false)?;
    let vertices = mesh.positions()?.len();
    let frame_nodes = &mesh.frame_nodes[..mesh.skin_count];
    let output = artifact::StagedPng::new(destination)?;
    // The window and Renderer are both destroyed before teardown counters are read.
    let rendered = window::render(&mesh, plan, &output.staged, validation)?;
    let errors = Renderer::validation_errors();
    let warnings = Renderer::validation_warnings();
    let cleanup_losses = Renderer::character_cleanup_losses();
    if errors != 0 || warnings != 0 || cleanup_losses != 0 {
        return Err(format!(
            "Capture teardown: validation errors={errors}, warnings={warnings}, device losses={cleanup_losses}"
        )
        .into());
    }
    let image = image::inspect(&output.staged, rendered.extent)?;
    let report = json!({
        "schema": 1, "mode": "character_capture",
        "backend": "Vulkan", "device": rendered.device,
        "cache_generation": hex(&mesh.generation),
        "frame_nodes": frame_nodes, "skin_count": mesh.skin_count,
        "selected_skin_ordinal": mesh.skin_ordinal, "plan_mesh_slot": 0,
        "frame_node": frame_nodes[mesh.skin_ordinal], "renderer_node": mesh.renderer_node,
        "root_bone_node": mesh.root_bone_node,
        "renderer_identity": identity(&mesh.renderer_identity),
        "mesh_identity": identity(&mesh.mesh_identity),
        "frame_policy": "CallerSelectedDiagnosticNodeFrame",
        "pose_policy": "SerializedDefaultsBeforeRuntime",
        "local_instance_revision": mesh.revision()?,
        "vertices": vertices, "triangle_indices": index_count,
        "requested_extent": REQUESTED, "extent": rendered.extent,
        "eye": rendered.eye, "target": rendered.target, "tint": TINT, "clear": CLEAR,
        "draw_attempts": rendered.attempts, "character_stats": rendered.stats,
        "png": image,
        "validation_after_drop": {
            "enabled": validation, "errors": errors, "warnings": warnings,
            "character_cleanup_losses": cleanup_losses
        }
    });
    output.publish()?;
    Ok(report)
}
