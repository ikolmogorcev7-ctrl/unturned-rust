//! Fresh source import -> immutable, source-space rig descriptor (B1/B2B1).
//! No user-supplied JSON/status/fingerprint can stand in for the sealed layout
//! proof and live source-reader/pin gates. Does not authorize original skinning.
use super::{ObjectIdentity, SourceBinding, SourceNode, SourceRig};
use crate::bundle::{
    character::{
        CharacterIdentity,
        geometry::{CharacterGeometryImport, audit_original_character_geometry},
        raw_mesh::LayoutEvidence,
        root_bone::{
            CharacterBindingsAudit, audit_original_character_bindings,
            joins::{self, RootBoneJoinInput, RootBoneJoinStatus, TransformResolution},
        },
        skin::{BindPose, BindPoseStorage},
    },
    rig_matrix_layout::{self, BindMatrixLayoutProof},
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path};

type Result<T> = std::result::Result<T, String>;
const MAX_NODES: usize = 256;
const MAX_BINDINGS: usize = 2;
const MAX_PALETTE: usize = 256;

/// Reads only the explicit installation. Proof scratch is released before the
/// character import opens its reference bundle. All old reports remain intact.
pub fn read_original(root: &Path, scratch: &Path) -> Result<(SourceRig, CharacterBindingsAudit)> {
    let proof = rig_matrix_layout::read_original_layout(root, scratch)?;
    let report = audit_original_character_bindings(root, scratch)?;
    let source = project(&report, &proof)?;
    Ok((source, report))
}

/// Fresh paired source evidence, kept together for an offline bridge/exporter.
/// This is not a cache payload, an evaluated pose or an original renderer frame.
/// Only the live reader below constructs a pair; neither member is mutable here.
pub struct CharacterSourcePair {
    rig: SourceRig,
    geometry: CharacterGeometryImport,
}
impl CharacterSourcePair {
    pub fn rig(&self) -> &SourceRig {
        &self.rig
    }

    pub fn geometry(&self) -> &CharacterGeometryImport {
        &self.geometry
    }
}

/// Admit the rig from the SAME live C010 snapshot retained by the C012 geometry
/// import. No second character import, JSON reconstruction or caller-minted proof.
/// Layout-proof scratch is released before the geometry import opens its reference.
pub fn read_original_with_geometry(root: &Path, scratch: &Path) -> Result<CharacterSourcePair> {
    let proof = rig_matrix_layout::read_original_layout(root, scratch)?;
    let geometry =
        audit_original_character_geometry(root, scratch).map_err(|error| error.to_string())?;
    let rig = project(geometry.legacy().legacy(), &proof)?;
    Ok(CharacterSourcePair { rig, geometry })
}

fn digest(text: &str) -> Result<[u8; 32]> {
    if text.len() != 64
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Expected canonical bounded SHA256".into());
    }
    let mut bytes = [0; 32];
    for (out, pair) in bytes.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
        let hex = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
        *out = hex(pair[0]) * 16 + hex(pair[1]);
    }
    Ok(bytes)
}

fn identity(value: &CharacterIdentity, expected: i32) -> Result<ObjectIdentity> {
    if value.serialized_file.is_empty()
        || value.serialized_file.len() > 1024
        || value.path_id.len() > 20
        || value.class_id != expected
        || value.object_bytes == 0
        || value.object_bytes > 4 * 1024 * 1024
    {
        return Err("Rig object identity/class/size invalid".into());
    }
    let path_id = value
        .path_id
        .parse::<i64>()
        .map_err(|_| "Invalid rig pathID")?;
    if path_id == 0 || path_id.to_string() != value.path_id {
        return Err("Noncanonical rig pathID".into());
    }
    Ok(ObjectIdentity {
        serialized_file: value.serialized_file.clone(),
        path_id,
        class_id: expected,
        object_bytes: value.object_bytes,
        object_sha256: digest(&value.object_sha256)?,
    })
}

