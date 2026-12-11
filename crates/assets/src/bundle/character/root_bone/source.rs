//! Source adapter for the separate CONTENT-010 companion. Legacy skin fields
//! and mesh decoder guards deliberately remain in their accepted modules.
use super::*;
use joins::{RootBoneJoinInput, TransformResolution};
use unity_rs_core::renderer::read_skinned_mesh_renderer;

const REFERENCE_PATH: &str = "Bundles/core.masterbundle";
const REFERENCE_SIZE: u64 = 117_317_144;
const REFERENCE_SHA: &str = "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf";

#[derive(Debug, Serialize)]
pub struct RootBoneAudit {
    pub schema: u32,
    pub graph_fingerprint: String,
    pub layout: Option<LayoutReference>,
    pub bindings: Vec<RendererRootBone>,
    pub companion_hashed_object_bytes: u64,
    pub companion_payload_bytes: u64,
    pub limitations: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct LayoutReference {
    pub source: crate::cache::SourceFile,
    pub sources_verified_unchanged: bool,
    pub serialized_file: String,
    pub witness_path_id: String,
    pub unity_version: String,
    pub serialized_version: u32,
    pub endianness: u8,
    pub target_platform: i32,
    pub old_type_hash: String,
    pub node_count: usize,
    pub fingerprint: String,
}
#[derive(Debug, Serialize)]
pub struct RendererRootBone {
    pub renderer: CharacterIdentity,
    pub raw: Option<tail::TailEvidence>,
    pub join: joins::RootBoneJoin,
    pub diagnostic: Option<String>,
}

fn scene_limits() -> SceneReadLimits {
    SceneReadLimits {
        maximum_string_bytes: 1024,
        maximum_game_object_components: 64,
        maximum_transform_children: 256,
        maximum_reference_bytes: 16 * 1024,
    }
}
fn key_by_identity(r: &Reader<'_>, identity: &CharacterIdentity) -> ImportResult<Key> {
    let file = r
        .bundle
        .collection
        .serialized_files()
        .iter()
        .position(|f| f.path == identity.serialized_file)
        .ok_or("rootBone source file not loaded")?;
    Ok((file, identity.path_id.parse::<i64>().map_err(text_error)?))
}
fn checked_scene(r: &mut Reader<'_>, key: Key, class: i32) -> ImportResult<(usize, usize)> {
    let (f, o) = r.bundle.locate(key)?;
    let object = &r.bundle.collection.serialized_files()[f].file.objects[o];
    if object.class_id != class || object.byte_size > 64 * 1024 {
        return Err(format!(
            "rootBone expected class{class}/64KiB before scene I/O; actual class{} size{}",
            object.class_id, object.byte_size
        ));
    }
    charge_before_read(
        &mut r.tree_bytes,
        object.byte_size,
        64 * 1024,
        1024 * 1024,
        || Ok(()),
    )?;
    r.identity(key)?;
    Ok((f, o))
}
fn owner_has_component(r: &mut Reader<'_>, owner: Key, component: Key) -> ImportResult<()> {
    let (f, o) = checked_scene(r, owner, 1)?;
    let game_object = read_game_object(
        &r.bundle.collection.serialized_files()[f].file,
        o,
        scene_limits(),
    )
    .map_err(text_error)?;
    let mut keys = BTreeSet::new();
    for candidate in game_object.components {
        if !keys.insert(r.bundle.reference(f, candidate.component)?) {
            return Err("Duplicate source owner component identity".into());
        }
    }
    if !keys.contains(&component) {
        return Err("Source owner component list does not contain exact component identity".into());
    }
    Ok(())
}
fn transform_identity(r: &mut Reader<'_>, key: Key) -> ImportResult<CharacterIdentity> {
    checked_scene(r, key, 4)?;
    r.identity(key)
}
struct TargetLinks {
    transform: CharacterIdentity,
    owner: CharacterIdentity,
    parent: Option<CharacterIdentity>,
    children: Vec<CharacterIdentity>,
}
fn target_links(
    r: &mut Reader<'_>,
    renderer_file: usize,
    ptr: ObjectReference,
) -> ImportResult<TargetLinks> {
    let key = r.bundle.reference(renderer_file, ptr)?;
    let (f, o) = checked_scene(r, key, 4)?;
    let transform = read_transform(
        &r.bundle.collection.serialized_files()[f].file,
        o,
        scene_limits(),
    )
    .map_err(text_error)?;
    let owner = r.bundle.reference(f, transform.component.game_object)?;
    owner_has_component(r, owner, key)?;
    let parent = if transform.father.path_id == 0 {
        None
    } else {
        Some(transform_identity(
            r,
            r.bundle.reference(f, transform.father)?,
        )?)
    };
    // The core reader checks child count/reference bytes before reserving.
    let mut children = Vec::new();
    children
        .try_reserve_exact(transform.children.len())
        .map_err(text_error)?;
    for ptr in transform.children {
        children.push(transform_identity(r, r.bundle.reference(f, ptr)?)?);
    }
    Ok(TargetLinks {
        transform: r.identity(key)?,
        owner: r.identity(owner)?,
        parent,
        children,
    })
}

fn context<'a>(
    file: &'a SerializedFile,
    object_index: usize,
    expected: &'a CharacterIdentity,
    proof: &'a tail::LayoutProof,
) -> ImportResult<tail::TailContext<'a>> {
    let object = file
        .objects
        .get(object_index)
        .ok_or("Missing renderer object metadata")?;
    let serialized_type = object
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or("Missing renderer serialized type context")?;
    Ok(tail::TailContext {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: object.class_id,
        serialized_type_class_id: serialized_type.class_id,
        old_type_hash: serialized_type.old_type_hash,
        is_stripped_type: serialized_type.is_stripped_type,
        script_type_index: serialized_type.script_type_index,
        script_id: serialized_type.script_id,
        type_tree_enabled: file.type_tree_enabled,
        object_byte_start: object.byte_start,
        object_bytes: object.byte_size,
        expected_sha256: &expected.object_sha256,
        layout_proof: proof,
    })
}

