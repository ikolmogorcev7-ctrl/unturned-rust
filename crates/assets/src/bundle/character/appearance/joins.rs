//! Conditional consistency checks over LIVE C010/C012 evidence. This module
//! cannot mint LayoutProof, authenticate a JSON audit, or authorize a decoder.
//! The caller owns the verified same-source orchestration and one-slot profile.
use super::{
    AppearanceError, AppearanceResult,
    identity::{IdentityReader, ObjectEvidence},
};
use crate::bundle::{
    BundleReader,
    character::{CharacterAudit, CharacterIdentity, import::SkinBinding, root_bone},
};
use std::collections::BTreeSet;
use unity_rs_core::{
    renderer::SkinnedMeshRenderer,
    scene::{SceneReadLimits, read_game_object},
};

pub(super) struct GeometryAssociation<'a> {
    pub renderer: &'a CharacterIdentity,
    pub mesh: &'a CharacterIdentity,
    pub palette: &'a [usize],
    pub graph: &'a str,
}
fn invalid(message: &str) -> AppearanceError {
    AppearanceError::Invalid(message.into())
}
fn identity(value: &CharacterIdentity, class: i32) -> AppearanceResult<()> {
    let cap = if class == 43 {
        4 * 1024 * 1024
    } else {
        64 * 1024
    };
    if value.serialized_file.is_empty()
        || value.serialized_file.len() > 1024
        || value.path_id.len() > 20
        || value.object_sha256.len() != 64
        || value.object_bytes == 0
        || value.object_bytes > cap
    {
        return Err(AppearanceError::Budget(
            "Appearance association identity/size cap before inspection".into(),
        ));
    }
    if value.class_id != class
        || value.serialized_file.chars().any(char::is_control)
        || value.serialized_file.contains('\u{fffd}')
        || value
            .path_id
            .parse::<i64>()
            .ok()
            .filter(|n| *n != 0)
            .is_none_or(|n| n.to_string() != value.path_id)
        || !value
            .object_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(invalid(
            "Appearance association requires canonical full source identity/class",
        ));
    }
    Ok(())
}

pub(super) fn companion<'a>(
    character: &'a CharacterAudit,
    roots: &root_bone::RootBoneAudit,
    association: GeometryAssociation<'_>,
) -> AppearanceResult<&'a SkinBinding> {
    let skin = conditional_record(character, roots, &association)?;
    let reference = roots
        .layout
        .as_ref()
        .ok_or_else(|| invalid("Appearance requires live C010 layout reference metadata"))?;
    if !reference.sources_verified_unchanged
        || reference.source.path != "Bundles/core.masterbundle"
        || reference.source.bytes != 117_317_144
        || reference.source.sha256
            != "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
        || reference.unity_version != "2022.3.62f3"
        || reference.serialized_version != 22
        || reference.endianness != 0
        || reference.target_platform != 19
        || reference.old_type_hash != "3b77c18ac0a8bce8b69803db72f96b7f"
        || reference.node_count != 78
        || reference.fingerprint
            != "ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401"
    {
        return Err(invalid(
            "Appearance live C010 layout/source metadata is inconsistent with accepted proof",
        ));
    }
    Ok(skin)
}

