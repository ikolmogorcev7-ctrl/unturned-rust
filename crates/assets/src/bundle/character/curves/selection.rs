//! Metadata/reference admission before either legacy or C011 numeric clip parse.
use super::*;
use unity_rs_core::animation_component::{
    AnimationComponentReadLimits, read_legacy_animation_component,
};

const COMPONENT_PATH: i64 = 3480;
const COMPONENT_SHA: &str = "67cb6a4abb93088d40489a7f588e3385f2f4752dc48e15b76b6fa12f1141fe0e";

#[derive(Debug, Serialize)]
pub struct RawClipReference {
    pub file_id: i32,
    pub path_id: String,
}
impl From<ObjectReference> for RawClipReference {
    fn from(value: ObjectReference) -> Self {
        Self {
            file_id: value.file_id,
            path_id: value.path_id.to_string(),
        }
    }
}
#[derive(Debug, Serialize)]
pub struct SelectedClip {
    pub ordinal: usize,
    pub raw: RawClipReference,
    pub source: CharacterIdentity,
    #[serde(skip)]
    pub(super) key: Key,
}
#[derive(Debug, Serialize)]
pub struct AnimationSelection {
    pub component: CharacterIdentity,
    pub game_object: CharacterIdentity,
    pub transform: CharacterIdentity,
    pub component_owner: RawClipReference,
    pub enabled_raw: u8,
    pub default_clip: RawClipReference,
    pub list_count: usize,
    pub trailing_bytes: u64,
    pub clips: Vec<SelectedClip>,
}
pub(in crate::bundle::character) struct Admission {
    pub proof: layout::LayoutProof,
    pub layout: layout::LayoutReference,
    pub selection: AnimationSelection,
    pub gate: layout::GateBudget,
    pub metadata_hashed_object_bytes: u64,
    pub metadata_scene_read_bytes: u64,
}