fn layout_reference(
    root: &Path,
    scratch: &Path,
) -> ImportResult<(tail::LayoutProof, LayoutReference)> {
    // Exact container provenance is checked before opening the existing bounded
    // decompressor. No numeric mesh/animation decoder is called for this bridge.
    let source = crate::source_io::fingerprint(root, REFERENCE_PATH, REFERENCE_SIZE)?;
    if source.bytes != REFERENCE_SIZE || source.sha256 != REFERENCE_SHA {
        return Err(
            "Unsupported class137 layout reference: exact core.masterbundle SHA/size differs"
                .into(),
        );
    }
    let copied = snapshot(root, scratch, &source)?;
    let reference = BundleReader::open(copied.path(), scratch)?;
    let mut matched = None;
    for loaded in reference.collection.serialized_files() {
        for (index, object) in loaded.file.objects.iter().enumerate() {
            if object.class_id != 137 {
                continue;
            }
            let tree = loaded.file.object_type_tree(index).map_err(text_error)?;
            let proof = tail::verify_layout_tree(tree).map_err(text_error)?;
            let dummy = CharacterIdentity {
                serialized_file: loaded.path.clone(),
                path_id: object.path_id.to_string(),
                class_id: 137,
                object_bytes: object.byte_size,
                object_sha256: "0".repeat(64),
            };
            // Validate the reference class/script/version metadata as well as
            // its complete TypeTree. Object size is not a layout fingerprint.
            let ctx = context(&loaded.file, index, &dummy, &proof)?;
            tail::validate_context(ctx, tail::TailLimits::default()).map_err(text_error)?;
            matched = Some((
                proof,
                LayoutReference {
                    source: source.clone(),
                    sources_verified_unchanged: true,
                    serialized_file: loaded.path.clone(),
                    witness_path_id: object.path_id.to_string(),
                    unity_version: loaded.file.unity_version.full_version.clone(),
                    serialized_version: loaded.file.header.version.0,
                    endianness: loaded.file.header.endianness,
                    target_platform: loaded.file.target_platform,
                    old_type_hash: "3b77c18ac0a8bce8b69803db72f96b7f".into(),
                    node_count: tree.nodes.len(),
                    fingerprint: String::new(),
                },
            ));
            break;
        }
        if matched.is_some() {
            break;
        }
    }
    let after = crate::source_io::fingerprint(root, REFERENCE_PATH, REFERENCE_SIZE)?;
    if after.bytes != source.bytes || after.sha256 != source.sha256 {
        return Err("Layout reference source changed during audit".into());
    }
    let (proof, mut evidence) =
        matched.ok_or("Unsupported: no complete class137 reference TypeTree")?;
    evidence.fingerprint = proof.fingerprint().to_string();
    Ok((proof, evidence))
}

