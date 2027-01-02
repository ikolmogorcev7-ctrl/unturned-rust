//! Conditional, pure source-reference joins for a separately proved rootBone
//! PPtr. This module cannot establish a renderer layout or manufacture a PPtr.
//! The caller resolves external file ids with the existing AssetCollection and
//! reads reciprocal Transform links before constructing the resolved input.
use crate::bundle::character::{
    CharacterIdentity,
    hierarchy::{BoneNode, validate_hierarchy},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const MAX_NODES: usize = 256;
const MAX_STRING: usize = 1024;
const MAX_OBJECT: u64 = 64 * 1024;
const MAX_METADATA: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinError {
    Budget(String),
    InvalidGraph(String),
}
impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Budget(message) | Self::InvalidGraph(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for JoinError {}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RootBoneJoinStatus {
    Resolved,
    AuthoredNull,
    Unresolved,
    Unsupported,
    WrongClass,
    OutOfScope,
    GenerationMismatch,
    LinkMismatch,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RootBonePointer {
    /// External-file table index in the renderer's serialized file. It is not
    /// a global file id and is never mapped by basename or a node name here.
    pub file_id: i32,
    pub path_id: String,
}

pub enum TransformResolution<'a> {
    Unresolved {
        diagnostic: &'a str,
    },
    Resolved {
        transform: &'a CharacterIdentity,
        owner: &'a CharacterIdentity,
        parent: Option<&'a CharacterIdentity>,
        ordered_children: &'a [CharacterIdentity],
        graph_fingerprint: &'a str,
    },
}

/// Only the layout reader may choose Proven after verifying its version,
/// metadata, immutable object identity, field map, byte bounds and source PPtr.
/// Unknown layout must use Unsupported, not an assumed null or palette slot0.
pub enum RootBoneJoinInput<'a> {
    Unsupported {
        diagnostic: &'a str,
    },
    Proven {
        renderer: &'a CharacterIdentity,
        renderer_node: usize,
        renderer_owner: &'a CharacterIdentity,
        raw_file_id: i32,
        raw_path_id: i64,
        resolution: TransformResolution<'a>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct RootBoneJoin {
    pub status: RootBoneJoinStatus,
    /// SHA-256 of the current ordered graph, including full object identities,
    /// reciprocal links, names and authored TRS. Array indices require this
    /// fingerprint and must be discarded on graph reload/change.
    pub graph_fingerprint: String,
    pub renderer: Option<CharacterIdentity>,
    pub renderer_node: Option<usize>,
    pub renderer_owner: Option<CharacterIdentity>,
    pub raw: Option<RootBonePointer>,
    pub target: Option<CharacterIdentity>,
    pub target_owner: Option<CharacterIdentity>,
    pub target_parent: Option<CharacterIdentity>,
    pub target_children: Vec<CharacterIdentity>,
    /// Published only after every target/owner/parent/ordered child join passes.
    pub root_bone_node: Option<usize>,
    /// Source renderer palette order, never sorted into traversal order.
    /// Bones outside rootBone's subtree remain valid members of this graph.
    /// On a failed join these are retained input evidence, not usable graph
    /// bindings. Consumers must require Resolved and the current fingerprint.
    pub palette_nodes: Vec<usize>,
    pub diagnostic: Option<String>,
}

/// Reproducible content fingerprint for this source graph generation. Full
/// identities, hashes, ordering and float source bits participate; this is not
/// a runtime entity id, a mutable counter or a source-file version assertion.
pub fn graph_fingerprint(nodes: &[BoneNode]) -> Result<String, JoinError> {
    if nodes.is_empty() || nodes.len() > MAX_NODES {
        return Err(JoinError::Budget(
            "rootBone graph requires1..256nodes before traversal".into(),
        ));
    }
    let mut scoped_ids = BTreeSet::new();
    for node in nodes {
        if node.name.len() > MAX_STRING || node.children.len() > MAX_NODES {
            return Err(JoinError::Budget(
                "rootBone graph name/children cap before hashing".into(),
            ));
        }
        identity_limits(&node.game_object)?;
        identity_limits(&node.transform)?;
        for identity in [&node.game_object, &node.transform] {
            if !scoped_ids.insert((&identity.serialized_file, &identity.path_id)) {
                return Err(JoinError::InvalidGraph(
                    "Duplicate scoped object pathID across graph GameObject/Transform identities"
                        .into(),
                ));
            }
        }
    }
    validate_hierarchy(nodes).map_err(JoinError::InvalidGraph)?;
    let mut writer = GraphHashWriter {
        hash: Sha256::new(),
        used: 0,
    };
    // Domain separation keeps this fingerprint distinct from source-object or
    // source-container hashes. No whole graph serialization buffer is created.
    writer.hash.update(b"unturned-content010-source-graph-v1\0");
    serde_json::to_writer(&mut writer, nodes)
        .map_err(|error| JoinError::Budget(format!("rootBone graph hash metadata cap: {error}")))?;
    Ok(format!("{:x}", writer.hash.finalize()))
}

pub fn validate_root_bone(
    nodes: &[BoneNode],
    expected_generation: &str,
    palette_nodes: &[usize],
    input: RootBoneJoinInput<'_>,
) -> Result<RootBoneJoin, JoinError> {
    // Bound all caller-controlled retained vectors/strings before cloning.
    if palette_nodes.len() > MAX_NODES || expected_generation.len() > 64 {
        return Err(JoinError::Budget(
            "rootBone palette/generation cap before retention".into(),
        ));
    }
    let generation = graph_fingerprint(nodes)?;
    if palette_nodes.iter().any(|&node| node >= nodes.len()) {
        return Err(JoinError::InvalidGraph(
            "rootBone renderer palette index outside current graph".into(),
        ));
    }
    let mut result = RootBoneJoin {
        status: RootBoneJoinStatus::Unsupported,
        graph_fingerprint: generation,
        renderer: None,
        renderer_node: None,
        renderer_owner: None,
        raw: None,
        target: None,
        target_owner: None,
        target_parent: None,
        target_children: vec![],
        root_bone_node: None,
        palette_nodes: palette_nodes.to_vec(),
        diagnostic: None,
    };
    if expected_generation != result.graph_fingerprint {
        return finish(
            result,
            RootBoneJoinStatus::GenerationMismatch,
            "Expected source graph generation differs from current ordered graph",
        );
    }
    let (renderer, renderer_node, renderer_owner, file_id, path_id, resolution) = match input {
        RootBoneJoinInput::Unsupported { diagnostic } => {
            short_diagnostic(diagnostic)?;
            return finish(result, RootBoneJoinStatus::Unsupported, diagnostic);
        }
        RootBoneJoinInput::Proven {
            renderer,
            renderer_node,
            renderer_owner,
            raw_file_id,
            raw_path_id,
            resolution,
        } => (
            renderer,
            renderer_node,
            renderer_owner,
            raw_file_id,
            raw_path_id,
            resolution,
        ),
    };
    identity_limits(renderer)?;
    identity_limits(renderer_owner)?;
    result.renderer = Some(renderer.clone());
    result.renderer_node = Some(renderer_node);
    result.renderer_owner = Some(renderer_owner.clone());
    result.raw = Some(RootBonePointer {
        file_id,
        path_id: path_id.to_string(),
    });
    if renderer.class_id != 137 || renderer_owner.class_id != 1 {
        return finish(
            result,
            RootBoneJoinStatus::WrongClass,
            "Source renderer/owner requires class137/class1",
        );
    }
    let Some(renderer_graph_node) = nodes.get(renderer_node) else {
        return finish(
            result,
            RootBoneJoinStatus::OutOfScope,
            "Source renderer node is outside current source graph",
        );
    };
    if renderer_owner != &renderer_graph_node.game_object {
        return finish(
            result,
            RootBoneJoinStatus::LinkMismatch,
            "Renderer source owner does not match exact graph GameObject identity",
        );
    }
    if path_id == 0 {
        return finish(
            result,
            RootBoneJoinStatus::AuthoredNull,
            "Proved source rootBone PPtr has pathID0; no Transform inferred",
        );
    }
    if file_id < 0 {
        return finish(
            result,
            RootBoneJoinStatus::Unresolved,
            "Proved source rootBone has negative external file-table index",
        );
    }
    let (transform, owner, parent, children, observed_generation) = match resolution {
        TransformResolution::Unresolved { diagnostic } => {
            short_diagnostic(diagnostic)?;
            return finish(result, RootBoneJoinStatus::Unresolved, diagnostic);
        }
        TransformResolution::Resolved {
            transform,
            owner,
            parent,
            ordered_children,
            graph_fingerprint,
        } => (
            transform,
            owner,
            parent,
            ordered_children,
            graph_fingerprint,
        ),
    };
    if children.len() > MAX_NODES || observed_generation.len() > 64 {
        return Err(JoinError::Budget(
            "rootBone resolved child/generation cap before retention".into(),
        ));
    }
    identity_limits(transform)?;
    identity_limits(owner)?;
    if let Some(parent) = parent {
        identity_limits(parent)?;
    }
    for child in children {
        identity_limits(child)?;
    }
    result.target = Some(transform.clone());
    result.target_owner = Some(owner.clone());
    result.target_parent = parent.cloned();
    result.target_children = children.to_vec();
    if observed_generation != result.graph_fingerprint {
        return finish(
            result,
            RootBoneJoinStatus::GenerationMismatch,
            "Resolved Transform was observed against a different source graph generation",
        );
    }
    if transform.class_id != 4 || owner.class_id != 1 {
        return finish(
            result,
            RootBoneJoinStatus::WrongClass,
            "rootBone target/owner requires Transform class4/GameObject class1",
        );
    }
    if transform.path_id != path_id.to_string()
        || (file_id == 0 && transform.serialized_file != renderer.serialized_file)
    {
        return finish(
            result,
            RootBoneJoinStatus::LinkMismatch,
            "Resolved Transform identity disagrees with proved source PPtr scope/pathID",
        );
    }
    let Some((index, node)) = nodes.iter().enumerate().find(|(_, node)| {
        node.transform.serialized_file == transform.serialized_file
            && node.transform.path_id == transform.path_id
    }) else {
        return finish(
            result,
            RootBoneJoinStatus::OutOfScope,
            "Resolved source Transform identity is outside current source graph",
        );
    };
    if &node.transform != transform || &node.game_object != owner {
        return finish(
            result,
            RootBoneJoinStatus::LinkMismatch,
            "Transform/owner full source identity, size or object hash does not match graph",
        );
    }
    let expected_parent = node.parent.map(|p| &nodes[p].transform);
    if parent != expected_parent {
        return finish(
            result,
            RootBoneJoinStatus::LinkMismatch,
            "Source Transform parent does not match exact graph parent identity",
        );
    }
    if children.len() != node.children.len()
        || children
            .iter()
            .zip(&node.children)
            .any(|(identity, &child)| identity != &nodes[child].transform)
    {
        return finish(
            result,
            RootBoneJoinStatus::LinkMismatch,
            "Source Transform ordered children do not match exact current graph links",
        );
    }
    result.root_bone_node = Some(index);
    finish(
        result,
        RootBoneJoinStatus::Resolved,
        "Exact source rootBone Transform, owner and ordered graph links resolved; no descendant/palette-slot assumption",
    )
}

fn short_diagnostic(value: &str) -> Result<(), JoinError> {
    if value.len() > MAX_STRING {
        Err(JoinError::Budget(
            "rootBone diagnostic cap before retention".into(),
        ))
    } else {
        Ok(())
    }
}
fn identity_limits(identity: &CharacterIdentity) -> Result<(), JoinError> {
    if identity.serialized_file.is_empty()
        || identity.serialized_file.len() > MAX_STRING
        || identity.path_id.len() > 20
        || identity.object_sha256.len() != 64
        || identity.object_bytes > MAX_OBJECT
    {
        return Err(JoinError::Budget(
            "rootBone identity field/object cap before retention/hash".into(),
        ));
    }
    if identity.object_bytes == 0
        || identity.serialized_file.chars().any(char::is_control)
        || identity
            .path_id
            .parse::<i64>()
            .ok()
            .filter(|id| *id != 0)
            .is_none_or(|id| id.to_string() != identity.path_id)
        || !identity
            .object_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(JoinError::InvalidGraph(
            "Malformed exact rootBone source identity".into(),
        ));
    }
    Ok(())
}
fn finish(
    mut result: RootBoneJoin,
    status: RootBoneJoinStatus,
    diagnostic: &str,
) -> Result<RootBoneJoin, JoinError> {
    short_diagnostic(diagnostic)?;
    result.status = status;
    result.diagnostic = Some(diagnostic.into());
    let mut writer = MetadataCounter { used: 0 };
    serde_json::to_writer(&mut writer, &result)
        .map_err(|error| JoinError::Budget(format!("rootBone join metadata cap: {error}")))?;
    Ok(result)
}
struct MetadataCounter {
    used: usize,
}
impl std::io::Write for MetadataCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.used = self
            .used
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_METADATA)
            .ok_or_else(|| std::io::Error::other("rootBone metadata cap"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
struct GraphHashWriter {
    hash: Sha256,
    used: usize,
}
impl std::io::Write for GraphHashWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.used = self
            .used
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_METADATA)
            .ok_or_else(|| std::io::Error::other("rootBone graph fingerprint cap"))?;
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(path: i64, class: i32) -> CharacterIdentity {
        CharacterIdentity {
            serialized_file: "resources.assets".into(),
            path_id: path.to_string(),
            class_id: class,
            object_bytes: 128,
            object_sha256: format!("{:064x}", path.unsigned_abs()),
        }
    }
    fn node(
        index: usize,
        parent: Option<usize>,
        ordinal: usize,
        children: &[usize],
        name: &str,
    ) -> BoneNode {
        BoneNode {
            game_object: identity(100 + index as i64, 1),
            transform: identity(200 + index as i64, 4),
            name: name.into(),
            parent,
            child_ordinal: ordinal,
            children: children.into(),
            local_position: [0.; 3],
            local_rotation_xyzw: [0., 0., 0., 1.],
            local_scale: [1.; 3],
        }
    }
    fn graph() -> Vec<BoneNode> {
        vec![
            node(0, None, 0, &[1, 2], "Rig"),
            node(1, Some(0), 0, &[3], "Hips"),
            node(2, Some(0), 1, &[4], "Spine"),
            node(3, Some(1), 0, &[], "Leg"),
            node(4, Some(2), 0, &[], "Head"),
        ]
    }
    struct Fixture {
        nodes: Vec<BoneNode>,
        generation: String,
        observed_generation: String,
        renderer: CharacterIdentity,
        renderer_owner: CharacterIdentity,
        renderer_node: usize,
        target: CharacterIdentity,
        owner: CharacterIdentity,
        parent: Option<CharacterIdentity>,
        children: Vec<CharacterIdentity>,
        file_id: i32,
        path_id: i64,
        palette: Vec<usize>,
    }
    impl Fixture {
        fn new() -> Self {
            let nodes = graph();
            let generation = graph_fingerprint(&nodes).unwrap();
            Self {
                renderer: identity(3506, 137),
                renderer_owner: nodes[0].game_object.clone(),
                renderer_node: 0,
                target: nodes[2].transform.clone(),
                owner: nodes[2].game_object.clone(),
                parent: Some(nodes[0].transform.clone()),
                children: vec![nodes[4].transform.clone()],
                file_id: 0,
                path_id: 202,
                palette: vec![4, 1, 3, 2],
                nodes,
                observed_generation: generation.clone(),
                generation,
            }
        }
        fn input(&self) -> RootBoneJoinInput<'_> {
            RootBoneJoinInput::Proven {
                renderer: &self.renderer,
                renderer_node: self.renderer_node,
                renderer_owner: &self.renderer_owner,
                raw_file_id: self.file_id,
                raw_path_id: self.path_id,
                resolution: TransformResolution::Resolved {
                    transform: &self.target,
                    owner: &self.owner,
                    parent: self.parent.as_ref(),
                    ordered_children: &self.children,
                    graph_fingerprint: &self.observed_generation,
                },
            }
        }
        fn validate(&self) -> Result<RootBoneJoin, JoinError> {
            validate_root_bone(&self.nodes, &self.generation, &self.palette, self.input())
        }
    }

    #[test]
    fn conditional_unsupported_layout_never_invents_a_source_pointer() {
        let f = Fixture::new();
        let result = validate_root_bone(
            &f.nodes,
            &f.generation,
            &f.palette,
            RootBoneJoinInput::Unsupported {
                diagnostic: "No proved source renderer layout",
            },
        )
        .unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Unsupported);
        assert_eq!(result.raw, None);
        assert_eq!(result.root_bone_node, None);
        assert_eq!(result.target, None);
    }

    #[test]
    fn proved_authored_null_keeps_raw_scope_without_using_a_resolved_candidate() {
        let mut f = Fixture::new();
        f.path_id = 0;
        f.file_id = 2;
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::AuthoredNull);
        assert_eq!(
            result.raw,
            Some(RootBonePointer {
                file_id: 2,
                path_id: "0".into()
            })
        );
        assert_eq!(result.root_bone_node, None);
        assert_eq!(result.target, None);
    }

    #[test]
    fn unresolved_reference_stays_visible_without_name_or_palette_fallback() {
        let f = Fixture::new();
        let result = validate_root_bone(
            &f.nodes,
            &f.generation,
            &f.palette,
            RootBoneJoinInput::Proven {
                renderer: &f.renderer,
                renderer_node: f.renderer_node,
                renderer_owner: &f.renderer_owner,
                raw_file_id: 2,
                raw_path_id: f.path_id,
                resolution: TransformResolution::Unresolved {
                    diagnostic: "AssetCollection external target missing",
                },
            },
        )
        .unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Unresolved);
        assert_eq!(result.raw.as_ref().unwrap().file_id, 2);
        assert_eq!(result.root_bone_node, None);
    }

    #[test]
    fn exact_target_accepts_non_dfs_palette_and_hips_outside_rootbone_subtree() {
        let f = Fixture::new();
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Resolved);
        assert_eq!(result.root_bone_node, Some(2));
        assert_eq!(result.palette_nodes, vec![4, 1, 3, 2]);
        assert_eq!(f.nodes[1].parent, Some(0));
        assert_eq!(f.nodes[2].parent, Some(0));
        assert!(!f.nodes[2].children.contains(&1));
    }

    #[test]
    fn rootbone_need_not_equal_palette_slot0_or_appear_in_palette() {
        let mut f = Fixture::new();
        f.palette = vec![1, 3];
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Resolved);
        assert_eq!(result.root_bone_node, Some(2));
        assert_eq!(result.palette_nodes, vec![1, 3]);
    }

    #[test]
    fn wrong_target_owner_and_renderer_classes_are_explicit() {
        let mut f = Fixture::new();
        f.target.class_id = 1;
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::WrongClass);
        let mut f = Fixture::new();
        f.owner.class_id = 4;
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::WrongClass);
        let mut f = Fixture::new();
        f.renderer.class_id = 95;
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::WrongClass);
    }

    #[test]
    fn equal_names_do_not_join_an_out_of_scope_transform() {
        let mut f = Fixture::new();
        f.target.path_id = "999".into();
        f.path_id = 999;
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::OutOfScope);
        let mut f = Fixture::new();
        f.renderer_node = f.nodes.len();
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::OutOfScope);
    }

    #[test]
    fn graph_generation_and_resolver_generation_are_both_checked() {
        let mut f = Fixture::new();
        f.nodes[3].local_position[0] = 1.0;
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::GenerationMismatch
        );
        let mut f = Fixture::new();
        f.observed_generation = "f".repeat(64);
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::GenerationMismatch
        );
    }

    #[test]
    fn full_source_hash_size_owner_and_pointer_scope_must_match() {
        let mut f = Fixture::new();
        f.target.object_sha256 = "f".repeat(64);
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.target.object_bytes += 1;
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.owner = f.nodes[1].game_object.clone();
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.renderer_owner = f.nodes[1].game_object.clone();
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.path_id = 203;
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.renderer.serialized_file = "other.assets".into();
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
    }

    #[test]
    fn source_parent_and_ordered_children_are_not_repaired() {
        let mut f = Fixture::new();
        f.parent = None;
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.parent = Some(f.nodes[1].transform.clone());
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.children = vec![f.nodes[3].transform.clone()];
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
        let mut f = Fixture::new();
        f.children.push(f.nodes[4].transform.clone());
        assert_eq!(
            f.validate().unwrap().status,
            RootBoneJoinStatus::LinkMismatch
        );
    }

    #[test]
    fn permutation_of_two_resolved_children_does_not_match_authored_order() {
        let mut f = Fixture::new();
        f.target = f.nodes[0].transform.clone();
        f.owner = f.nodes[0].game_object.clone();
        f.path_id = 200;
        f.parent = None;
        f.children = vec![f.nodes[1].transform.clone(), f.nodes[2].transform.clone()];
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Resolved);
        assert_eq!(result.root_bone_node, Some(0));
        f.children.swap(0, 1);
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::LinkMismatch);
        assert_eq!(result.root_bone_node, None);
    }

    #[test]
    fn external_file_table_resolution_is_not_replaced_by_basename_matching() {
        let mut f = Fixture::new();
        f.file_id = 2;
        f.renderer.serialized_file = "renderer.assets".into();
        let result = f.validate().unwrap();
        assert_eq!(result.status, RootBoneJoinStatus::Resolved);
        assert_eq!(result.target.unwrap().serialized_file, "resources.assets");
        let mut f = Fixture::new();
        f.file_id = -1;
        assert_eq!(f.validate().unwrap().status, RootBoneJoinStatus::Unresolved);
    }

    #[test]
    fn oversized_vectors_and_invalid_graph_links_fail_before_retained_output() {
        let mut f = Fixture::new();
        f.children = vec![f.target.clone(); 257];
        assert!(matches!(f.validate(), Err(JoinError::Budget(_))));
        let mut f = Fixture::new();
        f.palette = vec![1; 257];
        assert!(matches!(f.validate(), Err(JoinError::Budget(_))));
        let mut f = Fixture::new();
        f.palette = vec![f.nodes.len()];
        assert!(matches!(f.validate(), Err(JoinError::InvalidGraph(_))));
        let mut f = Fixture::new();
        f.nodes[2].parent = Some(2);
        assert!(matches!(f.validate(), Err(JoinError::InvalidGraph(_))));
    }

    #[test]
    fn graph_fingerprint_is_repeatable_and_binds_source_identity_and_float_bits() {
        let nodes = graph();
        let original = graph_fingerprint(&nodes).unwrap();
        assert_eq!(original, graph_fingerprint(&nodes).unwrap());
        let mut changed = nodes.clone();
        changed[4].transform.object_sha256 = "f".repeat(64);
        assert_ne!(original, graph_fingerprint(&changed).unwrap());
        let mut changed = nodes.clone();
        changed[4].local_position[0] = -0.0;
        assert_ne!(original, graph_fingerprint(&changed).unwrap());
        let mut changed = nodes;
        changed[0].name = "Renamed".into();
        assert_ne!(original, graph_fingerprint(&changed).unwrap());
    }

    #[test]
    fn malformed_or_aliased_scoped_identities_are_not_a_generation() {
        let mut nodes = graph();
        nodes[1].transform.path_id = nodes[1].game_object.path_id.clone();
        assert!(graph_fingerprint(&nodes).is_err());
        let mut nodes = graph();
        nodes[0].transform.path_id = "0200".into();
        assert!(graph_fingerprint(&nodes).is_err());
        let mut nodes = graph();
        nodes[0].transform.object_sha256 = "x".repeat(64);
        assert!(graph_fingerprint(&nodes).is_err());
        assert!(graph_fingerprint(&[]).is_err());
        assert!(matches!(
            graph_fingerprint(&vec![graph()[0].clone(); 257]),
            Err(JoinError::Budget(_))
        ));
    }
}
