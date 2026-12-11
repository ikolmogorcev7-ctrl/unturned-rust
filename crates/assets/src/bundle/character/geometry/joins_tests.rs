//! Hand-authored association metadata over public-reader synthetic Mesh proofs.
//! select() performs joins, NOT decoder admission. No real source pin is claimed:
//! the independent original pin guard is explicitly exercised below and refuses
//! these same synthetic bytes even when selection metadata is internally valid.
use super::*;
use crate::bundle::character::{
    hierarchy::BoneNode,
    root_bone::{
        RendererRootBone, RootBoneAudit,
        joins::{
            RootBoneJoinInput, RootBoneJoinStatus, TransformResolution, graph_fingerprint,
            validate_root_bone,
        },
    },
};
use std::cell::Cell;

fn identity(path: i64, class: i32) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "scene.assets".into(),
        path_id: path.to_string(),
        class_id: class,
        object_bytes: 128,
        object_sha256: format!("{:064x}", path.unsigned_abs()),
    }
}
fn node(index: usize, parent: Option<usize>, ordinal: usize, children: &[usize]) -> BoneNode {
    BoneNode {
        game_object: identity(100 + index as i64, 1),
        transform: identity(200 + index as i64, 4),
        name: format!("Fixture{index}"),
        parent,
        child_ordinal: ordinal,
        children: children.into(),
        local_position: [0.; 3],
        local_rotation_xyzw: [0., 0., 0., 1.],
        local_scale: [1.; 3],
    }
}
fn prior_mesh(n: usize, file_label: &str) -> preflight::DecodedMeshPreflight {
    let (bytes, _) = fixtures::fixture(n);
    let file = fixtures::file(&bytes);
    let mut object = fixtures::identity(&bytes, &file);
    object.serialized_file = file_label.into();
    let raw = fixtures::proof(&bytes).unwrap();
    let decoded = fixtures::decode(&bytes);
    preflight::DecodedMeshPreflight {
        preflight: preflight::BoundMeshPreflight { object, raw },
        // Abstract required flag in a hand metadata unit input. This does not
        // grant admission; select() cannot replace before_decoder's real pin.
        exact_pin_guard_retained: true,
        decoder_calls: 1,
        geometry_sha256: projection::geometry_sha256(&decoded.mesh),
        decoded_vertices: decoded.mesh.vertices.len(),
        decoded_indices: decoded
            .mesh
            .sub_meshes
            .iter()
            .map(|m| m.indices.len())
            .sum(),
    }
}
fn skin(index: usize, mesh: CharacterIdentity) -> SkinBinding {
    SkinBinding {
        node: index + 1,
        renderer: identity(701 + index as i64, 137),
        mesh,
        bone_palette: vec![3, 0, 2, 1],
        root_bone: None,
        root_bone_status: "Synthetic legacy field deliberately untouched".into(),
        renderer_trailing_bytes: 40,
        evidence: None,
        blocker: None,
    }
}
struct Fixture {
    audit: CharacterMeshPreflightAudit,
    roots: RootBoneAudit,
    graph: String,
}
impl Fixture {
    fn new() -> Self {
        let nodes = vec![
            node(0, None, 0, &[1, 2]),
            node(1, Some(0), 0, &[3]),
            node(2, Some(0), 1, &[]),
            node(3, Some(1), 0, &[]),
        ];
        let graph = graph_fingerprint(&nodes).unwrap();
        let meshes = vec![
            prior_mesh(2, "mesh_n2.assets"),
            prior_mesh(4, "mesh_n4.assets"),
        ];
        let skins = meshes
            .iter()
            .enumerate()
            .map(|(i, m)| skin(i, m.preflight.object.clone()))
            .collect::<Vec<_>>();
        let bindings = skins
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let target = if i == 0 { 3 } else { 2 };
                let parent = nodes[target].parent.map(|p| &nodes[p].transform);
                let children = nodes[target]
                    .children
                    .iter()
                    .map(|&child| nodes[child].transform.clone())
                    .collect::<Vec<_>>();
                let join = validate_root_bone(
                    &nodes,
                    &graph,
                    &s.bone_palette,
                    RootBoneJoinInput::Proven {
                        renderer: &s.renderer,
                        renderer_node: s.node,
                        renderer_owner: &nodes[s.node].game_object,
                        raw_file_id: 0,
                        raw_path_id: nodes[target].transform.path_id.parse().unwrap(),
                        resolution: TransformResolution::Resolved {
                            transform: &nodes[target].transform,
                            owner: &nodes[target].game_object,
                            parent,
                            ordered_children: &children,
                            graph_fingerprint: &graph,
                        },
                    },
                )
                .unwrap();
                RendererRootBone {
                    renderer: s.renderer.clone(),
                    raw: None,
                    join,
                    diagnostic: Some(
                        "Synthetic join metadata; no source tail/layout proof manufactured".into(),
                    ),
                }
            })
            .collect();
        let total = meshes.iter().map(|m| m.preflight.object.object_bytes).sum();
        let audit = CharacterMeshPreflightAudit {
            schema: 1,
            layout_provenance: "Synthetic metadata with public-reader raw Mesh proof",
            character: CharacterAudit {
                schema: 1,
                sdk_revision: "synthetic-not-an-original-source-proof",
                source_version: "synthetic",
                selection: "two hand Mesh metadata records",
                resource_path: "synthetic",
                sources: vec![],
                sources_verified_unchanged: false,
                nodes,
                skins,
                animations: vec![],
                clips: vec![],
                blockers: vec![],
                space: "source-only hand fixture",
                payload_source_bytes: 0,
                hashed_object_bytes: 0,
            },
            mesh_preflights: meshes,
            preflight_source_bytes: total,
        };
        let roots = RootBoneAudit {
            schema: 1,
            graph_fingerprint: graph.clone(),
            layout: None,
            bindings,
            companion_hashed_object_bytes: 0,
            companion_payload_bytes: 0,
            limitations: vec!["Association unit fixture; no decoder authorization".into()],
        };
        Self {
            audit,
            roots,
            graph,
        }
    }
    fn selected(&self) -> GeometryResult<Vec<(&SkinBinding, &preflight::DecodedMeshPreflight)>> {
        source::select(&self.audit, &self.roots, &self.graph)
    }
}