/// Pure record consistency, deliberately insufficient without companion()'s
/// live reference gate. Synthetic records exercise joins, never LayoutProof.
fn conditional_record<'a>(
    character: &'a CharacterAudit,
    roots: &root_bone::RootBoneAudit,
    association: &GeometryAssociation<'_>,
) -> AppearanceResult<&'a SkinBinding> {
    if character.skins.len() > 2
        || roots.bindings.len() > 2
        || association.palette.len() > 256
        || association.graph.len() > 64
    {
        return Err(AppearanceError::Budget(
            "Appearance association count/palette/generation cap".into(),
        ));
    }
    identity(association.renderer, 137)?;
    identity(association.mesh, 43)?;
    let graph = root_bone::joins::graph_fingerprint(&character.nodes)
        .map_err(|e| AppearanceError::Invalid(e.to_string()))?;
    if association.graph != graph || roots.graph_fingerprint != graph {
        return Err(invalid(
            "Appearance source graph generation differs from live companion",
        ));
    }
    let mut renderers = BTreeSet::new();
    let mut meshes = BTreeSet::new();
    for skin in &character.skins {
        identity(&skin.renderer, 137)?;
        identity(&skin.mesh, 43)?;
        if !renderers.insert((&skin.renderer.serialized_file, &skin.renderer.path_id))
            || !meshes.insert((&skin.mesh.serialized_file, &skin.mesh.path_id))
        {
            return Err(invalid(
                "Appearance duplicate/conflicting scoped skin renderer or Mesh identity",
            ));
        }
    }
    let mut root_ids = BTreeSet::new();
    for root in &roots.bindings {
        identity(&root.renderer, 137)?;
        if !root_ids.insert((&root.renderer.serialized_file, &root.renderer.path_id)) {
            return Err(invalid(
                "Appearance duplicate/conflicting scoped C010 renderer identity",
            ));
        }
    }
    let mut skins = character
        .skins
        .iter()
        .filter(|s| &s.renderer == association.renderer && &s.mesh == association.mesh);
    let skin = skins
        .next()
        .ok_or_else(|| invalid("Appearance missing full renderer/Mesh C012 association"))?;
    if skins.next().is_some() {
        return Err(invalid(
            "Appearance ambiguous full renderer/Mesh association",
        ));
    }
    if skin.node >= character.nodes.len()
        || skin.bone_palette.is_empty()
        || skin.bone_palette.len() > 256
        || skin.bone_palette != association.palette
        || skin
            .bone_palette
            .iter()
            .any(|&i| i >= character.nodes.len())
    {
        return Err(invalid(
            "Appearance source owner/palette is outside the current graph or reordered",
        ));
    }
    let mut matched = roots
        .bindings
        .iter()
        .filter(|r| &r.renderer == association.renderer);
    let root = matched
        .next()
        .ok_or_else(|| invalid("Appearance missing live C010 renderer companion"))?;
    if matched.next().is_some() {
        return Err(invalid("Appearance ambiguous C010 renderer companion"));
    }
    let join = &root.join;
    if root.diagnostic.is_some()
        || join.status != root_bone::joins::RootBoneJoinStatus::Resolved
        || join.graph_fingerprint != graph
        || join.renderer.as_ref() != Some(association.renderer)
        || join.renderer_node != Some(skin.node)
        || join.renderer_owner.as_ref() != Some(&character.nodes[skin.node].game_object)
        || join.palette_nodes != association.palette
    {
        return Err(invalid(
            "Appearance live renderer/rootBone/owner/palette/generation evidence differs",
        ));
    }
    let raw = root
        .raw
        .as_ref()
        .ok_or_else(|| invalid("Resolved live C010 record lacks source tail evidence"))?;
    if raw.object_sha256 != association.renderer.object_sha256
        || raw.object_bytes != association.renderer.object_bytes
        || raw.consumed_bytes != raw.object_bytes
        || raw.tail_bytes != 40
        || raw.prefix.core_trailing_bytes != 40
        || raw.prefix_bytes.checked_add(raw.tail_bytes) != Some(raw.object_bytes)
        || raw.prefix.bones != association.palette.len() as u64
        || raw.prefix.materials != 1
        || skin.renderer_trailing_bytes != raw.tail_bytes
        || raw.layout_fingerprint
            != "ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401"
        || raw.old_type_hash_hex != "3b77c18ac0a8bce8b69803db72f96b7f"
    {
        return Err(invalid(
            "Appearance live C010 renderer hash/span/prefix/tail evidence differs",
        ));
    }
    let ptr = join
        .raw
        .as_ref()
        .ok_or_else(|| invalid("Resolved C010 record lacks raw source pointer"))?;
    if ptr.file_id != raw.root_bone.file_id || ptr.path_id != raw.root_bone.path_id.to_string() {
        return Err(invalid(
            "Appearance C010 raw pointer and resolved join disagree",
        ));
    }
    let target = join
        .target
        .as_ref()
        .ok_or_else(|| invalid("Resolved C010 record lacks target identity"))?;
    let target_owner = join
        .target_owner
        .as_ref()
        .ok_or_else(|| invalid("Resolved C010 record lacks target owner"))?;
    let repeated = root_bone::joins::validate_root_bone(
        &character.nodes,
        &graph,
        association.palette,
        root_bone::joins::RootBoneJoinInput::Proven {
            renderer: association.renderer,
            renderer_node: skin.node,
            renderer_owner: &character.nodes[skin.node].game_object,
            raw_file_id: raw.root_bone.file_id,
            raw_path_id: raw.root_bone.path_id,
            resolution: root_bone::joins::TransformResolution::Resolved {
                transform: target,
                owner: target_owner,
                parent: join.target_parent.as_ref(),
                ordered_children: &join.target_children,
                graph_fingerprint: &graph,
            },
        },
    )
    .map_err(|e| AppearanceError::Invalid(e.to_string()))?;
    if repeated.status != root_bone::joins::RootBoneJoinStatus::Resolved
        || repeated.root_bone_node != join.root_bone_node
    {
        return Err(invalid(
            "Appearance conditional C010 target/owner/parent/ordered-child join failed",
        ));
    }
    Ok(skin)
}

