//! Complete borrowed admission, before target payload allocation or copying.
use super::{
    payload,
    view::{LegacySkinView, MeshView, PairView},
};
use crate::{
    bundle::character::{
        CharacterIdentity,
        raw_mesh::{RawMeshEvidence, RawSubMesh},
        root_bone::{
            RendererRootBone,
            joins::{self, RootBoneJoinStatus},
        },
        skin::BindPoseStorage,
    },
    cache::{SourceFile, character::*},
    rig_source::{ObjectIdentity, SourceBinding},
};
use std::mem::size_of;

pub(super) struct Plan<'a> {
    pub sources: [Option<&'a SourceFile>; 16],
    pub source_count: usize,
    pub mesh_indices: [usize; 2],
}
pub(super) fn digest(text: &str) -> Result<[u8; 32]> {
    if text.len() != 64
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Noncanonical character source digest".into());
    }
    let mut result = [0; 32];
    for (out, pair) in result.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
        let hex = |b| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
        *out = hex(pair[0]) * 16 + hex(pair[1]);
    }
    Ok(result)
}
fn add(value: &mut usize, amount: usize) -> Result<()> {
    *value = value
        .checked_add(amount)
        .ok_or("Character export size overflow")?;
    Ok(())
}
fn array(value: &mut usize, count: usize, stride: usize) -> Result<()> {
    add(
        value,
        count
            .checked_mul(stride)
            .ok_or("Character export product overflow")?,
    )
}
fn bounded_string(text: &str) -> Result<()> {
    if text.is_empty() || text.len() > MAX_STRING {
        return Err("Character export string cap".into());
    }
    Ok(())
}
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text != "."
        && text != ".."
        && !text
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
}
fn source(value: &SourceFile) -> Result<()> {
    bounded_string(&value.path)?;
    if !value.path.split('/').all(plain) || !(1..=128 * 1024 * 1024).contains(&value.bytes) {
        return Err("Invalid live source declaration".into());
    }
    digest(&value.sha256)?;
    Ok(())
}
fn manifests<'a>(view: &PairView<'a>) -> Result<Plan<'a>> {
    if !(1..=16).contains(&view.sources.len()) {
        return Err("Live source count cap".into());
    }
    let mut result = Plan {
        sources: [None; 16],
        source_count: 0,
        mesh_indices: [0; 2],
    };
    let mut total = 0u64;
    for (i, entry) in view.sources.iter().enumerate() {
        source(entry)?;
        if view.sources[..i]
            .iter()
            .any(|other| other.path == entry.path)
        {
            return Err("Duplicate live source declaration".into());
        }
        result.sources[i] = Some(entry);
        result.source_count += 1;
        total = total
            .checked_add(entry.bytes)
            .ok_or("Live source total overflow")?;
    }
    source(view.layout_source)?;
    if let Some(other) = view
        .sources
        .iter()
        .find(|source| source.path == view.layout_source.path)
    {
        if other.bytes != view.layout_source.bytes || other.sha256 != view.layout_source.sha256 {
            return Err("Conflicting live layout source declaration".into());
        }
    } else {
        if result.source_count == 16 {
            return Err("Live layout source exceeds count cap".into());
        }
        result.sources[result.source_count] = Some(view.layout_source);
        result.source_count += 1;
        total = total
            .checked_add(view.layout_source.bytes)
            .ok_or("Live source total overflow")?;
    }
    if total > 256 * 1024 * 1024 {
        return Err("Live source total cap".into());
    }
    Ok(result)
}
fn identity(value: &ObjectIdentity, class: i32, plan: &Plan<'_>) -> Result<()> {
    bounded_string(&value.serialized_file)?;
    if !plain(&value.serialized_file)
        || value.path_id == 0
        || value.class_id != class
        || !(1..=4 * 1024 * 1024).contains(&value.object_bytes)
        || plan
            .sources
            .iter()
            .flatten()
            .filter(|s| s.path.rsplit('/').next() == Some(value.serialized_file.as_str()))
            .count()
            != 1
    {
        return Err("Invalid live object identity or manifest reference".into());
    }
    Ok(())
}
fn character_identity(value: &CharacterIdentity, class: i32, plan: &Plan<'_>) -> Result<()> {
    bounded_string(&value.serialized_file)?;
    path_id(&value.path_id)?;
    digest(&value.object_sha256)?;
    if !plain(&value.serialized_file)
        || value.class_id != class
        || !(1..=4 * 1024 * 1024).contains(&value.object_bytes)
        || plan
            .sources
            .iter()
            .flatten()
            .filter(|s| s.path.rsplit('/').next() == Some(value.serialized_file.as_str()))
            .count()
            != 1
    {
        return Err("Invalid companion object identity or manifest reference".into());
    }
    Ok(())
}
fn path_id(text: &str) -> Result<i64> {
    if text.is_empty() || text.len() > 20 {
        return Err("Invalid source pathID length".into());
    }
    let value = text.parse::<i64>().map_err(|_| "Invalid source pathID")?;
    // Stack spelling check avoids allocating a canonical numeric String.
    let digits = text.strip_prefix('-').unwrap_or(text);
    if value == 0
        || text.starts_with('+')
        || digits.is_empty()
        || digits.starts_with('0')
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("Noncanonical source pathID".into());
    }
    Ok(value)
}
fn matches(id: &ObjectIdentity, original: &CharacterIdentity) -> Result<bool> {
    Ok(id.serialized_file == original.serialized_file
        && id.path_id == path_id(&original.path_id)?
        && id.class_id == original.class_id
        && id.object_bytes == original.object_bytes
        && id.object_sha256 == digest(&original.object_sha256)?)
}
fn same_key(left: &ObjectIdentity, right: &ObjectIdentity) -> bool {
    left.serialized_file == right.serialized_file && left.path_id == right.path_id
}
fn ids<'a>(view: &'a PairView<'_>) -> impl Iterator<Item = &'a ObjectIdentity> {
    view.nodes
        .iter()
        .flat_map(|node| [&node.transform, &node.owner])
        .chain(
            view.bindings
                .iter()
                .flat_map(|skin| [&skin.renderer, &skin.mesh]),
        )
}
fn xyz(value: &[f32; 3]) -> bool {
    value
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
}
fn graph(view: &PairView<'_>, plan: &Plan<'_>) -> Result<()> {
    for (i, node) in view.nodes.iter().enumerate() {
        identity(&node.transform, 4, plan)?;
        identity(&node.owner, 1, plan)?;
        let original = &view.original_nodes[i];
        character_identity(&original.transform, 4, plan)?;
        character_identity(&original.game_object, 1, plan)?;
        if !matches(&node.transform, &original.transform)?
            || !matches(&node.owner, &original.game_object)?
            || node.parent != original.parent
            || node.translation.map(f32::to_bits) != original.local_position.map(f32::to_bits)
            || node.rotation_xyzw.map(f32::to_bits)
                != original.local_rotation_xyzw.map(f32::to_bits)
            || node.scale.map(f32::to_bits) != original.local_scale.map(f32::to_bits)
            || !xyz(&node.translation)
            || !xyz(&node.scale)
            || node.parent.is_some_and(|p| p >= view.nodes.len())
            || node.rotation_xyzw.iter().any(|v| !v.is_finite())
        {
            return Err("Ordered live graph identity/TRS/reference mismatch".into());
        }
        let norm: f64 = node
            .rotation_xyzw
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum();
        if (norm - 1.0).abs() > 1e-4
            || view.nodes[..i].iter().any(|other| {
                same_key(&node.transform, &other.transform) || same_key(&node.owner, &other.owner)
            })
        {
            return Err("Live graph quaternion or duplicate role identity".into());
        }
    }
    // Existing helper checks reciprocal ordered links and cycles. It allocates
    // bounded metadata, never another numeric graph or source capability.
    let generation = joins::graph_fingerprint(view.original_nodes)
        .map_err(|_| "Invalid bounded live graph metadata")?;
    if generation != view.graph_label
        || generation != view.root_graph_label
        || digest(&generation)? != *view.graph_generation
    {
        return Err("Live graph generations disagree".into());
    }
    Ok(())
}
fn unique<T>(values: impl Iterator<Item = T>, predicate: impl Fn(&T) -> Result<bool>) -> Result<T> {
    let mut result = None;
    for value in values {
        if predicate(&value)? {
            if result.is_some() {
                return Err("Duplicate full live association".into());
            }
            result = Some(value);
        }
    }
    result.ok_or_else(|| "Missing full live association".into())
}
pub(super) fn validate<'a>(view: &PairView<'a>) -> Result<Plan<'a>> {
    let count = view.bindings.len();
    if view.schemas != [1; 4]
        || !view.sources_unchanged
        || !view.layout_unchanged
        || !(1..=256).contains(&view.nodes.len())
        || view.original_nodes.len() != view.nodes.len()
        || !(1..=2).contains(&count)
        || view.skins.iter().flatten().count() != count
        || view.meshes.iter().flatten().count() != count
        || view.preflights.len() != count
        || view.roots.len() != count
    {
        return Err("Live pair schema, unchanged flags or inventory count mismatch".into());
    }
    digest(view.layout_fingerprint)?;
    digest(view.payload_generation)?;
    digest(view.graph_label)?;
    digest(view.root_graph_label)?;
    let mut plan = manifests(view)?;
    graph(view, &plan)?;
    let mut strings = 0usize;
    for entry in plan.sources.iter().flatten() {
        add(&mut strings, entry.path.len())?;
    }
    for (i, id) in ids(view).enumerate() {
        add(&mut strings, id.serialized_file.len())?;
        if ids(view)
            .take(i)
            .any(|other| same_key(id, other) && id != other)
        {
            return Err("Conflicting scoped live identities".into());
        }
    }
    let mut numeric = 0usize;
    array(&mut numeric, view.nodes.len(), 44)?;
    let mut owned = strings;
    array(&mut owned, plan.source_count, size_of::<ManifestInput>())?;
    array(&mut owned, view.nodes.len(), size_of::<NodeInput>())?;
    array(&mut owned, count, size_of::<SkinInput>())?;
    let mut total_vertices = 0usize;
    let mut total_indices = 0usize;
    for (ordinal, binding) in view.bindings.iter().enumerate() {
        identity(&binding.renderer, 137, &plan)?;
        identity(&binding.mesh, 43, &plan)?;
        if view.bindings[..ordinal].iter().any(|other| {
            same_key(&binding.renderer, &other.renderer)
                || same_key(&binding.mesh, &other.mesh)
                || binding.renderer_node == other.renderer_node
        }) {
            return Err("Duplicate live renderer/Mesh/node association".into());
        }
        // Validate every member first. Equal inventory counts plus unique full
        // matches prove that no unmatched/conflicting companion is discarded.
        for skin in view.skins.iter().flatten() {
            character_identity(skin.renderer, 137, &plan)?;
            character_identity(skin.mesh, 43, &plan)?;
        }
        for mesh in view.meshes.iter().flatten() {
            character_identity(mesh.renderer, 137, &plan)?;
            character_identity(mesh.mesh, 43, &plan)?;
        }
        let skin = unique(view.skins.iter().flatten(), |skin| {
            Ok(matches(&binding.renderer, skin.renderer)? && matches(&binding.mesh, skin.mesh)?)
        })?;
        let (mesh_index, mesh) =
            unique(
                view.meshes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, m)| m.as_ref().map(|m| (i, m))),
                |(_, mesh)| {
                    Ok(matches(&binding.renderer, mesh.renderer)?
                        && matches(&binding.mesh, mesh.mesh)?)
                },
            )?;
        let old = unique(view.preflights.iter(), |old| {
            matches(&binding.mesh, &old.preflight.object)
        })?;
        let root = unique(view.roots.iter(), |root| {
            matches(&binding.renderer, &root.renderer)
        })?;
        plan.mesh_indices[ordinal] = mesh_index;
        if digest(mesh.graph)? != *view.graph_generation
            || mesh.graph != view.graph_label
            || mesh.raw.object != *mesh.mesh
            || !old.exact_pin_guard_retained
            || old.decoder_calls != 1
            || digest(mesh.legacy_digest)? != digest(&old.geometry_sha256)?
        {
            return Err("Live geometry/preflight generation or identity mismatch".into());
        }
        digest(mesh.payload_digest)?;
        raw_pair(&mesh.raw.raw, &old.preflight.raw, binding.mesh.object_bytes)?;
        binding_join(view, binding, skin, mesh, root)?;
        payload::validate(
            &mesh.attributes,
            &mesh.influences,
            &mesh.raw.raw,
            binding.palette_nodes.len(),
        )?;
        let vertices = mesh.attributes.positions.len();
        let indices = submeshes(mesh)?;
        if old.decoded_vertices != vertices || old.decoded_indices != indices {
            return Err("Legacy decoded geometry counts disagree with retained payload".into());
        }
        add(&mut total_vertices, vertices)?;
        add(&mut total_indices, indices)?;
        let mut skin_numeric = 0;
        array(&mut skin_numeric, binding.palette_nodes.len(), 68)?;
        array(&mut skin_numeric, vertices, 12)?;
        array(&mut skin_numeric, mesh.influences.weights.len(), 8)?;
        array(&mut skin_numeric, indices, 4)?;
        array(&mut skin_numeric, mesh.submeshes.len(), 36)?;
        add(&mut numeric, skin_numeric)?;
        add(&mut owned, skin_numeric)?;
    }
    // Inline graph numeric arrays already belong to NodeInput in owned bytes.
    if total_vertices > 100_000 || total_indices > 300_000 {
        return Err("Character export aggregate count or allocation budget".into());
    }
    let mut file = 160usize;
    array(&mut file, plan.source_count, 44)?;
    array(&mut file, view.nodes.len(), 112)?;
    array(&mut file, count, 153)?;
    add(&mut file, strings)?;
    add(&mut file, numeric)?;
    budgets(numeric, owned, strings, file)?;
    Ok(plan)
}

