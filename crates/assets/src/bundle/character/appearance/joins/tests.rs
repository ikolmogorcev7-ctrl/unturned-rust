//! Handwritten public-reader objects, never an original C010 LayoutProof.
//! Conditional record success cannot admit the synthetic bytes as originals.
use super::*;
use crate::bundle::character::{
    appearance::fixtures as f,
    hierarchy::BoneNode,
    root_bone::{
        RendererRootBone, RootBoneAudit,
        joins::{
            RootBoneJoinInput, RootBoneJoinStatus, TransformResolution, graph_fingerprint,
            validate_root_bone,
        },
        tail::{PrefixFacts, RawAabb, RawPPtr, TailEvidence},
    },
};
use unity_rs_core::{renderer::read_skinned_mesh_renderer, serialized::ObjectReference};

const FILE: &str = "resources.assets";
const TF: [i64; 5] = [60, -62, 64, 61, 63];
const PALETTE: [usize; 4] = [3, 1, 4, 2];

// Player build GameObject prefix; trailing tag/active bytes remain authored.
fn game_object(components: &[ObjectReference], name: &str) -> Vec<u8> {
    let mut out = (components.len() as i32).to_le_bytes().to_vec();
    for p in components {
        out.extend_from_slice(&p.file_id.to_le_bytes());
        out.extend_from_slice(&p.path_id.to_le_bytes());
    }
    out.extend_from_slice(&19_i32.to_le_bytes());
    out.extend_from_slice(&(name.len() as i32).to_le_bytes());
    out.extend_from_slice(name.as_bytes());
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.push(0); // Inactive remains in the source graph.
    out
}