fn matching_layout(layout: &LayoutEvidence) -> bool {
    layout.unity_version == "2022.3.62f3"
        && layout.serialized_version == 22
        && layout.endianness == 0
        && layout.target_platform == 19
        && layout.class_id == 43
        && layout.old_type_hash_hex == "c18fd529f71dbfc0f9b3cdbfb98ea7cd"
        && !layout.is_stripped_type
        && layout.script_type_index == -1
        && layout.object_byte_start.is_multiple_of(4)
}

fn exact_f32(value: f64) -> Result<f32> {
    let narrowed = value as f32;
    if !value.is_finite()
        || !narrowed.is_finite()
        || f64::from(narrowed).to_bits() != value.to_bits()
    {
        return Err("Source bind value is not lossless finite f32".into());
    }
    Ok(narrowed)
}

fn authored_bind_rows(bind: &BindPose) -> Result<[f32; 16]> {
    if bind.storage != BindPoseStorage::CoreFlatSerializedOrder
        || bind.source_width_mask != 1
        || !bind.nonsingular
    {
        return Err("Unsupported bind storage/width/singularity evidence".into());
    }
    let mut rows = [0.0; 16];
    for (dst, &v) in rows.iter_mut().zip(&bind.values) {
        *dst = exact_f32(v)?;
    }
    validate_affine(rows)?;
    Ok(rows)
}

fn unit_rotation(rotation: &[f32; 4]) -> Result<()> {
    let norm: f64 = rotation.iter().map(|&v| f64::from(v).powi(2)).sum();
    if !norm.is_finite() || (norm - 1.0).abs() > 1e-4 {
        return Err("Source rig quaternion is nonunit".into());
    }
    Ok(())
}