fn invalid(message: impl Into<String>) -> CurveError {
    CurveError::Invalid(message.into())
}
fn scene_limits() -> SceneReadLimits {
    SceneReadLimits {
        maximum_string_bytes: 1024,
        maximum_game_object_components: 64,
        maximum_transform_children: 256,
        maximum_reference_bytes: 16 * 1024,
    }
}
fn checked_object(r: &Reader<'_>, key: Key, class: i32) -> CurveResult<(usize, usize)> {
    let (f, o) = r.bundle.locate(key).map_err(invalid)?;
    let file = &r.bundle.collection.serialized_files()[f].file;
    let header = &file.objects[o];
    if header.class_id != class {
        return Err(invalid(format!(
            "Expected source class{class}, actual class{}",
            header.class_id
        )));
    }
    if header.byte_size > 64 * 1024 {
        return Err(CurveError::Budget(
            "Source scene object exceeds64KiB before hash/read".into(),
        ));
    }
    let kind = header
        .serialized_type_index
        .and_then(|index| file.types.get(index))
        .ok_or_else(|| {
            CurveError::Unsupported("Missing source native scene serialized type context".into())
        })?;
    if kind.class_id != class
        || kind.is_stripped_type
        || kind.script_type_index != -1
        || kind.script_id.is_some()
    {
        return Err(CurveError::Unsupported(
            "Unverified native scene class/script/strip metadata before source read".into(),
        ));
    }
    Ok((f, o))
}
fn source_identity(r: &mut Reader<'_>, key: Key, class: i32) -> CurveResult<CharacterIdentity> {
    checked_object(r, key, class)?;
    r.identity(key).map_err(invalid)
}
fn scene_span(r: &mut Reader<'_>, key: Key, class: i32) -> CurveResult<(usize, usize)> {
    let (f, o) = checked_object(r, key, class)?;
    let size = r.bundle.collection.serialized_files()[f].file.objects[o].byte_size;
    charge_before_read(&mut r.tree_bytes, size, 64 * 1024, 1024 * 1024, || Ok(()))
        .map_err(CurveError::Budget)?;
    Ok((f, o))
}
fn game_object(r: &mut Reader<'_>, key: Key) -> CurveResult<unity_rs_core::scene::GameObject> {
    let (f, o) = scene_span(r, key, 1)?;
    read_game_object(
        &r.bundle.collection.serialized_files()[f].file,
        o,
        scene_limits(),
    )
    .map_err(|e| invalid(e.to_string()))
}
fn transform(r: &mut Reader<'_>, key: Key) -> CurveResult<unity_rs_core::scene::Transform> {
    let (f, o) = scene_span(r, key, 4)?;
    read_transform(
        &r.bundle.collection.serialized_files()[f].file,
        o,
        scene_limits(),
    )
    .map_err(|e| invalid(e.to_string()))
}
fn component_keys(
    r: &Reader<'_>,
    file: usize,
    object: &unity_rs_core::scene::GameObject,
) -> CurveResult<BTreeSet<Key>> {
    let mut keys = BTreeSet::new();
    for entry in &object.components {
        if !keys.insert(r.bundle.reference(file, entry.component).map_err(invalid)?) {
            return Err(invalid("Duplicate source GameObject component reference"));
        }
    }
    Ok(keys)
}
fn class_of(r: &Reader<'_>, key: Key) -> CurveResult<i32> {
    let (f, o) = r.bundle.locate(key).map_err(invalid)?;
    Ok(r.bundle.collection.serialized_files()[f].file.objects[o].class_id)
}
/// Same resource/unique direct Third selection as the accepted legacy importer,
/// proved using reference-only scene readers before build can reach clips.
/// This is not a second graph importer or a curve-target name lookup.
fn verify_resource_owner(
    r: &mut Reader<'_>,
    owner: Key,
    owner_transform: Key,
    component: Key,
) -> CurveResult<()> {
    let root = r
        .bundle
        .container("characters/player_client", 1)
        .map_err(invalid)?;
    let root_go = game_object(r, root)?;
    let root_keys = component_keys(r, root.0, &root_go)?;
    let mut transforms = root_keys
        .into_iter()
        .filter_map(|key| match class_of(r, key) {
            Ok(4) => Some(Ok(key)),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        });
    let root_transform = transforms
        .next()
        .ok_or_else(|| invalid("Resource root Transform missing"))??;
    if transforms.next().is_some() {
        return Err(invalid("Resource root has ambiguous Transform components"));
    }
    let root_tf = transform(r, root_transform)?;
    if r.bundle
        .reference(root_transform.0, root_tf.component.game_object)
        .map_err(invalid)?
        != root
        || root_tf.father.path_id != 0
    {
        return Err(invalid(
            "Selected resource root Transform owner/parent differs from accepted prefab scope",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut thirds = 0usize;
    let mut matched = false;
    for child in root_tf.children {
        let child_key = r
            .bundle
            .reference(root_transform.0, child)
            .map_err(invalid)?;
        if !seen.insert(child_key) {
            return Err(invalid("Duplicate resource-root child Transform"));
        }
        let child_tf = transform(r, child_key)?;
        let child_owner = r
            .bundle
            .reference(child_key.0, child_tf.component.game_object)
            .map_err(invalid)?;
        if r.bundle
            .reference(child_key.0, child_tf.father)
            .map_err(invalid)?
            != root_transform
        {
            return Err(invalid(
                "Resource-root direct child has a different authored father",
            ));
        }
        let child_go = game_object(r, child_owner)?;
        if child_go.name == "Third" {
            thirds += 1;
            matched = child_owner == owner && child_key == owner_transform;
            let members = component_keys(r, child_owner.0, &child_go)?;
            let mut attached_transform = None;
            let mut attached_animation = None;
            for key in members {
                match class_of(r, key)? {
                    4 if attached_transform.replace(key).is_some() => {
                        return Err(invalid("Selected Third has multiple Transform components"));
                    }
                    111 if attached_animation.replace(key).is_some() => {
                        return Err(invalid(
                            "Selected Third has multiple Animation111 components",
                        ));
                    }
                    _ => {}
                }
            }
            if attached_transform != Some(child_key) || attached_animation != Some(component) {
                return Err(invalid(
                    "Selected Third component membership differs from admitted Animation/Transform",
                ));
            }
        }
    }
    if thirds != 1 || !matched {
        return Err(invalid(
            "Animation111 owner is not the unique selected resource-root Third",
        ));
    }
    Ok(())
}

/// A pin is an admission restriction, never a mechanism for resolving a PPtr or
/// mapping a curve to a bone. Actual file/slot references choose the object.
pub(super) fn clip_pin(file: &str, path: i64, class: i32, size: u64) -> CurveResult<&'static str> {
    if class != 74 {
        return Err(invalid(
            "Selected animation slot points to a non-class74 object",
        ));
    }
    if size > 64 * 1024 {
        return Err(CurveError::Budget(
            "Selected clip exceeds64KiB before hash/read".into(),
        ));
    }
    if file != "resources.assets" {
        return Err(CurveError::Unsupported(
            "Selected source file is outside the two admitted original clips".into(),
        ));
    }
    match (path, size) {
        (1953, 43240) => Ok("8e446792fda63dc67f664b509abacd49cf0e95f20710c471b1b496d3fe8af7a8"),
        (1954, 37256) => Ok("98a988d4e69f92fd4d157fd71f4e78db3bd27d8c9b56e7b154c35ed5698b1a74"),
        _ => Err(CurveError::Unsupported(
            "Unknown original clip identity/size: exact admission pin required".into(),
        )),
    }
}

pub(super) fn context<'a>(
    file: &'a SerializedFile,
    index: usize,
    identity: &'a CharacterIdentity,
    proof: &'a layout::LayoutProof,
) -> CurveResult<layout::ClipContext<'a>> {
    let object = file
        .objects
        .get(index)
        .ok_or_else(|| invalid("Missing selected clip object metadata"))?;
    let kind = object
        .serialized_type_index
        .and_then(|i| file.types.get(i))
        .ok_or_else(|| invalid("Missing selected clip serialized type context"))?;
    Ok(layout::ClipContext {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: object.class_id,
        serialized_type_class_id: kind.class_id,
        old_type_hash: kind.old_type_hash,
        is_stripped_type: kind.is_stripped_type,
        script_type_index: kind.script_type_index,
        script_id: kind.script_id,
        type_tree_enabled: file.type_tree_enabled,
        object_byte_start: object.byte_start,
        object_bytes: object.byte_size,
        expected_sha256: &identity.object_sha256,
        layout_proof: proof,
    })
}
pub(super) fn verify_target_tree(
    file: &SerializedFile,
    index: usize,
    proof: &layout::LayoutProof,
) -> CurveResult<()> {
    if file.type_tree_enabled {
        let actual = layout::verify_layout_tree(
            file.object_type_tree(index)
                .map_err(|e| invalid(e.to_string()))?,
        )?;
        if actual.fingerprint() != proof.fingerprint() {
            return Err(CurveError::Unsupported(
                "Selected target TypeTree differs from verified class74 layout".into(),
            ));
        }
    }
    Ok(())
}