struct Fixture {
    bundle: BundleReader,
    character: CharacterAudit,
    roots: RootBoneAudit,
    renderers: Vec<CharacterIdentity>,
    meshes: Vec<CharacterIdentity>,
    graph: String,
}
impl Fixture {
    fn new() -> Self {
        Self::with_owner(&[f::ptr(0, 60), f::ptr(0, 137), f::ptr(0, 138)])
    }
    fn with_owner(components: &[ObjectReference]) -> Self {
        let mut objects = Vec::new();
        for (i, &transform) in TF.iter().enumerate() {
            let entries = if i == 0 {
                components.to_vec()
            } else {
                vec![f::ptr(0, transform)]
            };
            objects.push((1, 11 + i as i64, game_object(&entries, &format!("Node{i}"))));
            // These Transform objects are identity-only; no private decoder.
            objects.push((4, transform, vec![i as u8 + 1]));
        }
        for i in 0..2 {
            let spec = f::RendererSpec {
                mesh: f::ptr(0, 50 + i),
                ..Default::default()
            };
            objects.push((137, 137 + i, f::renderer(&spec)));
            objects.push((43, 50 + i, vec![0x43, i as u8]));
        }
        let file = f::scoped_file(&objects, &[]);
        let id = |path| {
            let i = file.objects.iter().position(|o| o.path_id == path).unwrap();
            f::identity(&file, i, FILE)
        };
        let nodes = TF
            .iter()
            .enumerate()
            .map(|(i, &path)| BoneNode {
                game_object: id(11 + i as i64),
                transform: id(path),
                name: format!("Node{i}"),
                parent: (i != 0).then_some(0),
                child_ordinal: i.saturating_sub(1),
                children: if i == 0 { vec![1, 2, 3, 4] } else { vec![] },
                local_position: [0., -0., 0.],
                local_rotation_xyzw: [0., 0., 0., 1.],
                local_scale: [1.; 3],
            })
            .collect::<Vec<_>>();
        let renderers = vec![id(137), id(138)];
        let meshes = vec![id(50), id(51)];
        let graph = graph_fingerprint(&nodes).unwrap();
        let skins = (0..2)
            .map(|i| SkinBinding {
                node: 0,
                renderer: renderers[i].clone(),
                mesh: meshes[i].clone(),
                bone_palette: PALETTE.into(),
                root_bone: None,
                root_bone_status: "Synthetic legacy field deliberately untouched".into(),
                renderer_trailing_bytes: 40,
                evidence: None,
                blocker: None,
            })
            .collect::<Vec<_>>();
        let bindings = skins
            .iter()
            .map(|skin| {
                let target = 3;
                let join = validate_root_bone(
                    &nodes,
                    &graph,
                    &skin.bone_palette,
                    RootBoneJoinInput::Proven {
                        renderer: &skin.renderer,
                        renderer_node: 0,
                        renderer_owner: &nodes[0].game_object,
                        raw_file_id: 0,
                        raw_path_id: TF[target],
                        resolution: TransformResolution::Resolved {
                            transform: &nodes[target].transform,
                            owner: &nodes[target].game_object,
                            parent: Some(&nodes[0].transform),
                            ordered_children: &[],
                            graph_fingerprint: &graph,
                        },
                    },
                )
                .unwrap();
                assert_eq!(join.status, RootBoneJoinStatus::Resolved);
                RendererRootBone {
                    renderer: skin.renderer.clone(),
                    join,
                    diagnostic: None,
                    raw: Some(TailEvidence {
                        schema: 1,
                        layout_fingerprint:
                            "ef0ba43a89c6fdd29eedd01ea76992cbae1f4a1d5688c2d1faf72008128cb401"
                                .into(),
                        old_type_hash_hex: "3b77c18ac0a8bce8b69803db72f96b7f",
                        object_sha256: skin.renderer.object_sha256.clone(),
                        object_byte_start: file
                            .objects
                            .iter()
                            .find(|o| o.path_id.to_string() == skin.renderer.path_id)
                            .unwrap()
                            .byte_start,
                        object_bytes: skin.renderer.object_bytes,
                        prefix_bytes: skin.renderer.object_bytes - 40,
                        tail_bytes: 40,
                        consumed_bytes: skin.renderer.object_bytes,
                        prefix: PrefixFacts {
                            materials: 1,
                            bones: 4,
                            blend_shape_weights: 0,
                            core_trailing_bytes: 40,
                        },
                        root_bone: RawPPtr {
                            file_id: 0,
                            path_id: TF[target],
                        },
                        aabb: RawAabb {
                            center_bits: [0; 3],
                            extent_bits: [1_f32.to_bits(); 3],
                            finite: true,
                            extent_nonnegative: true,
                        },
                        dirty_aabb_raw: 1,
                        padding: [0; 3],
                        work_units: 0,
                    }),
                }
            })
            .collect();
        let character = CharacterAudit {
            schema: 1,
            sdk_revision: "synthetic-not-an-original-proof",
            source_version: "2022.3.62f3",
            selection: "handwritten conditional joins",
            resource_path: "synthetic",
            sources: vec![],
            sources_verified_unchanged: false,
            nodes,
            skins,
            animations: vec![],
            clips: vec![],
            blockers: vec![],
            space: "source-only",
            payload_source_bytes: 0,
            hashed_object_bytes: 0,
        };
        let roots = RootBoneAudit {
            schema: 1,
            graph_fingerprint: graph.clone(),
            layout: None,
            bindings,
            companion_hashed_object_bytes: 0,
            companion_payload_bytes: 0,
            limitations: vec!["No LayoutProof manufactured".into()],
        };
        Self {
            bundle: f::bundle(vec![(FILE.into(), file)]),
            character,
            roots,
            renderers,
            meshes,
            graph,
        }
    }
    fn association(&self, index: usize) -> GeometryAssociation<'_> {
        GeometryAssociation {
            renderer: &self.renderers[index],
            mesh: &self.meshes[index],
            palette: &PALETTE,
            graph: &self.graph,
        }
    }
    fn conditional(&self, index: usize) -> AppearanceResult<&SkinBinding> {
        conditional_record(&self.character, &self.roots, &self.association(index))
    }
    fn prefix(&self) -> SkinnedMeshRenderer {
        let file = &self.bundle.collection.serialized_files()[0].file;
        let i = file.objects.iter().position(|o| o.path_id == 137).unwrap();
        read_skinned_mesh_renderer(file, i, f::renderer_limits()).unwrap()
    }
    fn validate(&self, prefix: &SkinnedMeshRenderer) -> AppearanceResult<()> {
        let mut reader = IdentityReader::new(&self.bundle)?;
        let renderer = reader.bind(&self.renderers[0])?;
        let palette = PALETTE
            .iter()
            .map(|&i| &self.character.nodes[i].transform)
            .collect::<Vec<_>>();
        validate_prefix(
            &self.bundle,
            &mut reader,
            prefix,
            &renderer,
            &self.character.nodes[0].game_object,
            &self.meshes[0],
            &palette,
        )
    }
}