/// Projection is private: its provenance is the live immutable source adapter,
/// not public mutable report fields. Tests may supply author-created fixtures.
fn project(report: &CharacterBindingsAudit, proof: &BindMatrixLayoutProof) -> Result<SourceRig> {
    let character = &report.original.character;
    if report.schema != 1
        || report.original.schema != 1
        || character.schema != 1
        || report.root_bones.schema != 1
        || character.nodes.is_empty()
        || character.nodes.len() > MAX_NODES
        || character.skins.is_empty()
        || character.skins.len() > MAX_BINDINGS
        || report.root_bones.bindings.len() != character.skins.len()
        || report.original.mesh_preflights.len() != character.skins.len()
        || !character.sources_verified_unchanged
    {
        return Err("Rig source schema, count or unchanged-source admission failed".into());
    }
    let graph = joins::graph_fingerprint(&character.nodes).map_err(|e| e.to_string())?;
    if graph != report.root_bones.graph_fingerprint {
        return Err("Rig source graph generation changed".into());
    }
    let layout = report
        .root_bones
        .layout
        .as_ref()
        .ok_or("Missing rootBone layout proof")?;
    if !layout.sources_verified_unchanged
        || layout.source.path != proof.source().path
        || layout.source.bytes != proof.source().bytes
        || layout.source.sha256 != proof.source().sha256
    {
        return Err("Source layout references belong to different source bytes".into());
    }
    // Validate all associations and sizes BEFORE retaining a second rig graph.
    let mut renderers = BTreeSet::new();
    let mut meshes = BTreeSet::new();
    for skin in &character.skins {
        if !renderers.insert((&skin.renderer.serialized_file, &skin.renderer.path_id))
            || !meshes.insert((&skin.mesh.serialized_file, &skin.mesh.path_id))
            || skin.bone_palette.is_empty()
            || skin.bone_palette.len() > MAX_PALETTE
        {
            return Err("Duplicate rig identity or palette budget".into());
        }
        identity(&skin.renderer, 137)?;
        identity(&skin.mesh, 43)?;
        let pre = report
            .original
            .mesh_preflights
            .iter()
            .filter(|p| p.preflight.object == skin.mesh)
            .collect::<Vec<_>>();
        let [pre] = pre.as_slice() else {
            return Err("Missing/duplicate exact Mesh preflight".into());
        };
        if !pre.exact_pin_guard_retained
            || pre.decoder_calls != 1
            || !matching_layout(&pre.preflight.raw.layout)
            || pre.preflight.raw.object_bytes != skin.mesh.object_bytes
            || pre.preflight.raw.consumed_bytes != skin.mesh.object_bytes
            || pre.preflight.raw.bind_pose_count != skin.bone_palette.len() as u64
        {
            return Err("Mesh pins/layout/full consumption or bind count unverified".into());
        }
        let records = report
            .root_bones
            .bindings
            .iter()
            .filter(|b| b.renderer == skin.renderer)
            .collect::<Vec<_>>();
        let [record] = records.as_slice() else {
            return Err("Missing/duplicate exact renderer rootBone".into());
        };
        let join = &record.join;
        let raw = record.raw.as_ref().ok_or("Missing source renderer tail")?;
        let owner = &character
            .nodes
            .get(skin.node)
            .ok_or("Renderer node out of graph")?
            .game_object;
        if join.status != RootBoneJoinStatus::Resolved
            || join.graph_fingerprint != graph
            || join.renderer.as_ref() != Some(&skin.renderer)
            || join.renderer_node != Some(skin.node)
            || join.renderer_owner.as_ref() != Some(owner)
            || join.palette_nodes != skin.bone_palette
            || join.root_bone_node.is_none()
            || raw.root_bone.path_id == 0
            || raw.layout_fingerprint != layout.fingerprint
        {
            return Err("Renderer source identity, generation or palette join failed".into());
        }
        let validated = joins::validate_root_bone(
            &character.nodes,
            &graph,
            &skin.bone_palette,
            RootBoneJoinInput::Proven {
                renderer: &skin.renderer,
                renderer_node: skin.node,
                renderer_owner: owner,
                raw_file_id: raw.root_bone.file_id,
                raw_path_id: raw.root_bone.path_id,
                resolution: TransformResolution::Resolved {
                    transform: join.target.as_ref().ok_or("Missing root target")?,
                    owner: join
                        .target_owner
                        .as_ref()
                        .ok_or("Missing root target owner")?,
                    parent: join.target_parent.as_ref(),
                    ordered_children: &join.target_children,
                    graph_fingerprint: &graph,
                },
            },
        )
        .map_err(|e| e.to_string())?;
        if validated.status != RootBoneJoinStatus::Resolved
            || validated.root_bone_node != join.root_bone_node
        {
            return Err("RootBone reciprocal full-identity join failed".into());
        }
        let evidence = skin
            .evidence
            .as_ref()
            .ok_or("Missing authored bind matrices")?;
        if evidence.bind_poses.len() != skin.bone_palette.len()
            || evidence.bind_pose_count != Some(skin.bone_palette.len())
        {
            return Err("Ordered bind/palette count mismatch".into());
        }
        for bind in &evidence.bind_poses {
            authored_bind_rows(bind)?;
        }
    }
    let mut nodes = Vec::new();
    nodes
        .try_reserve_exact(character.nodes.len())
        .map_err(|_| "Rig node allocation")?;
    for node in &character.nodes {
        // The native API requires a unit quaternion; source hierarchy alone only
        // proves nonzero. Reject here rather than normalize authored data.
        unit_rotation(&node.local_rotation_xyzw)?;
        nodes.push(SourceNode {
            transform: identity(&node.transform, 4)?,
            owner: identity(&node.game_object, 1)?,
            parent: node.parent,
            translation: node.local_position,
            rotation_xyzw: node.local_rotation_xyzw,
            scale: node.local_scale,
        });
    }
    let mut bindings = Vec::new();
    bindings
        .try_reserve_exact(character.skins.len())
        .map_err(|_| "Rig binding allocation")?;
    // Keep source renderer order, and its palette order, irrespective of the
    // order in which companion/preflight records happened to be collected.
    for skin in &character.skins {
        let record = report
            .root_bones
            .bindings
            .iter()
            .find(|b| b.renderer == skin.renderer)
            .ok_or("Missing validated renderer")?;
        let mut rows = Vec::new();
        rows.try_reserve_exact(skin.bone_palette.len())
            .map_err(|_| "Rig bind allocation")?;
        for bind in &skin
            .evidence
            .as_ref()
            .ok_or("Missing validated binds")?
            .bind_poses
        {
            rows.push(authored_bind_rows(bind)?);
        }
        bindings.push(SourceBinding {
            renderer: identity(&skin.renderer, 137)?,
            mesh: identity(&skin.mesh, 43)?,
            renderer_node: skin.node,
            root_bone_node: record
                .join
                .root_bone_node
                .ok_or("Missing validated rootBone")?,
            palette_nodes: skin.bone_palette.clone(),
            bind_rows: rows,
        });
    }
    let graph_generation = digest(&graph)?;
    let content_generation = generation(
        &graph_generation,
        &nodes,
        &bindings,
        proof,
        &character.sources,
    )?;
    Ok(SourceRig {
        graph_generation,
        content_generation,
        nodes,
        bindings,
    })
}