fn budgets(numeric: usize, owned: usize, strings: usize, file: usize) -> Result<()> {
    if numeric > MAX_NUMERIC_BYTES
        || owned > MAX_OWNED_BYTES
        || strings > MAX_STRING_BYTES
        || file > MAX_FILE_BYTES
    {
        return Err("Character export byte budget exceeded".into());
    }
    Ok(())
}

fn binding_join(
    view: &PairView<'_>,
    b: &SourceBinding,
    skin: &LegacySkinView<'_>,
    mesh: &MeshView<'_>,
    root: &RendererRootBone,
) -> Result<()> {
    let palette = &b.palette_nodes;
    if !(1..=256).contains(&palette.len())
        || b.bind_rows.len() != palette.len()
        || b.renderer_node >= view.nodes.len()
        || b.root_bone_node >= view.nodes.len()
        || palette.iter().any(|&p| p >= view.nodes.len())
        || skin.node != b.renderer_node
        || skin.palette != palette
        || mesh.palette != palette
        || skin.bind_count != Some(palette.len())
        || skin.binds.len() != palette.len()
        || mesh.raw.raw.bind_pose_count != palette.len() as u64
    {
        return Err("Live renderer, rootBone, palette or bind count mismatch".into());
    }
    let join = &root.join;
    let raw = root.raw.as_ref().ok_or("Missing live renderer tail")?;
    let prefix_bytes = 148_u64
        .checked_add(
            raw.prefix
                .materials
                .checked_mul(12)
                .ok_or("Renderer prefix overflow")?,
        )
        .and_then(|v| v.checked_add(raw.prefix.bones.checked_mul(12)?))
        .and_then(|v| v.checked_add(raw.prefix.blend_shape_weights.checked_mul(4)?))
        .ok_or("Renderer prefix overflow")?;
    let ptr = join
        .raw
        .as_ref()
        .ok_or("Missing live rootBone companion pointer")?;
    let target = &view.original_nodes[b.root_bone_node];
    let expected_parent = target.parent.map(|p| &view.original_nodes[p].transform);
    if join.status != RootBoneJoinStatus::Resolved
        || join.graph_fingerprint != view.graph_label
        || join.renderer.as_ref() != Some(skin.renderer)
        || join.renderer_node != Some(b.renderer_node)
        || join.renderer_owner.as_ref() != Some(&view.original_nodes[b.renderer_node].game_object)
        || join.root_bone_node != Some(b.root_bone_node)
        || join.palette_nodes != *palette
        || join.target.as_ref() != Some(&target.transform)
        || join.target_owner.as_ref() != Some(&target.game_object)
        || join.target_parent.as_ref() != expected_parent
        || join.target_children.len() != target.children.len()
        || join
            .target_children
            .iter()
            .zip(&target.children)
            .any(|(id, &node)| *id != view.original_nodes[node].transform)
        || raw.schema != 1
        || raw.object_bytes > 64 * 1024
        || !raw.object_byte_start.is_multiple_of(4)
        || raw
            .object_byte_start
            .checked_add(raw.object_bytes)
            .is_none()
        || raw.prefix.materials > 32
        || raw.prefix.blend_shape_weights > 256
        || raw.prefix_bytes != prefix_bytes
        || raw.root_bone.file_id < 0
        || raw.root_bone.file_id != ptr.file_id
        || raw.root_bone.path_id != path_id(&ptr.path_id)?
        || raw.root_bone.path_id != path_id(&target.transform.path_id)?
        || (raw.root_bone.file_id == 0
            && target.transform.serialized_file != skin.renderer.serialized_file)
        || raw.layout_fingerprint != view.layout_fingerprint
        || raw.old_type_hash_hex != "3b77c18ac0a8bce8b69803db72f96b7f"
        || digest(&raw.object_sha256)? != b.renderer.object_sha256
        || raw.object_bytes != b.renderer.object_bytes
        || raw.consumed_bytes != raw.object_bytes
        || raw.prefix_bytes.checked_add(raw.tail_bytes) != Some(raw.object_bytes)
        || raw.tail_bytes != 40
        || raw.prefix.core_trailing_bytes != 40
        || raw.prefix.bones != palette.len() as u64
    {
        return Err("Live rootBone identity, reciprocal links, pointer or tail mismatch".into());
    }
    for (row, bind) in b.bind_rows.iter().zip(skin.binds) {
        if bind.storage != BindPoseStorage::CoreFlatSerializedOrder
            || bind.source_width_mask != 1
            || !bind.nonsingular
        {
            return Err("Live authored bind layout/width/singularity mismatch".into());
        }
        for (&value, &authored) in row.iter().zip(&bind.values) {
            let narrowed = authored as f32;
            if !authored.is_finite()
                || !narrowed.is_finite()
                || f64::from(narrowed).to_bits() != authored.to_bits()
                || narrowed.to_bits() != value.to_bits()
            {
                return Err("Live authored bind bits differ or narrow lossily".into());
            }
        }
        if row[12] != 0.0 || row[13] != 0.0 || row[14] != 0.0 || row[15] != 1.0 {
            return Err("Live authored bind row is not affine".into());
        }
    }
    Ok(())
}