#[test]
fn conditional_records_join_reordered_arrays_but_do_not_mint_live_layout_proof() {
    let mut fixture = Fixture::new();
    assert_eq!(fixture.conditional(0).unwrap().mesh, fixture.meshes[0]);
    fixture.character.skins.reverse();
    fixture.roots.bindings.reverse();
    for i in 0..2 {
        assert_eq!(
            fixture.conditional(i).unwrap().renderer,
            fixture.renderers[i]
        );
    }
    let error = companion(&fixture.character, &fixture.roots, fixture.association(0)).unwrap_err();
    assert!(matches!(error, AppearanceError::Invalid(ref s) if s.contains("layout reference")));
}

#[test]
fn full_identities_and_duplicate_scoped_candidates_never_pick_a_first_winner() {
    let changes: [fn(&mut Fixture); 8] = [
        |f| f.character.skins[0].mesh.serialized_file = "globalgamemanagers.assets".into(),
        |f| f.character.skins[0].mesh.object_sha256 = "f".repeat(64),
        |f| f.character.skins[0].mesh.object_bytes += 1,
        |f| f.character.skins[0].renderer.class_id = 95,
        |f| f.roots.bindings[0].renderer.object_sha256 = "f".repeat(64),
        |f| f.character.skins[1].renderer = f.character.skins[0].renderer.clone(),
        |f| f.character.skins[1].mesh = f.character.skins[0].mesh.clone(),
        |f| f.roots.bindings[1].renderer = f.roots.bindings[0].renderer.clone(),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(
            matches!(f.conditional(0), Err(AppearanceError::Invalid(_))),
            "case {i}"
        );
    }
}

#[test]
fn generation_owner_palette_status_and_source_tail_contradictions_reject() {
    let changes: [fn(&mut Fixture); 11] = [
        |f| f.character.nodes[0].local_position[0] = -0.,
        |f| f.character.skins[0].bone_palette.swap(0, 1),
        |f| f.roots.bindings[0].join.palette_nodes.swap(0, 1),
        |f| {
            f.roots.bindings[0].join.renderer_owner = Some(f.character.nodes[1].game_object.clone())
        },
        |f| f.roots.bindings[0].join.status = RootBoneJoinStatus::Unresolved,
        |f| f.roots.bindings[0].join.target_parent = Some(f.character.nodes[1].transform.clone()),
        |f| {
            f.roots.bindings[0]
                .join
                .target_children
                .push(f.character.nodes[4].transform.clone())
        },
        |f| f.roots.bindings[0].raw.as_mut().unwrap().object_sha256 = "f".repeat(64),
        |f| f.roots.bindings[0].raw.as_mut().unwrap().consumed_bytes -= 1,
        |f| f.roots.bindings[0].raw.as_mut().unwrap().prefix.materials = 2,
        |f| f.roots.bindings[0].raw.as_mut().unwrap().root_bone.path_id = 64,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let mut f = Fixture::new();
        change(&mut f);
        assert!(
            matches!(f.conditional(0), Err(AppearanceError::Invalid(_))),
            "case {i}"
        );
    }
}