#[test]
fn reordered_mesh_and_root_inventories_join_by_full_identity_not_position() {
    let mut f = Fixture::new();
    f.audit.mesh_preflights.swap(0, 1);
    f.roots.bindings.swap(0, 1);
    let selected = f.selected().unwrap();
    assert_eq!(selected[0].0.mesh.serialized_file, "mesh_n2.assets");
    assert_eq!(selected[0].1.preflight.raw.channels[12].dimension, 2);
    assert_eq!(selected[1].1.preflight.raw.channels[12].dimension, 4);
    for (skin, mesh) in selected {
        assert_eq!(skin.mesh, mesh.preflight.object);
    }
    f.audit.character.skins.swap(0, 1);
    let selected = f.selected().unwrap();
    assert_eq!(selected[0].0.mesh.serialized_file, "mesh_n4.assets");
    assert_eq!(selected[0].1.preflight.raw.channels[12].dimension, 4);
    assert_eq!(selected[0].0.bone_palette, [3, 0, 2, 1]);
}

#[test]
fn successful_metadata_join_does_not_authorize_synthetic_mesh_decoder_pin() {
    let f = Fixture::new();
    f.selected().unwrap();
    let (bytes, _) = fixtures::fixture(2);
    let file = fixtures::file(&bytes);
    let calls = Cell::new(0);
    let result = preflight::before_decoder(
        &bytes,
        &f.audit.character.skins[0].mesh,
        fixtures::layout(&file),
        raw_mesh::RawMeshLimits::default(),
        || {
            calls.set(calls.get() + 1);
            Ok(())
        },
    );
    assert!(matches!(
        result,
        Err(raw_mesh::PreflightError::Unsupported(_))
    ));
    assert_eq!(calls.get(), 0);
}

#[test]
fn duplicate_scoped_renderer_or_mesh_identities_do_not_merge_bindings() {
    let mut f = Fixture::new();
    f.audit.character.skins[1].renderer = f.audit.character.skins[0].renderer.clone();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.audit.character.skins[1].mesh = f.audit.character.skins[0].mesh.clone();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
}

#[test]
fn missing_or_duplicate_full_preflight_and_renderer_companions_are_rejected() {
    let mut f = Fixture::new();
    f.audit.mesh_preflights.pop();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.audit.mesh_preflights[1] = f.audit.mesh_preflights[0].clone();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.roots.bindings.pop();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.roots.bindings[1].renderer = f.roots.bindings[0].renderer.clone();
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
}

#[test]
fn same_path_id_different_file_hash_size_or_class_is_not_a_full_identity_match() {
    let changes: [fn(&mut Fixture); 6] = [
        |f| f.audit.character.skins[0].mesh.serialized_file = "other/mesh_n2.assets".into(),
        |f| f.audit.character.skins[0].mesh.object_sha256 = "f".repeat(64),
        |f| f.audit.character.skins[0].mesh.object_bytes += 1,
        |f| f.audit.character.skins[0].mesh.class_id = 1,
        |f| f.audit.character.skins[0].renderer.class_id = 95,
        |f| f.roots.bindings[0].renderer.serialized_file = "Scene.assets".into(),
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    }
}

#[test]
fn exact_prior_guard_call_and_bind_count_evidence_is_required() {
    let changes: [fn(&mut Fixture); 4] = [
        |f| f.audit.mesh_preflights[0].exact_pin_guard_retained = false,
        |f| f.audit.mesh_preflights[0].decoder_calls = 0,
        |f| f.audit.mesh_preflights[0].decoder_calls = 2,
        |f| f.audit.mesh_preflights[0].preflight.raw.bind_pose_count = 3,
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    }
}

#[test]
fn palette_node_scope_owner_and_source_order_cannot_be_substituted() {
    let changes: [fn(&mut Fixture); 6] = [
        |f| f.audit.character.skins[0].bone_palette.clear(),
        |f| f.audit.character.skins[0].bone_palette[0] = 4,
        |f| f.audit.character.skins[0].node = 4,
        |f| f.roots.bindings[0].join.palette_nodes.swap(0, 1),
        |f| f.roots.bindings[0].join.renderer_node = Some(2),
        |f| {
            f.roots.bindings[0]
                .join
                .renderer_owner
                .as_mut()
                .unwrap()
                .object_sha256 = "f".repeat(64)
        },
    ];
    for change in changes {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    }
}

#[test]
fn resolved_current_generation_is_required_for_every_renderer_join() {
    let mut f = Fixture::new();
    f.roots.graph_fingerprint = "f".repeat(64);
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.roots.bindings[1].join.graph_fingerprint = "f".repeat(64);
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.roots.bindings[1].join.status = RootBoneJoinStatus::OutOfScope;
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.roots.bindings[1].join.renderer = None;
    assert!(matches!(f.selected(), Err(GeometryError::Invalid(_))));
    let mut f = Fixture::new();
    f.audit.character.nodes[3].transform.object_bytes += 1;
    let current = graph_fingerprint(&f.audit.character.nodes).unwrap();
    assert!(matches!(
        source::select(&f.audit, &f.roots, &current),
        Err(GeometryError::Invalid(_))
    ));
}