fn validate_affine(rows: [f32; 16]) -> Result<()> {
    if rows[12] != 0.0 || rows[13] != 0.0 || rows[14] != 0.0 || rows[15] != 1.0 {
        return Err("Source bind matrix is not exactly affine".into());
    }
    let m = glam::Mat4::from_cols_array(&rows).transpose();
    let determinant = m.determinant();
    if determinant == 0.0
        || !determinant.is_finite()
        || !glam::Affine3A::from_mat4(m).inverse().is_finite()
    {
        return Err("Native f32 bind matrix is singular or inverse nonfinite".into());
    }
    Ok(())
}

fn frame(hash: &mut Sha256, bytes: &[u8]) -> Result<()> {
    if bytes.len() > 1024 {
        return Err("Rig generation string budget".into());
    }
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
    Ok(())
}
fn hash_identity(hash: &mut Sha256, id: &ObjectIdentity) -> Result<()> {
    frame(hash, id.serialized_file.as_bytes())?;
    hash.update(id.path_id.to_le_bytes());
    hash.update(id.class_id.to_le_bytes());
    hash.update(id.object_bytes.to_le_bytes());
    hash.update(id.object_sha256);
    Ok(())
}
fn generation(
    graph: &[u8; 32],
    nodes: &[SourceNode],
    bindings: &[SourceBinding],
    proof: &BindMatrixLayoutProof,
    sources: &[crate::cache::SourceFile],
) -> Result<[u8; 32]> {
    if sources.len() > 16 {
        return Err("Rig source manifest cap".into());
    }
    let mut h = Sha256::new();
    h.update(b"unturned-rig-source-v1\0UnityRawTRS-rowmajor-f32\0serialized-defaults-not-bind\0");
    h.update(graph);
    frame(&mut h, proof.fingerprint().as_bytes())?;
    h.update(digest(&proof.source().sha256)?);
    h.update((sources.len() as u64).to_le_bytes());
    for source in sources {
        frame(&mut h, source.path.as_bytes())?;
        h.update(source.bytes.to_le_bytes());
        h.update(digest(&source.sha256)?);
    }
    h.update((nodes.len() as u64).to_le_bytes());
    for n in nodes {
        hash_identity(&mut h, &n.transform)?;
        hash_identity(&mut h, &n.owner)?;
        h.update((n.parent.map_or(u64::MAX, |p| p as u64)).to_le_bytes());
        for &v in n.translation.iter().chain(&n.rotation_xyzw).chain(&n.scale) {
            h.update(v.to_bits().to_le_bytes());
        }
    }
    h.update((bindings.len() as u64).to_le_bytes());
    for b in bindings {
        hash_identity(&mut h, &b.renderer)?;
        hash_identity(&mut h, &b.mesh)?;
        h.update((b.renderer_node as u64).to_le_bytes());
        h.update((b.root_bone_node as u64).to_le_bytes());
        h.update((b.palette_nodes.len() as u64).to_le_bytes());
        for &p in &b.palette_nodes {
            h.update((p as u64).to_le_bytes());
        }
        for rows in &b.bind_rows {
            for v in rows {
                h.update(v.to_bits().to_le_bytes());
            }
        }
    }
    Ok(h.finalize().into())
}

#[cfg(test)]
mod original_tests;
#[cfg(test)]
mod tests;