#[test]
fn public_prefix_requires_exact_inactive_owner_mesh_and_ordered_signed_palette() {
    let f = Fixture::new();
    let mut prefix = f.prefix();
    assert_eq!(prefix.bones[1].path_id, -62);
    f.validate(&prefix).unwrap();
    prefix.bones.swap(0, 1);
    assert!(matches!(
        f.validate(&prefix),
        Err(AppearanceError::Invalid(_))
    ));
    let mut prefix = f.prefix();
    prefix.mesh = f::ptr(0, 60);
    assert!(matches!(
        f.validate(&prefix),
        Err(AppearanceError::Invalid(_))
    ));
    let mut prefix = f.prefix();
    prefix.renderer.component.game_object = f::ptr(0, 12);
    assert!(matches!(
        f.validate(&prefix),
        Err(AppearanceError::Invalid(_))
    ));
    let mut prefix = f.prefix();
    prefix.bones[0] = f::ptr(1, 61);
    assert!(f.validate(&prefix).is_err());
}

#[test]
fn source_owner_reverse_membership_missing_duplicate_or_external_is_not_valid() {
    for components in [
        vec![f::ptr(0, 60), f::ptr(0, 138)],
        vec![f::ptr(0, 60), f::ptr(0, 137), f::ptr(0, 137)],
        vec![f::ptr(0, 60), f::ptr(1, 137)],
    ] {
        let f = Fixture::with_owner(&components);
        assert!(matches!(
            f.validate(&f.prefix()),
            Err(AppearanceError::Invalid(_))
        ));
    }
}

#[test]
fn invalid_full_identity_or_unknown_profile_cannot_pass_prefix_admission() {
    let mut f = Fixture::new();
    f.meshes[0].object_sha256 = "f".repeat(64);
    assert!(f.validate(&f.prefix()).is_err());
    let f = Fixture::new();
    let mut prefix = f.prefix();
    prefix.path_id = -137;
    assert!(f.validate(&prefix).is_err());
    let mut prefix = f.prefix();
    prefix.renderer.materials.clear();
    assert!(f.validate(&prefix).is_err());
    let mut prefix = f.prefix();
    prefix.renderer.materials.push(f::ptr(0, 22));
    assert!(f.validate(&prefix).is_err());
    let mut prefix = f.prefix();
    prefix.bones.pop();
    assert!(f.validate(&prefix).is_err());
    super::super::source::profile(1, 1).unwrap();
    for (slots, submeshes) in [(0, 1), (2, 1), (1, 0), (1, 2)] {
        assert!(matches!(
            super::super::source::profile(slots, submeshes),
            Err(AppearanceError::Unsupported(_))
        ));
    }
}

#[test]
fn other_static_batch_profiles_stop_before_owner_reader_or_target_resolution() {
    let changes: [fn(&mut f::RendererSpec); 4] = [
        |s| s.static_batch_first = 1,
        |s| s.static_batch_count = 1,
        |s| s.static_batch_root = f::ptr(1, 0),
        |s| s.static_batch_root = f::ptr(0, -60),
    ];
    for change in changes {
        let fixture = Fixture::new();
        let mut spec = f::RendererSpec::default();
        change(&mut spec);
        let file = f::file(137, 137, &f::renderer(&spec));
        let prefix = read_skinned_mesh_renderer(&file, 0, f::renderer_limits()).unwrap();
        let mut reader = IdentityReader::new(&fixture.bundle).unwrap();
        let renderer = reader.bind(&fixture.renderers[0]).unwrap();
        let palette = PALETTE
            .iter()
            .map(|&i| &fixture.character.nodes[i].transform)
            .collect::<Vec<_>>();
        let result = validate_prefix(
            &fixture.bundle,
            &mut reader,
            &prefix,
            &renderer,
            &fixture.character.nodes[0].game_object,
            &fixture.meshes[0],
            &palette,
        );
        assert!(
            matches!(result, Err(AppearanceError::Unsupported(ref s)) if s.contains("non-batched"))
        );
        assert_eq!(reader.counters().scene_reader_calls, 0);
        assert_eq!(reader.counters().reference_calls, 0);
        assert_eq!(
            reader.counters().hashed_object_bytes,
            fixture.renderers[0].object_bytes
        );
    }
}