/// Checks current Reader evidence and raw scoped references. One GO reader call
/// occurs only after count/identity gates; caller accounts that call separately.
pub(super) fn validate_prefix(
    bundle: &BundleReader,
    reader: &mut IdentityReader<'_>,
    prefix: &SkinnedMeshRenderer,
    renderer: &ObjectEvidence,
    owner: &CharacterIdentity,
    mesh: &CharacterIdentity,
    palette: &[&CharacterIdentity],
) -> AppearanceResult<()> {
    identity(renderer.identity(), 137)?;
    identity(owner, 1)?;
    identity(mesh, 43)?;
    if palette.is_empty()
        || palette.len() > 256
        || prefix.renderer.materials.len() != 1
        || prefix.bones.len() != palette.len()
        || prefix.path_id.to_string() != renderer.identity().path_id
    {
        return Err(invalid(
            "Appearance renderer pathID/palette count differs from current association",
        ));
    }
    if prefix.renderer.static_batch_info.first_sub_mesh != 0
        || prefix.renderer.static_batch_info.sub_mesh_count != 0
        || prefix.renderer.static_batch_root.file_id != 0
        || prefix.renderer.static_batch_root.path_id != 0
    {
        return Err(AppearanceError::Unsupported(
            "Appearance requires the admitted non-batched renderer profile; no static-batch slot mapping inferred".into(),
        ));
    }
    for bone in palette {
        identity(bone, 4)?;
    }
    let current = reader.bind(renderer.identity())?;
    if current != *renderer {
        return Err(invalid(
            "Appearance renderer evidence belongs to a different source collection/context",
        ));
    }
    let key = current.key();
    let owner = reader.bind(owner)?;
    if bundle
        .reference(key.0, prefix.renderer.component.game_object)
        .map_err(AppearanceError::Invalid)?
        != owner.key()
    {
        return Err(invalid(
            "Appearance renderer owner PPtr differs from exact source owner",
        ));
    }
    let (_, object) = reader.read(owner.key(), 1, Some(owner.identity()), |file, index| {
        read_game_object(
            file,
            index,
            SceneReadLimits {
                maximum_string_bytes: 1024,
                maximum_game_object_components: 64,
                maximum_transform_children: 256,
                maximum_reference_bytes: 16 * 1024,
            },
        )
        .map_err(|e| AppearanceError::Invalid(e.to_string()))
    })?;
    let mut members = BTreeSet::new();
    for component in object.components {
        if !members.insert(
            bundle
                .reference(owner.key().0, component.component)
                .map_err(AppearanceError::Invalid)?,
        ) {
            return Err(invalid(
                "Appearance source owner has duplicate component references",
            ));
        }
    }
    if !members.contains(&key) {
        return Err(invalid(
            "Appearance owner reverse component membership lacks renderer",
        ));
    }
    let expected_mesh = reader.bind(mesh)?;
    if bundle
        .reference(key.0, prefix.mesh)
        .map_err(AppearanceError::Invalid)?
        != expected_mesh.key()
    {
        return Err(invalid(
            "Appearance renderer Mesh PPtr differs from exact C012 identity",
        ));
    }
    for (ptr, expected) in prefix.bones.iter().zip(palette) {
        let expected = reader.bind(expected)?;
        if bundle
            .reference(key.0, *ptr)
            .map_err(AppearanceError::Invalid)?
            != expected.key()
        {
            return Err(invalid(
                "Appearance ordered bone PPtr differs from exact source palette",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