/// Resolve the actual authored list ordinals. This function intentionally has
/// no clip-name lookup or fallback. Null/missing/wrong-class candidates fail
/// before the caller can enter a numeric clip parser.
pub(super) fn resolve_slots(
    references: &[ObjectReference],
    mut resolve: impl FnMut(ObjectReference) -> CurveResult<SelectedClip>,
) -> CurveResult<Vec<SelectedClip>> {
    if references.len() > 64 {
        return Err(CurveError::Budget(
            "Animation source list exceeds64references".into(),
        ));
    }
    let mut pointers = [ObjectReference {
        file_id: 0,
        path_id: 0,
    }; 2];
    for (index, ordinal) in [0, 3].into_iter().enumerate() {
        let ptr = *references
            .get(ordinal)
            .ok_or_else(|| invalid("Missing selected Animation111 ordinal0/3"))?;
        if ptr.path_id == 0 {
            return Err(invalid(
                "Authored null in selected Animation111 ordinal; numeric parser not entered",
            ));
        }
        if ptr.file_id < 0 {
            return Err(invalid(
                "Selected clip has a negative source file-table index",
            ));
        }
        pointers[index] = ptr;
    }
    let mut result = Vec::new();
    result
        .try_reserve_exact(2)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    for (ordinal, ptr) in [0, 3].into_iter().zip(pointers) {
        let mut selected = resolve(ptr)?;
        if selected.source.class_id != 74 {
            return Err(invalid(
                "Selected Animation reference resolved to wrong class",
            ));
        }
        if selected.source.path_id != ptr.path_id.to_string() || selected.key.1 != ptr.path_id {
            return Err(invalid(
                "Resolved clip identity/key does not match the authored PPtr pathID",
            ));
        }
        if result
            .iter()
            .any(|previous: &SelectedClip| previous.source == selected.source)
        {
            return Err(invalid(
                "The two selected ordinals alias the same full source clip identity",
            ));
        }
        selected.ordinal = ordinal;
        selected.raw = ptr.into();
        result.push(selected);
    }
    Ok(result)
}