pub(super) fn build(
    bundle: &BundleReader,
    character: &CharacterAudit,
    root: &Path,
    scratch: &Path,
) -> ImportResult<RootBoneAudit> {
    if character.skins.len() > 2 {
        return Err("rootBone companion limit2 renderers".into());
    }
    let generation = joins::graph_fingerprint(&character.nodes).map_err(text_error)?;
    let reference = layout_reference(root, scratch);
    let layout_error = reference.as_ref().err().cloned();
    // Separate counters preserve every byte of the accepted C008/C009 reports.
    let mut reader = Reader::new(bundle);
    let mut bindings = Vec::new();
    let mut raw_bytes = 0;
    for skin in &character.skins {
        let attempted = reference.as_ref().map_err(Clone::clone).and_then(|(proof, _)| {
            let key = key_by_identity(&reader, &skin.renderer)?;
            let (f, o) = bundle.locate(key)?;
            let file = &bundle.collection.serialized_files()[f].file;
            let ctx = context(file, o, &skin.renderer, proof)?;
            let limits = tail::TailLimits::default();
            tail::validate_context(ctx, limits).map_err(text_error)?;
            if file.type_tree_enabled {
                let target_proof = tail::verify_layout_tree(file.object_type_tree(o).map_err(text_error)?).map_err(text_error)?;
                if target_proof.fingerprint() != proof.fingerprint() {
                    return Err("Unsupported renderer target TypeTree differs from verified reference".into());
                }
            }
            if reader.identity(key)? != skin.renderer { return Err("Renderer identity differs from the accepted immutable object".into()); }
            charge_before_read(&mut raw_bytes, ctx.object_bytes, 64 * 1024, 128 * 1024, || Ok(()))?;
            let prefix = read_skinned_mesh_renderer(file, o, RendererReadLimits { maximum_object_bytes: 64 * 1024, maximum_materials: 32, maximum_bones: 256, maximum_blend_shape_weights: 256, maximum_reference_bytes: 16 * 1024 }).map_err(text_error)?;
            if prefix.trailing_bytes != skin.renderer_trailing_bytes || prefix.bones.len() != skin.bone_palette.len() {
                return Err("Companion prefix differs from immutable legacy renderer/palette facts".into());
            }
            for (ptr, &node) in prefix.bones.iter().zip(&skin.bone_palette) {
                let expected = character.nodes.get(node).ok_or("Palette outside current graph")?;
                if transform_identity(&mut reader, bundle.reference(f, *ptr)?)? != expected.transform {
                    return Err("Companion source palette order/full identity differs from current graph".into());
                }
            }
            let (raw, join) = tail::read_bound_tail(ctx, tail::PrefixFacts { materials: prefix.renderer.materials.len() as u64, bones: prefix.bones.len() as u64, blend_shape_weights: prefix.blend_shape_weights.len() as u64, core_trailing_bytes: prefix.trailing_bytes }, limits, || {
                let capture = (|| {
                    let mut bytes = Vec::new();
                    let size = usize::try_from(ctx.object_bytes).map_err(text_error)?;
                    bytes.try_reserve_exact(size).map_err(text_error)?;
                    bytes.resize(size, 0);
                    file.object_region(o).map_err(text_error)?.cursor().read_exact(&mut bytes).map_err(text_error)?;
                    Ok(bytes)
                })();
                capture.map_err(tail::TailError::Invalid)
            }, |raw| Ok((|| {
                let owner_key = bundle.reference(f, prefix.renderer.component.game_object)?;
                owner_has_component(&mut reader, owner_key, key)?;
                let owner = reader.identity(owner_key)?;
                let target = if raw.root_bone.path_id == 0 { Err("Authored null source pointer".into()) }
                    else { target_links(&mut reader, f, ObjectReference { file_id: raw.root_bone.file_id, path_id: raw.root_bone.path_id }) };
                let resolution = match &target {
                    Ok(target) => TransformResolution::Resolved { transform: &target.transform, owner: &target.owner, parent: target.parent.as_ref(), ordered_children: &target.children, graph_fingerprint: &generation },
                    Err(diagnostic) => TransformResolution::Unresolved { diagnostic },
                };
                joins::validate_root_bone(&character.nodes, &generation, &skin.bone_palette, RootBoneJoinInput::Proven { renderer: &skin.renderer, renderer_node: skin.node, renderer_owner: &owner, raw_file_id: raw.root_bone.file_id, raw_path_id: raw.root_bone.path_id, resolution }).map_err(text_error)
            })())).map_err(text_error)?;
            // A failed graph join cannot erase successfully read raw fields.
            let diagnostic = join.as_ref().err().cloned();
            let join = match join {
                Ok(join) => join,
                Err(error) => joins::validate_root_bone(&character.nodes, &generation, &skin.bone_palette, RootBoneJoinInput::Unsupported { diagnostic: &error }).map_err(text_error)?,
            };
            Ok((raw, join, diagnostic))
        });
        let binding = match attempted {
            Ok((raw, join, diagnostic)) => RendererRootBone {
                renderer: skin.renderer.clone(),
                raw: Some(raw),
                join,
                diagnostic,
            },
            Err(error) => RendererRootBone {
                renderer: skin.renderer.clone(),
                raw: None,
                join: joins::validate_root_bone(
                    &character.nodes,
                    &generation,
                    &skin.bone_palette,
                    RootBoneJoinInput::Unsupported { diagnostic: &error },
                )
                .map_err(text_error)?,
                diagnostic: Some(error),
            },
        };
        bindings.push(binding);
    }
    let mut limitations = vec!["Source reference proof only; no native bind-space, pose evaluation, animation evaluation or runtime entity binding".into(), "C008 root_bone/root_bone_status and every legacy limitation remain byte-compatible; this companion is the new evidence".into(), "Node indices require this exact ordered source graph fingerprint; discard bindings on reload/change".into(), "Mesh exact-pin guards and C009 preflight remain required; source rootBone does not make unknown meshes supported".into()];
    if let Some(error) = layout_error {
        limitations.push(error);
    }
    let result = RootBoneAudit {
        schema: 1,
        graph_fingerprint: generation,
        layout: reference.ok().map(|(_, evidence)| evidence),
        bindings,
        companion_hashed_object_bytes: reader.hashed_bytes,
        companion_payload_bytes: raw_bytes,
        limitations,
    };
    // Serialize through a bounded sink before publishing retained metadata.
    serde_json::to_writer(&mut ReportCounter(0), &result).map_err(text_error)?;
    Ok(result)
}
struct ReportCounter(usize);
impl Write for ReportCounter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= 2 * 1024 * 1024)
            .ok_or_else(|| std::io::Error::other("rootBone companion metadata exceeds2MiB"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