fn same_sub(left: &RawSubMesh, right: &RawSubMesh) -> bool {
    (
        left.first_byte,
        left.index_count,
        left.topology,
        left.base_vertex,
        left.first_vertex,
        left.vertex_count,
    ) == (
        right.first_byte,
        right.index_count,
        right.topology,
        right.base_vertex,
        right.first_vertex,
        right.vertex_count,
    )
}
fn raw_pair(current: &RawMeshEvidence, old: &RawMeshEvidence, bytes: u64) -> Result<()> {
    for raw in [current, old] {
        let l = &raw.layout;
        if raw.schema != 1
            || raw.object_bytes != bytes
            || raw.consumed_bytes != bytes
            || l.unity_version != "2022.3.62f3"
            || l.serialized_version != 22
            || l.endianness != 0
            || l.target_platform != 19
            || l.class_id != 43
            || l.old_type_hash_hex != "c18fd529f71dbfc0f9b3cdbfb98ea7cd"
            || l.is_stripped_type
            || l.script_type_index != -1
            || !l.object_byte_start.is_multiple_of(4)
            || l.object_byte_start.checked_add(bytes).is_none()
            || raw.channels.len() > 16
            || raw.streams.len() > 16
            || raw.packed.len() > 16
            || raw.sub_meshes.is_empty()
            || raw.sub_meshes.len() > 8
            || raw.name.len() > 1024
            || raw.stream_path.len() > 1024
        {
            return Err("Live raw Mesh layout, consumption or metadata cap mismatch".into());
        }
    }
    let a = current;
    let b = old;
    if a.layout.object_byte_start != b.layout.object_byte_start
        || a.layout.type_tree_enabled != b.layout.type_tree_enabled
        || a.vertex_count != b.vertex_count
        || a.bind_pose_count != b.bind_pose_count
        || a.index_format != b.index_format
        || a.index_count != b.index_count
        || a.index_bytes != b.index_bytes
        || a.resident_vertex_bytes != b.resident_vertex_bytes
        || a.sub_meshes.len() != b.sub_meshes.len()
        || a.sub_meshes
            .iter()
            .zip(&b.sub_meshes)
            .any(|(a, b)| !same_sub(a, b))
        || a.channels.len() != b.channels.len()
        || a.channels.iter().zip(&b.channels).any(|(a, b)| {
            (
                a.ordinal,
                a.stream,
                a.offset,
                a.format,
                a.dimension_raw,
                a.dimension,
            ) != (
                b.ordinal,
                b.stream,
                b.offset,
                b.format,
                b.dimension_raw,
                b.dimension,
            )
        })
        || a.streams.len() != b.streams.len()
        || a.streams
            .iter()
            .zip(&b.streams)
            .any(|(a, b)| (a.ordinal, a.offset, a.stride) != (b.ordinal, b.offset, b.stride))
        || a.mesh_compression != b.mesh_compression
        || a.uv_info != b.uv_info
        || a.variable_bone_weight_count != b.variable_bone_weight_count
        || a.stream_offset != b.stream_offset
        || a.stream_size != b.stream_size
        || a.stream_path != b.stream_path
        || a.skin.legacy_skin_serialized != b.skin.legacy_skin_serialized
        || a.skin.weights_present != b.skin.weights_present
        || a.skin.indices_present != b.skin.indices_present
        || a.skin.weight_dimension_raw != b.skin.weight_dimension_raw
        || a.skin.index_dimension_raw != b.skin.index_dimension_raw
        || a.skin.weight_components != b.skin.weight_components
        || a.skin.index_components != b.skin.index_components
        || a.skin.weight_value_count != b.skin.weight_value_count
        || a.skin.index_value_count != b.skin.index_value_count
        || a.skin.projection_status != b.skin.projection_status
        || a.name != b.name
        || a.bone_hash_count != b.bone_hash_count
        || a.root_bone_name_hash != b.root_bone_name_hash
        || a.bone_aabb_count != b.bone_aabb_count
        || a.readability_raw != b.readability_raw
        || a.usage_flags != b.usage_flags
        || a.cooking_options != b.cooking_options
        || a.baked_convex_bytes != b.baked_convex_bytes
        || a.baked_triangle_bytes != b.baked_triangle_bytes
        || (
            a.blend_shapes.vertices,
            a.blend_shapes.frames,
            a.blend_shapes.channels,
            a.blend_shapes.full_weights,
        ) != (
            b.blend_shapes.vertices,
            b.blend_shapes.frames,
            b.blend_shapes.channels,
            b.blend_shapes.full_weights,
        )
        || a.packed.len() != b.packed.len()
        || a.packed.iter().zip(&b.packed).any(|(a, b)| {
            a.field != b.field
                || a.item_count != b.item_count
                || a.data_bytes != b.data_bytes
                || a.data_offset != b.data_offset
                || a.bit_size != b.bit_size
                || a.required_data_bytes != b.required_data_bytes
                || a.expanded_bytes != b.expanded_bytes
                || a.work_units != b.work_units
                || a.float_range_bits != b.float_range_bits
                || a.float_start_bits != b.float_start_bits
        })
    {
        return Err("Live C009/C012 raw Mesh descriptors or counts disagree".into());
    }
    Ok(())
}
fn submeshes(mesh: &MeshView<'_>) -> Result<usize> {
    let raw = &mesh.raw.raw;
    if !(1..=8).contains(&mesh.submeshes.len())
        || mesh.submeshes.len() != raw.sub_meshes.len()
        || raw.index_format != 0
        || raw.index_count > 150_000
        || raw.index_bytes
            != raw
                .index_count
                .checked_mul(2)
                .ok_or("Live raw index byte overflow")?
    {
        return Err("Live submesh count or raw index format/count mismatch".into());
    }
    let mut total = 0usize;
    for ordinal in 0..mesh.submeshes.len() {
        let sub = mesh.submeshes.get(ordinal);
        let desc = sub.raw;
        if sub.ordinal != ordinal
            || !same_sub(desc, &raw.sub_meshes[ordinal])
            || sub.indices.len() != desc.index_count as usize
            || !desc.index_count.is_multiple_of(3)
            || desc.topology != 0
            || desc.base_vertex != 0
            || !desc.first_byte.is_multiple_of(2)
        {
            return Err("Live ordered submesh descriptor mismatch".into());
        }
        let index_end = u64::from(desc.first_byte / 2)
            .checked_add(u64::from(desc.index_count))
            .ok_or("Live source index range overflow")?;
        let vertex_end = desc
            .first_vertex
            .checked_add(desc.vertex_count)
            .ok_or("Live submesh vertex range overflow")?;
        if index_end > raw.index_count
            || vertex_end > raw.vertex_count
            || sub
                .indices
                .iter()
                .any(|&i| i < desc.first_vertex || i >= vertex_end)
        {
            return Err("Live submesh source or vertex range mismatch".into());
        }
        add(&mut total, sub.indices.len())?;
        if total > 150_000 {
            return Err("Live flattened index count cap".into());
        }
    }
    if total < 3 {
        return Err("Live flattened geometry is empty".into());
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_sizes_and_independent_byte_caps_reject_plus_one() {
        budgets(
            MAX_NUMERIC_BYTES,
            MAX_OWNED_BYTES,
            MAX_STRING_BYTES,
            MAX_FILE_BYTES,
        )
        .unwrap();
        for values in [
            [MAX_NUMERIC_BYTES + 1, 0, 0, 0],
            [0, MAX_OWNED_BYTES + 1, 0, 0],
            [0, 0, MAX_STRING_BYTES + 1, 0],
            [0, 0, 0, MAX_FILE_BYTES + 1],
        ] {
            assert!(budgets(values[0], values[1], values[2], values[3]).is_err());
        }
        assert!(array(&mut 0, usize::MAX, 4).is_err());
        let mut maximum = usize::MAX;
        assert!(add(&mut maximum, 1).is_err());
    }

    #[test]
    fn canonical_path_id_and_digest_reject_alternate_spellings() {
        for text in [
            "0",
            "-0",
            "+1",
            "01",
            "-01",
            "9223372036854775808",
            "",
            " 1",
        ] {
            assert!(path_id(text).is_err());
        }
        assert_eq!(path_id("-9223372036854775808").unwrap(), i64::MIN);
        assert_eq!(path_id("9223372036854775807").unwrap(), i64::MAX);
        for text in ["A".repeat(64), "a".repeat(63), "g".repeat(64)] {
            assert!(digest(&text).is_err());
        }
        assert_eq!(digest(&"a".repeat(64)).unwrap(), [0xaa; 32]);
    }
}