pub(super) fn preflight(
    bundle: &BundleReader,
    root: &Path,
    scratch: &Path,
) -> CurveResult<Admission> {
    // The returned proof owns only small metadata. The reference bundle and
    // spool have been dropped before legacy/numeric reads or the C010 bridge.
    let (proof, reference) = layout::load_original_layout(root, scratch)?;
    let file_index = bundle
        .collection
        .serialized_files()
        .iter()
        .position(|f| f.path == "resources.assets")
        .ok_or_else(|| invalid("resources.assets source not loaded"))?;
    let mut r = Reader::new(bundle);
    let component_key = (file_index, COMPONENT_PATH);
    let (f, o) = checked_object(&r, component_key, 111)?;
    let header = &bundle.collection.serialized_files()[f].file.objects[o];
    if header.byte_size != 380 {
        return Err(CurveError::Unsupported(
            "Animation111 exact380B admission pin differs".into(),
        ));
    }
    let component = r.identity(component_key).map_err(invalid)?;
    if component.object_sha256 != COMPONENT_SHA {
        return Err(invalid(
            "Animation111 source SHA differs before reference-only parser",
        ));
    }
    let parsed = read_legacy_animation_component(
        &bundle.collection.serialized_files()[f].file,
        o,
        AnimationComponentReadLimits {
            maximum_object_bytes: 64 * 1024,
            maximum_string_bytes: 1024,
            maximum_clips: 64,
            maximum_reference_bytes: 16 * 1024,
        },
    )
    .map_err(|e| invalid(e.to_string()))?;
    let owner_key = bundle
        .reference(f, parsed.behaviour.component.game_object)
        .map_err(invalid)?;
    let owner = game_object(&mut r, owner_key)?;
    let members = component_keys(&r, owner_key.0, &owner)?;
    let mut transforms = Vec::new();
    let mut animations = 0;
    for &key in &members {
        match class_of(&r, key)? {
            4 => transforms.push(key),
            111 => animations += 1,
            _ => {}
        }
    }
    if !members.contains(&component_key) || transforms.len() != 1 || animations != 1 {
        return Err(invalid(
            "Animation owner membership/exact attached Transform or single Animation111 is unresolved",
        ));
    }
    let transform_key = transforms[0];
    let owner_tf = transform(&mut r, transform_key)?;
    if bundle
        .reference(transform_key.0, owner_tf.component.game_object)
        .map_err(invalid)?
        != owner_key
    {
        return Err(invalid(
            "Animation owner Transform reverse source link differs",
        ));
    }
    verify_resource_owner(&mut r, owner_key, transform_key, component_key)?;
    let mut gate = layout::GateBudget::default();
    let clips = resolve_slots(&parsed.clips, |ptr| {
        let key = bundle.reference(f, ptr).map_err(invalid)?;
        let (cf, co) = bundle.locate(key).map_err(invalid)?;
        let loaded = &bundle.collection.serialized_files()[cf];
        let object = &loaded.file.objects[co];
        let expected = clip_pin(
            &loaded.path,
            object.path_id,
            object.class_id,
            object.byte_size,
        )?;
        let identity = CharacterIdentity {
            serialized_file: loaded.path.clone(),
            path_id: object.path_id.to_string(),
            class_id: object.class_id,
            object_bytes: object.byte_size,
            object_sha256: expected.into(),
        };
        verify_target_tree(&loaded.file, co, &proof)?;
        let ctx = context(&loaded.file, co, &identity, &proof)?;
        let region = loaded
            .file
            .object_region(co)
            .map_err(|e| invalid(e.to_string()))?;
        layout::read_bound_clip(
            ctx,
            &region,
            layout::GateLimits::default(),
            &mut gate,
            || Ok(()),
        )?;
        Ok(SelectedClip {
            ordinal: 0,
            raw: ptr.into(),
            source: identity,
            key,
        })
    })?;
    Ok(Admission {
        proof,
        layout: reference,
        selection: AnimationSelection {
            component,
            game_object: source_identity(&mut r, owner_key, 1)?,
            transform: source_identity(&mut r, transform_key, 4)?,
            component_owner: parsed.behaviour.component.game_object.into(),
            enabled_raw: parsed.behaviour.enabled,
            default_clip: parsed.default_clip.into(),
            list_count: parsed.clips.len(),
            trailing_bytes: parsed.trailing_bytes,
            clips,
        },
        gate,
        metadata_hashed_object_bytes: r.hashed_bytes,
        metadata_scene_read_bytes: r.tree_bytes,
    })
}

