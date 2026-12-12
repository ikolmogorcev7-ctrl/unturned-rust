use super::*;
use hierarchy::{BoneNode, validate_hierarchy};
use unity_rs_core::{
    animation_component::{AnimationComponentReadLimits, read_legacy_animation_component},
    renderer::read_skinned_mesh_renderer,
    scene::read_animator,
};

const RESOURCE_PATH: &str = "characters/player_client";
type QueuedNode = (Key, Option<usize>, usize, usize, Option<Key>);
const MAX_REPORT: usize = 32 * 1024 * 1024;
const MESH_LAYOUT_PROVENANCE: &str = "Unity2022.3.62f3/typehashc18fd529f71dbfc0f9b3cdbfb98ea7cd; independently matched core.masterbundle Mesh TT fingerprint b6dd59db0636cce1bf62d56151fb50f3a2fc52c26c8788e6cbcd097f22e296f4";
struct CountReport(usize);
impl Write for CountReport {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= MAX_REPORT)
            .ok_or_else(|| std::io::Error::other("Character audit envelope exceeds32MiB"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
const SOURCE_FILES: &[&str] = &[
    "Unturned_Data/resources.assets",
    "Unturned_Data/globalgamemanagers.assets",
    "Unturned_Data/globalgamemanagers",
];

#[derive(Debug, Serialize)]
pub struct SkinBinding {
    pub node: usize,
    pub renderer: CharacterIdentity,
    pub mesh: CharacterIdentity,
    pub bone_palette: Vec<usize>,
    pub root_bone: Option<usize>,
    pub root_bone_status: String,
    pub renderer_trailing_bytes: u64,
    pub evidence: Option<skin::SkinAudit>,
    pub blocker: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct ClipReference {
    pub ordinal: usize,
    pub raw_file_id: i32,
    pub raw_path_id: String,
    pub target: Option<CharacterIdentity>,
    pub diagnostic: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct AnimationInput {
    pub node: usize,
    pub component: CharacterIdentity,
    pub default_clip: ClipReference,
    pub clips: Vec<ClipReference>,
    pub trailing_bytes: u64,
}
#[derive(Debug, Serialize)]
pub struct ClipAudit {
    pub animation_slot: usize,
    pub expected_sdk_name: &'static str,
    pub observed_name_matches: Option<bool>,
    pub source: CharacterIdentity,
    pub evidence: Option<animation::AnimationAudit>,
    pub blocker: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct CharacterAudit {
    pub schema: u32,
    pub sdk_revision: &'static str,
    pub source_version: &'static str,
    pub selection: &'static str,
    pub resource_path: &'static str,
    pub sources: Vec<crate::cache::SourceFile>,
    pub sources_verified_unchanged: bool,
    pub nodes: Vec<BoneNode>,
    pub skins: Vec<SkinBinding>,
    pub animations: Vec<AnimationInput>,
    pub clips: Vec<ClipAudit>,
    pub blockers: Vec<String>,
    pub space: &'static str,
    pub payload_source_bytes: u64,
    pub hashed_object_bytes: u64,
}
#[derive(Debug, Serialize)]
pub struct CharacterMeshPreflightAudit {
    pub schema: u32,
    pub layout_provenance: &'static str,
    /// Preserved C008 projection/report semantics; new raw facts live alongside it.
    pub character: CharacterAudit,
    pub mesh_preflights: Vec<preflight::DecodedMeshPreflight>,
    pub preflight_source_bytes: u64,
}
fn scene_limits() -> SceneReadLimits {
    SceneReadLimits {
        maximum_string_bytes: 1024,
        maximum_game_object_components: 64,
        maximum_transform_children: 256,
        maximum_reference_bytes: 16 * 1024,
    }
}
fn class(r: &Reader<'_>, k: Key) -> ImportResult<i32> {
    let (f, o) = r.bundle.locate(k)?;
    Ok(r.bundle.collection.serialized_files()[f].file.objects[o].class_id)
}
fn checked_scene(r: &mut Reader<'_>, k: Key, expected: i32) -> ImportResult<(usize, usize)> {
    let (f, o) = r.bundle.locate(k)?;
    let header = &r.bundle.collection.serialized_files()[f].file.objects[o];
    if header.class_id != expected || header.byte_size > 64 * 1024 {
        return Err("Character scene class/64KiB object budget before I/O".into());
    }
    r.identity(k)?;
    r.bundle.locate(k)
}
fn resolve(r: &Reader<'_>, file: usize, ptr: ObjectReference) -> ImportResult<Key> {
    r.bundle.reference(file, ptr)
}
fn clip_reference(
    r: &mut Reader<'_>,
    file: usize,
    p: ObjectReference,
    ordinal: usize,
) -> ClipReference {
    let result = if p.path_id == 0 {
        Err("authored_null".into())
    } else {
        resolve(r, file, p)
            .and_then(|k| r.identity(k))
            .and_then(|id| {
                if id.class_id == 74 {
                    Ok(id)
                } else {
                    Err("Clip reference has wrong class".into())
                }
            })
    };
    let (target, diagnostic) = match result {
        Ok(id) => (Some(id), None),
        Err(e) => (None, Some(e)),
    };
    ClipReference {
        ordinal,
        raw_file_id: p.file_id,
        raw_path_id: p.path_id.to_string(),
        target,
        diagnostic,
    }
}
fn key_by_id(r: &Reader<'_>, id: &CharacterIdentity) -> ImportResult<Key> {
    let f = r
        .bundle
        .collection
        .serialized_files()
        .iter()
        .position(|f| f.path == id.serialized_file)
        .ok_or("Missing serialized file identity")?;
    Ok((f, id.path_id.parse::<i64>().map_err(text_error)?))
}
fn build(r: &mut Reader<'_>) -> ImportResult<CharacterAudit> {
    let root = r.bundle.container(RESOURCE_PATH, 1)?;
    let mut queue: VecDeque<QueuedNode> = VecDeque::from([(root, None, 0usize, 0usize, None)]);
    let mut visited = BTreeSet::new();
    let mut nodes: Vec<BoneNode> = Vec::new();
    let mut node_components = Vec::new();
    let mut transform_keys = BTreeMap::new();
    while let Some((go, parent, ordinal, depth, expected_transform)) = queue.pop_front() {
        if nodes.len() >= 256 || depth > 64 || !visited.insert(go) {
            return Err("Character node/depth/cycle budget".into());
        }
        let (f, o) = checked_scene(r, go, 1)?;
        let object = read_game_object(
            &r.bundle.collection.serialized_files()[f].file,
            o,
            scene_limits(),
        )
        .map_err(text_error)?;
        let mut keys = Vec::new();
        let mut unique = BTreeSet::new();
        for component in object.components {
            let key = resolve(r, f, component.component)?;
            if !unique.insert(key) {
                return Err("Duplicate source component identity".into());
            }
            keys.push(key);
        }
        let transforms: Vec<_> = keys
            .iter()
            .copied()
            .filter(|k| class(r, *k) == Ok(4))
            .collect();
        if transforms.len() != 1 {
            return Err("GameObject must have exactly one resolved Transform".into());
        }
        let tk = transforms[0];
        let (tf, to) = checked_scene(r, tk, 4)?;
        if expected_transform.is_some_and(|expected| expected != tk) {
            return Err(
                "Parent ordered child Transform differs from GameObject attached Transform".into(),
            );
        }
        let t = read_transform(
            &r.bundle.collection.serialized_files()[tf].file,
            to,
            scene_limits(),
        )
        .map_err(text_error)?;
        if resolve(r, tf, t.component.game_object)? != go {
            return Err("Transform owner does not join source GameObject".into());
        }
        if let Some(p) = parent {
            let parent_node: &BoneNode = &nodes[p];
            if t.father.path_id == 0
                || resolve(r, tf, t.father)? != key_by_id(r, &parent_node.transform)?
            {
                return Err("Child Transform father mismatch".into());
            }
        } else if t.father.path_id != 0 {
            return Err("Selected prefab root has external authored parent".into());
        }
        let index = nodes.len();
        if let Some(p) = parent {
            nodes[p].children.push(index);
        }
        if queue
            .len()
            .checked_add(t.children.len())
            .is_none_or(|n| n + nodes.len() + 1 > 256)
        {
            return Err("Node budget before child queue expansion".into());
        }
        for (child_ordinal, child) in t.children.iter().enumerate() {
            let child_key = resolve(r, tf, *child)?;
            let (cf, co) = checked_scene(r, child_key, 4)?;
            let ct = read_transform(
                &r.bundle.collection.serialized_files()[cf].file,
                co,
                scene_limits(),
            )
            .map_err(text_error)?;
            queue.push_back((
                resolve(r, cf, ct.component.game_object)?,
                Some(index),
                child_ordinal,
                depth + 1,
                Some(child_key),
            ));
        }
        transform_keys.insert(tk, index);
        nodes.push(BoneNode {
            game_object: r.identity(go)?,
            transform: r.identity(tk)?,
            name: object.name,
            parent,
            child_ordinal: ordinal,
            children: vec![],
            local_position: [t.local_position.x, t.local_position.y, t.local_position.z],
            local_rotation_xyzw: [
                t.local_rotation.x,
                t.local_rotation.y,
                t.local_rotation.z,
                t.local_rotation.w,
            ],
            local_scale: [t.local_scale.x, t.local_scale.y, t.local_scale.z],
        });
        node_components.push(keys);
    }
    validate_hierarchy(&nodes)?;
    let thirds: Vec<_> = nodes[0]
        .children
        .iter()
        .copied()
        .filter(|&i| nodes[i].name == "Third")
        .collect();
    if thirds.len() != 1 {
        return Err("Selection requires unique root-direct Third".into());
    }
    let third = thirds[0];
    for model in ["Model_0", "Model_1"] {
        let matches: Vec<_> = nodes[third]
            .children
            .iter()
            .copied()
            .filter(|&i| nodes[i].name == model)
            .collect();
        if matches.len() != 1
            || node_components[matches[0]]
                .iter()
                .filter(|&&k| class(r, k) == Ok(137))
                .count()
                != 1
        {
            return Err(format!(
                "Selection requires unique direct Third/{model} and one SkinnedMeshRenderer"
            ));
        }
    }
    if node_components[third]
        .iter()
        .filter(|&&k| class(r, k) == Ok(111))
        .count()
        != 1
    {
        return Err("Selection requires one Third legacy Animation component".into());
    }
    let mut skins = Vec::new();
    let mut animations = Vec::new();
    let mut blockers = Vec::new();
    for (node, keys) in node_components.iter().enumerate() {
        for &k in keys {
            match class(r, k)? {
                137 if nodes[node].name == "Model_0" || nodes[node].name == "Model_1" => {
                    // Only the SDK-selected Third body pair, never first-person clothes overrides.
                    if nodes[node].parent != Some(third) {
                        continue;
                    }
                    if skins.len() >= 2 {
                        return Err("Selection exceeds two skinned meshes".into());
                    }
                    let (f, o) = checked_scene(r, k, 137)?;
                    let renderer = read_skinned_mesh_renderer(
                        &r.bundle.collection.serialized_files()[f].file,
                        o,
                        RendererReadLimits {
                            maximum_object_bytes: 64 * 1024,
                            maximum_materials: 32,
                            maximum_bones: 256,
                            maximum_blend_shape_weights: 256,
                            maximum_reference_bytes: 16 * 1024,
                        },
                    )
                    .map_err(text_error)?;
                    if resolve(r, f, renderer.renderer.component.game_object)?
                        != key_by_id(r, &nodes[node].game_object)?
                    {
                        return Err("Skinned renderer owner mismatch".into());
                    }
                    let mesh_key = resolve(r, f, renderer.mesh)?;
                    let mesh = r.identity(mesh_key)?;
                    if mesh.class_id != 43 {
                        return Err("Skin mesh class mismatch".into());
                    }
                    let mut palette = Vec::new();
                    for p in renderer.bones {
                        let bone = resolve(r, f, p)?;
                        palette.push(
                            *transform_keys
                                .get(&bone)
                                .ok_or("Bone palette Transform is outside selected source graph")?,
                        );
                    }
                    let mut root_bone = None;
                    let root_bone_status = match r.tree(k).and_then(|t| {
                        surfaces::field_unique(&t, "m_RootBone")?
                            .ok_or_else(|| "Missing m_RootBone".to_string())
                            .and_then(surfaces::raw_pointer)
                    }) {
                        Ok(p) if p.path_id == 0 => "authored_null".into(),
                        Ok(p) => match resolve(r, f, p).and_then(|key| {
                            transform_keys
                                .get(&key)
                                .copied()
                                .ok_or_else(|| "RootBone outside graph".to_string())
                        }) {
                            Ok(i) => {
                                root_bone = Some(i);
                                "resolved".into()
                            }
                            Err(e) => format!("unresolved: {e}"),
                        },
                        Err(e) => format!(
                            "unavailable: {e}; typed renderer prefix omits rootBone; not inferred from palette"
                        ),
                    };
                    let (evidence, mut blocker) = match read_skin(r, mesh_key) {
                        Ok(e) => (Some(e), None),
                        Err(e) => (None, Some(e)),
                    };
                    if let Some(e) = &evidence
                        && let Err(error) = validate_palette_join(
                            &palette,
                            nodes.len(),
                            e.bind_pose_count,
                            e.skin.as_ref().map(|s| s.bone_indices.as_slice()),
                        )
                    {
                        blocker = Some(error);
                    }
                    skins.push(SkinBinding {
                        node,
                        renderer: r.identity(k)?,
                        mesh,
                        bone_palette: palette,
                        root_bone,
                        root_bone_status,
                        renderer_trailing_bytes: renderer.trailing_bytes,
                        evidence,
                        blocker,
                    });
                }
                111 if node == third => {
                    let (f, o) = checked_scene(r, k, 111)?;
                    let a = read_legacy_animation_component(
                        &r.bundle.collection.serialized_files()[f].file,
                        o,
                        AnimationComponentReadLimits {
                            maximum_object_bytes: 64 * 1024,
                            maximum_string_bytes: 1024,
                            maximum_clips: 256,
                            maximum_reference_bytes: 4096,
                        },
                    )
                    .map_err(text_error)?;
                    if resolve(r, f, a.behaviour.component.game_object)?
                        != key_by_id(r, &nodes[node].game_object)?
                    {
                        return Err("Animation component owner mismatch".into());
                    }
                    let default_clip = clip_reference(r, f, a.default_clip, 0);
                    let clips = a
                        .clips
                        .iter()
                        .enumerate()
                        .map(|(i, p)| clip_reference(r, f, *p, i))
                        .collect();
                    animations.push(AnimationInput {
                        node,
                        component: r.identity(k)?,
                        default_clip,
                        clips,
                        trailing_bytes: a.trailing_bytes,
                    });
                }
                95 => {
                    let (f, o) = checked_scene(r, k, 95)?;
                    let _a = read_animator(
                        &r.bundle.collection.serialized_files()[f].file,
                        o,
                        scene_limits(),
                    )
                    .map_err(text_error)?;
                    blockers.push(format!(
                        "Mecanim Animator at node{node} present; outside legacy first slice"
                    ));
                }
                _ => {}
            }
        }
    }
    if skins.len() != 2 {
        blockers.push("SDK Third/Model_0+Model_1 pair not fully found".into());
    }
    let mut clips = Vec::new();
    let mut selected = BTreeSet::new();
    for a in &animations {
        if a.node == third {
            for c in a.clips.iter().filter(|c| [0, 3].contains(&c.ordinal)) {
                if let Some(source) = &c.target
                    && selected.insert((source.serialized_file.clone(), source.path_id.clone()))
                {
                    if clips.len() >= 2 {
                        return Err("Clip selection exceeds2".into());
                    }
                    let key = key_by_id(r, source)?;
                    let (evidence, blocker) = match read_clip(r, key) {
                        Ok(e) => (Some(e), None),
                        Err(e) => (None, Some(e)),
                    };
                    let expected_sdk_name = if c.ordinal == 0 {
                        "Idle_Stand"
                    } else {
                        "Move_Walk"
                    };
                    let observed_name_matches = evidence
                        .as_ref()
                        .and_then(|e| e.name.value.as_ref().map(|name| name == expected_sdk_name));
                    if observed_name_matches != Some(true) {
                        blockers.push(format!(
                            "Animation slot{} does not confirm SDK name {expected_sdk_name}",
                            c.ordinal
                        ));
                    }
                    if evidence.as_ref().and_then(|e| e.legacy.value) != Some(true) {
                        blockers.push(format!(
                            "Animation slot{} legacy flag is not confirmed true",
                            c.ordinal
                        ));
                    }
                    clips.push(ClipAudit {
                        animation_slot: c.ordinal,
                        expected_sdk_name,
                        observed_name_matches,
                        source: source.clone(),
                        evidence,
                        blocker,
                    });
                }
            }
        }
    }
    if clips.len() != 2 {
        blockers.push("Two Third animation inputs not resolved".into());
    }
    for s in &skins {
        if let Some(b) = &s.blocker {
            blockers.push(format!("Skin node{}: {b}", s.node));
        }
        if let Some(e) = &s.evidence
            && e.status != skin::SkinStatus::Validated
        {
            blockers.push(format!(
                "Skin node{} status {:?}: {:?}",
                s.node, e.status, e.diagnostics
            ));
        }
        if s.root_bone_status != "resolved" {
            blockers.push(format!(
                "Skin node{} rootBone {}",
                s.node, s.root_bone_status
            ));
        }
    }
    for c in &clips {
        if let Some(b) = &c.blocker {
            blockers.push(format!("Clip {}: {b}", c.source.path_id));
        }
        if c.evidence.as_ref().is_some_and(|e| {
            e.decode_status == animation::AnimationDecodeStatus::UnsupportedCompressedData
        }) {
            blockers.push(format!(
                "Clip {} packed/muscle/streamed inputs are metadata-only; no animation evaluation",
                c.source.path_id
            ));
        }
    }
    Ok(CharacterAudit {
        schema: 1,
        sdk_revision: "c8f74c43e229e0510f246b17c0650c050ae0d203",
        source_version: "installed-version-unverified",
        selection: "SDK remote Player_Client: Third/Model_0, Third/Model_1; authored Animation111 slots0Idle_Stand/3Move_Walk",
        resource_path: RESOURCE_PATH,
        sources: vec![],
        sources_verified_unchanged: false,
        nodes,
        skins,
        animations,
        clips,
        blockers,
        space: "Raw Unity local TRS and mesh bind space; no Z reflection, pose evaluation or runtime reparenting applied",
        payload_source_bytes: r.tree_bytes,
        hashed_object_bytes: r.hashed_bytes,
    })
}
/// A valid mesh is insufficient when its renderer palette has a different size.
pub fn validate_palette_join(
    palette: &[usize],
    nodes: usize,
    bind_poses: Option<usize>,
    indices: Option<&[i64]>,
) -> ImportResult<()> {
    if palette.is_empty() || palette.len() > 256 || palette.iter().any(|&p| p >= nodes) {
        return Err("Invalid renderer palette Transform joins".into());
    }
    if bind_poses != Some(palette.len()) {
        return Err("Bind pose count differs from renderer bone palette".into());
    }
    if indices.is_some_and(|indices| {
        indices
            .iter()
            .any(|&i| i < 0 || usize::try_from(i).is_err() || i as usize >= palette.len())
    }) {
        return Err("Bone indices do not join renderer palette".into());
    }
    Ok(())
}
/// Audits at most two original body meshes and two authored clip slots. No files are modified.
pub fn audit_original_character(root: &Path, scratch: &Path) -> ImportResult<CharacterAudit> {
    Ok(audit_original_character_preflight(root, scratch)?.character)
}
pub fn audit_original_character_preflight(
    root: &Path,
    scratch: &Path,
) -> ImportResult<CharacterMeshPreflightAudit> {
    Ok(audit_with_companion(root, scratch, false)?.0)
}
pub(super) fn audit_character_bindings(
    root: &Path,
    scratch: &Path,
) -> ImportResult<root_bone::CharacterBindingsAudit> {
    let (original, companion) = audit_with_companion(root, scratch, true)?;
    Ok(root_bone::CharacterBindingsAudit {
        schema: 1,
        original,
        root_bones: companion.ok_or("Requested rootBone companion missing")?,
    })
}
fn audit_with_companion(
    root: &Path,
    scratch: &Path,
    include_bindings: bool,
) -> ImportResult<(
    CharacterMeshPreflightAudit,
    Option<root_bone::RootBoneAudit>,
)> {
    let root = crate::source_io::plain_directory(root)?;
    let scratch = crate::source_io::plain_directory(scratch)?;
    if crate::source_io::within(&scratch, &root) {
        return Err("Scratch must be outside source installation".into());
    }
    let mut before = Vec::new();
    for &p in SOURCE_FILES {
        before.push(crate::source_io::fingerprint(&root, p, 128 * 1024 * 1024)?);
    }
    let source = open_resources(&root, &scratch, &before)?;
    let mut r = Reader::new(&source.bundle);
    let mut audit = build(&mut r)?;
    // Independent reader/counters; legacy projection and preflight are frozen.
    let companion = include_bindings
        .then(|| root_bone::build(&source.bundle, &audit, &root, &scratch))
        .transpose()?;
    for (p, expected) in SOURCE_FILES.iter().zip(&before) {
        let after = crate::source_io::fingerprint(&root, p, 128 * 1024 * 1024)?;
        if after.bytes != expected.bytes || after.sha256 != expected.sha256 {
            return Err("Character source changed during audit".into());
        }
    }
    audit.sources = before;
    audit.sources_verified_unchanged = true;
    serde_json::to_writer_pretty(&mut CountReport(0), &audit).map_err(text_error)?;
    let report = CharacterMeshPreflightAudit {
        schema: 1,
        layout_provenance: MESH_LAYOUT_PROVENANCE,
        character: audit,
        mesh_preflights: r.raw_preflights.into_values().collect(),
        preflight_source_bytes: r.raw_source_bytes,
    };
    serde_json::to_writer_pretty(&mut CountReport(0), &report).map_err(text_error)?;
    Ok((report, companion))
}
/// New C011 admission is deliberately separate from every accepted entrypoint:
/// BOTH class74 sources pass layout/selection/SHA before legacy build can read
/// any selected clip numerics. Existing C008/C009/C010 sequence is unchanged.
pub(super) fn audit_character_curves(
    root: &Path,
    scratch: &Path,
) -> curves::CurveResult<curves::CharacterCurvesImport> {
    use curves::CurveError;
    let root = crate::source_io::plain_directory(root).map_err(CurveError::Invalid)?;
    let scratch = crate::source_io::plain_directory(scratch).map_err(CurveError::Invalid)?;
    if crate::source_io::within(&scratch, &root) {
        return Err(CurveError::Invalid(
            "Scratch must be outside source installation".into(),
        ));
    }
    let mut before = Vec::new();
    for &path in SOURCE_FILES {
        before.push(
            crate::source_io::fingerprint(&root, path, 128 * 1024 * 1024)
                .map_err(CurveError::Invalid)?,
        );
    }
    let source = open_resources(&root, &scratch, &before).map_err(CurveError::Invalid)?;
    let admission = curves::preflight(&source.bundle, &root, &scratch)?;
    let mut r = Reader::new(&source.bundle);
    let mut audit = build(&mut r).map_err(CurveError::Invalid)?;
    let captured = curves::capture(&source.bundle, &audit, admission)?;
    let root_bones =
        root_bone::build(&source.bundle, &audit, &root, &scratch).map_err(CurveError::Invalid)?;
    curves::verify_reference_unchanged(&root, &captured)?;
    for (path, expected) in SOURCE_FILES.iter().zip(&before) {
        let after = crate::source_io::fingerprint(&root, path, 128 * 1024 * 1024)
            .map_err(CurveError::Invalid)?;
        if after.bytes != expected.bytes || after.sha256 != expected.sha256 {
            return Err(CurveError::Invalid(
                "Character source changed during ordinary key capture".into(),
            ));
        }
    }
    audit.sources = before;
    audit.sources_verified_unchanged = true;
    serde_json::to_writer_pretty(&mut CountReport(0), &audit)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    let original = CharacterMeshPreflightAudit {
        schema: 1,
        layout_provenance: MESH_LAYOUT_PROVENANCE,
        character: audit,
        mesh_preflights: r.raw_preflights.into_values().collect(),
        preflight_source_bytes: r.raw_source_bytes,
    };
    serde_json::to_writer_pretty(&mut CountReport(0), &original)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    curves::finish(
        root_bone::CharacterBindingsAudit {
            schema: 1,
            original,
            root_bones,
        },
        captured,
    )
}
/// CONTENT012 companion assembly. Every numeric reader shares the same private
/// FrozenSource; old entrypoints and their accepted reports remain unchanged.
pub(super) fn audit_character_geometry(
    root: &Path,
    scratch: &Path,
) -> geometry::GeometryResult<geometry::CharacterGeometryImport> {
    audit_geometry_with(root, scratch, |_, _, _| Ok(())).map(|(geometry, ())| geometry)
}
pub(super) fn audit_character_appearance(
    root: &Path,
    scratch: &Path,
) -> appearance::AppearanceResult<appearance::SourceCharacterAppearance> {
    let (geometry, capture) = audit_geometry_with(root, scratch, appearance::capture)?;
    appearance::finish(geometry, capture)
}
/// Private SAME-FrozenSource extension point; the no-op C012 path preserves its
/// original checks/reads/counters. C013 verifies sources again after its pass.
fn audit_geometry_with<T>(
    root: &Path,
    scratch: &Path,
    companion: impl FnOnce(
        &BundleReader,
        &geometry::CharacterGeometryImport,
        &Path,
    ) -> geometry::GeometryResult<T>,
) -> geometry::GeometryResult<(geometry::CharacterGeometryImport, T)> {
    use geometry::GeometryError;
    let root = crate::source_io::plain_directory(root).map_err(GeometryError::Invalid)?;
    let scratch = crate::source_io::plain_directory(scratch).map_err(GeometryError::Invalid)?;
    if crate::source_io::within(&scratch, &root) {
        return Err(GeometryError::Invalid(
            "Scratch must be outside source installation".into(),
        ));
    }
    let mut before = Vec::new();
    for &path in SOURCE_FILES {
        before.push(
            crate::source_io::fingerprint(&root, path, 128 * 1024 * 1024)
                .map_err(GeometryError::Invalid)?,
        );
    }
    let source = open_resources(&root, &scratch, &before).map_err(GeometryError::Invalid)?;
    let admission = curves::preflight(&source.bundle, &root, &scratch)?;
    let mut reader = Reader::new(&source.bundle);
    let mut audit = build(&mut reader).map_err(GeometryError::Invalid)?;
    let keys = curves::capture(&source.bundle, &audit, admission)?;
    let root_bones = root_bone::build(&source.bundle, &audit, &root, &scratch)
        .map_err(GeometryError::Invalid)?;
    let original = CharacterMeshPreflightAudit {
        schema: 1,
        layout_provenance: MESH_LAYOUT_PROVENANCE,
        character: audit,
        mesh_preflights: reader.raw_preflights.into_values().collect(),
        preflight_source_bytes: reader.raw_source_bytes,
    };
    let geometry = geometry::source::capture(&source.bundle, &original, &root_bones)?;
    curves::verify_reference_unchanged(&root, &keys)?;
    for (path, expected) in SOURCE_FILES.iter().zip(&before) {
        let after = crate::source_io::fingerprint(&root, path, 128 * 1024 * 1024)
            .map_err(GeometryError::Invalid)?;
        if after.bytes != expected.bytes || after.sha256 != expected.sha256 {
            return Err(GeometryError::Invalid(
                "Character source changed during geometry capture".into(),
            ));
        }
    }
    audit = original.character;
    audit.sources = before;
    audit.sources_verified_unchanged = true;
    serde_json::to_writer_pretty(&mut CountReport(0), &audit)
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    let original = CharacterMeshPreflightAudit {
        character: audit,
        ..original
    };
    serde_json::to_writer_pretty(&mut CountReport(0), &original)
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    let legacy = curves::finish(
        root_bone::CharacterBindingsAudit {
            schema: 1,
            original,
            root_bones,
        },
        keys,
    )?;
    let geometry = geometry::source::finish(legacy, geometry)?;
    let extra = companion(&source.bundle, &geometry, &root)?;
    Ok((geometry, extra))
}
pub fn write_original_character_preflight(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> ImportResult<CharacterMeshPreflightAudit> {
    let root = crate::source_io::plain_directory(root)?;
    let output = crate::source_io::checked_output(&root, output)?;
    let report = audit_original_character_preflight(&root, scratch)?;
    crate::source_io::save_json_new(&report, &root, &output, MAX_REPORT)?;
    Ok(report)
}
pub fn write_original_character_audit(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> ImportResult<CharacterAudit> {
    let root = crate::source_io::plain_directory(root)?;
    let output = crate::source_io::checked_output(&root, output)?;
    let audit = audit_original_character(&root, scratch)?;
    crate::source_io::save_json_new(&audit, &root, &output, MAX_REPORT)?;
    Ok(audit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_size_is_checked_in_addition_to_mesh_validity() {
        assert!(validate_palette_join(&[0, 1], 2, Some(3), Some(&[2])).is_err());
        assert!(validate_palette_join(&[0, 1], 2, Some(2), Some(&[0, 1])).is_ok());
    }
    #[test]
    fn palette_transform_and_vertex_indices_must_resolve() {
        assert!(validate_palette_join(&[0, 2], 2, Some(2), None).is_err());
        assert!(validate_palette_join(&[0], 1, Some(1), Some(&[-1])).is_err());
        assert!(validate_palette_join(&[0], 1, None, None).is_err());
    }
}