pub(super) fn validate_source_join(
    nodes: &[hierarchy::BoneNode],
    animation: &super::super::import::AnimationInput,
    selected: &AnimationSelection,
) -> CurveResult<usize> {
    if nodes.is_empty()
        || nodes.len() > 256
        || selected.clips.len() != 2
        || animation.clips.len() > 64
    {
        return Err(CurveError::Budget(
            "Animation selection graph/list/count bounds before joins".into(),
        ));
    }
    let owner = nodes
        .get(animation.node)
        .ok_or_else(|| invalid("Animation owner outside current source graph"))?;
    if selected.component.class_id != 111
        || animation.component != selected.component
        || selected.game_object.class_id != 1
        || selected.transform.class_id != 4
        || owner.game_object != selected.game_object
        || owner.transform != selected.transform
    {
        return Err(invalid(
            "Full Animation component/owner identity/hash/size differs from current graph",
        ));
    }
    if selected.component_owner.file_id < 0
        || selected.component_owner.path_id != selected.game_object.path_id
        || (selected.component_owner.file_id == 0
            && selected.component.serialized_file != selected.game_object.serialized_file)
        || selected.list_count != animation.clips.len()
        || selected.trailing_bytes != animation.trailing_bytes
        || selected.default_clip.file_id != animation.default_clip.raw_file_id
        || selected.default_clip.path_id != animation.default_clip.raw_path_id
    {
        return Err(invalid(
            "Animation owner/default/list/trailing source facts differ after graph build",
        ));
    }
    for (expected, ordinal) in selected.clips.iter().zip([0, 3]) {
        let actual = animation
            .clips
            .get(ordinal)
            .ok_or_else(|| invalid("Current Animation list lacks selected ordinal"))?;
        if expected.ordinal != ordinal
            || actual.ordinal != ordinal
            || actual.raw_file_id != expected.raw.file_id
            || actual.raw_path_id != expected.raw.path_id
            || actual.target.as_ref() != Some(&expected.source)
            || actual.diagnostic.is_some()
            || expected.source.class_id != 74
            || expected.raw.file_id < 0
            || expected.raw.path_id == "0"
            || expected.raw.path_id != expected.source.path_id
            || (expected.raw.file_id == 0
                && expected.source.serialized_file != selected.component.serialized_file)
        {
            return Err(invalid(
                "Selected clip ordinal/raw PPtr/full source identity join differs after graph build",
            ));
        }
    }
    Ok(animation.node)
}

#[cfg(test)]
mod tests;
