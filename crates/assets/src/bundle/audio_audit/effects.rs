//! Bounded authored AudioSource inventory for the selected Bones effect prefab.
//! No component is executed and no active/disabled source is filtered out.
use super::*;
use std::collections::BTreeSet;

const MAX_EFFECT_GAME_OBJECTS: usize = 128;
const MAX_EFFECT_COMPONENTS: usize = 1024;

#[derive(Debug, Serialize)]
pub struct EffectAudio {
    pub requested_path: String,
    pub source: Identity,
    pub audio_sources: Vec<EffectAudioSource>,
    pub authoring_only: bool,
}

#[derive(Debug, Serialize)]
pub struct EffectAudioSource {
    pub source: Identity,
    pub game_object: Identity,
    pub clip: ClipLink,
    pub enabled: bool,
    pub play_on_awake: bool,
    pub game_object_active_self: bool,
    /// Conjunction of authored ancestor m_IsActive flags, not runtime state.
    pub game_object_active_in_prefab: bool,
}

trait EffectObjects {
    fn resolve(&self, source_file: usize, pointer: ObjectReference) -> ImportResult<Key>;
    fn class_id(&self, key: Key) -> ImportResult<i32>;
    fn identity(&self, key: Key) -> ImportResult<Identity>;
    fn tree(&self, key: Key) -> ImportResult<TypeValue>;
}

impl EffectObjects for BundleReader {
    fn resolve(&self, source_file: usize, pointer: ObjectReference) -> ImportResult<Key> {
        self.audio_reference(source_file, pointer)
    }
    fn class_id(&self, key: Key) -> ImportResult<i32> {
        let (file, object) = self.locate(key)?;
        Ok(self.collection.serialized_files()[file].file.objects[object].class_id)
    }
    fn identity(&self, key: Key) -> ImportResult<Identity> {
        self.audio_identity(key)
    }
    fn tree(&self, key: Key) -> ImportResult<TypeValue> {
        self.audio_tree(key)
    }
}

fn enabled(tree: &TypeValue) -> ImportResult<bool> {
    // Behaviour.m_Enabled can use UInt8 rather than a bool type-tree value.
    // Accept only exact Boolean/0/1 encodings, never an arbitrary truthy value.
    match unique(tree, "m_Enabled")? {
        TypeValue::Boolean(value) => Ok(*value),
        TypeValue::Unsigned(0) | TypeValue::Signed(0) => Ok(false),
        TypeValue::Unsigned(1) | TypeValue::Signed(1) => Ok(true),
        _ => Err("Invalid AudioSource m_Enabled flag".into()),
    }
}

fn pointer_array(
    tree: &TypeValue,
    field: &str,
    components: bool,
) -> ImportResult<Vec<ObjectReference>> {
    let TypeValue::Array(values) = unique(tree, field)? else {
        return Err(format!("Effect field {field} must be an array"));
    };
    if values.len() > MAX_EFFECT_GAME_OBJECTS {
        return Err(format!("Effect field {field} exceeds128 entries"));
    }
    values
        .iter()
        .map(|value| {
            audio_pointer(if components {
                unique(value, "component")?
            } else {
                value
            })
        })
        .collect()
}

fn owner(objects: &impl EffectObjects, key: Key, tree: &TypeValue) -> ImportResult<Key> {
    objects.resolve(key.0, audio_pointer(unique(tree, "m_GameObject")?)?)
}

fn clip_link(
    objects: &impl EffectObjects,
    source: Key,
    tree: &TypeValue,
    ordinal: usize,
) -> ImportResult<ClipLink> {
    // Exact, case-sensitive serialized field; no aliases or recursive search.
    let pointer = audio_pointer(unique(tree, "m_audioClip")?)?;
    let resolved = if pointer.is_null() {
        Err("Explicit null AudioClip reference".into())
    } else {
        objects
            .resolve(source.0, pointer)
            .and_then(|key| objects.identity(key))
    };
    let (target, diagnostic) = match resolved {
        Ok(identity) if identity.class_id == 83 => (Some(identity), None),
        Ok(_) => (
            None,
            Some("Effect reference does not identify AudioClip class83".into()),
        ),
        Err(error) => (None, Some(error)),
    };
    Ok(ClipLink {
        ordinal,
        file_id: pointer.file_id,
        path_id: pointer.path_id.to_string(),
        status: if pointer.is_null() {
            "authored_null"
        } else if diagnostic.is_some() {
            "unresolved"
        } else {
            "resolved"
        },
        target,
        diagnostic: if pointer.is_null() { None } else { diagnostic },
    })
}

enum Pending {
    Root(Key),
    Transform(Key),
}

fn inventory(objects: &impl EffectObjects, path: &str, root: Key) -> ImportResult<EffectAudio> {
    let source = objects.identity(root)?;
    if source.class_id != 1 {
        return Err("Effect container does not identify GameObject class1".into());
    }
    let mut pending = vec![(Pending::Root(root), true)];
    let mut game_objects = BTreeSet::new();
    let mut hierarchy_transforms = BTreeSet::new();
    let mut component_keys = BTreeSet::new();
    let mut component_count = 0usize;
    let mut audio_sources = Vec::new();
    while let Some((entry, ancestors_active)) = pending.pop() {
        let (key, mut preloaded_transform) = match entry {
            Pending::Root(key) => (key, None),
            Pending::Transform(transform) => {
                if objects.class_id(transform)? != 4 {
                    return Err("Effect child reference does not identify Transform class4".into());
                }
                let tree = objects.tree(transform)?;
                (owner(objects, transform, &tree)?, Some((transform, tree)))
            }
        };
        if game_objects.len() >= MAX_EFFECT_GAME_OBJECTS {
            return Err("Effect exceeds128 GameObjects".into());
        }
        if !game_objects.insert(key) {
            return Err("Effect hierarchy cycle or repeated GameObject ownership".into());
        }
        let game_object = objects.identity(key)?;
        if game_object.class_id != 1 {
            return Err("Effect Transform owner does not identify GameObject class1".into());
        }
        let tree = objects.tree(key)?;
        let active_self = boolean(&tree, "m_IsActive")?;
        let active_in_prefab = ancestors_active && active_self;
        let components = pointer_array(&tree, "m_Component", true)?;
        component_count = component_count
            .checked_add(components.len())
            .filter(|count| *count <= MAX_EFFECT_COMPONENTS)
            .ok_or("Effect exceeds1024 total components")?;
        let expected_transform = preloaded_transform.as_ref().map(|(key, _)| *key);
        let mut transform = None;
        for pointer in components {
            let component = objects.resolve(key.0, pointer)?;
            if !component_keys.insert(component) {
                return Err("Effect contains duplicate/shared component ownership".into());
            }
            match objects.class_id(component)? {
                4 => {
                    if transform.is_some() {
                        return Err("Effect GameObject has multiple Transforms".into());
                    }
                    if expected_transform.is_some_and(|expected| expected != component) {
                        return Err(
                            "Effect child Transform differs from its GameObject component".into(),
                        );
                    }
                    let tree = match preloaded_transform.take() {
                        Some((_, tree)) => tree,
                        None => objects.tree(component)?,
                    };
                    if owner(objects, component, &tree)? != key {
                        return Err("Effect Transform m_GameObject ownership mismatch".into());
                    }
                    if expected_transform.is_none() && !hierarchy_transforms.insert(component) {
                        return Err("Effect hierarchy cycle or repeated Transform".into());
                    }
                    transform = Some((component, tree));
                }
                82 => {
                    let source = objects.identity(component)?;
                    let tree = objects.tree(component)?;
                    if owner(objects, component, &tree)? != key {
                        return Err("Effect AudioSource m_GameObject ownership mismatch".into());
                    }
                    audio_sources.push(EffectAudioSource {
                        source,
                        game_object: game_object.clone(),
                        clip: clip_link(objects, component, &tree, audio_sources.len())?,
                        enabled: enabled(&tree)?,
                        play_on_awake: boolean(&tree, "m_PlayOnAwake")?,
                        game_object_active_self: active_self,
                        game_object_active_in_prefab: active_in_prefab,
                    });
                }
                _ => {}
            }
        }
        let (transform_key, transform_tree) =
            transform.ok_or("Effect GameObject has no Transform")?;
        let children = pointer_array(&transform_tree, "m_Children", false)?;
        let mut resolved_children = Vec::with_capacity(children.len());
        for pointer in children {
            let child = objects.resolve(transform_key.0, pointer)?;
            if hierarchy_transforms.len() >= MAX_EFFECT_GAME_OBJECTS {
                return Err("Effect exceeds128 hierarchy Transforms/GameObjects".into());
            }
            if !hierarchy_transforms.insert(child) {
                return Err("Effect hierarchy cycle or repeated Transform".into());
            }
            resolved_children.push(child);
        }
        // Reverse stack insertion preserves authored m_Children/component order.
        for child in resolved_children.into_iter().rev() {
            pending.push((Pending::Transform(child), active_in_prefab));
        }
    }
    Ok(EffectAudio {
        requested_path: path.into(),
        source,
        audio_sources,
        authoring_only: true,
    })
}

impl BundleReader {
    pub(crate) fn movement_effect_audio(&self, path: &str) -> ImportResult<EffectAudio> {
        safe_path(path)?;
        inventory(self, path, self.container(path, 1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use unity_rs_core::type_tree::TypeField;

    #[derive(Default)]
    struct Fixture(BTreeMap<Key, (i32, TypeValue)>);
    impl EffectObjects for Fixture {
        fn resolve(&self, file: usize, pointer: ObjectReference) -> ImportResult<Key> {
            let key = (file, pointer.path_id);
            if pointer.file_id != 0 || pointer.is_null() || !self.0.contains_key(&key) {
                return Err("Unresolved fixture reference".into());
            }
            Ok(key)
        }
        fn class_id(&self, key: Key) -> ImportResult<i32> {
            self.0
                .get(&key)
                .map(|object| object.0)
                .ok_or("Missing fixture object".into())
        }
        fn identity(&self, key: Key) -> ImportResult<Identity> {
            Ok(Identity {
                serialized_file: "fixture".into(),
                path_id: key.1.to_string(),
                class_id: self.class_id(key)?,
                object_bytes: 0,
                object_sha256: "synthetic-test-only".into(),
            })
        }
        fn tree(&self, key: Key) -> ImportResult<TypeValue> {
            self.0
                .get(&key)
                .map(|object| object.1.clone())
                .ok_or("Missing fixture object".into())
        }
    }
    fn object(fields: Vec<(&str, TypeValue)>) -> TypeValue {
        TypeValue::Object(
            fields
                .into_iter()
                .map(|(name, value)| TypeField {
                    name: name.into(),
                    value,
                })
                .collect(),
        )
    }
    fn pointer(id: i64) -> TypeValue {
        object(vec![
            ("m_FileID", TypeValue::Signed(0)),
            ("m_PathID", TypeValue::Signed(id)),
        ])
    }
    fn game_object(components: &[i64], active: bool) -> TypeValue {
        object(vec![
            ("m_IsActive", TypeValue::Boolean(active)),
            (
                "m_Component",
                TypeValue::Array(
                    components
                        .iter()
                        .map(|id| object(vec![("component", pointer(*id))]))
                        .collect(),
                ),
            ),
        ])
    }
    fn transform(owner: i64, children: &[i64]) -> TypeValue {
        object(vec![
            ("m_GameObject", pointer(owner)),
            (
                "m_Children",
                TypeValue::Array(children.iter().map(|id| pointer(*id)).collect()),
            ),
        ])
    }
    fn audio_source(owner: i64, clip: i64, enabled: u64) -> TypeValue {
        object(vec![
            ("m_GameObject", pointer(owner)),
            ("m_Enabled", TypeValue::Unsigned(enabled)),
            ("m_PlayOnAwake", TypeValue::Boolean(false)),
            ("m_audioClip", pointer(clip)),
        ])
    }
    fn fixture() -> Fixture {
        Fixture(BTreeMap::from([
            ((0, 1), (1, game_object(&[2, 3], false))),
            ((0, 2), (4, transform(1, &[5]))),
            ((0, 3), (82, audio_source(1, 9, 1))),
            ((0, 4), (1, game_object(&[5, 6, 7, 8], true))),
            ((0, 5), (4, transform(4, &[]))),
            ((0, 6), (82, audio_source(4, 9, 0))),
            ((0, 7), (82, audio_source(4, 0, 1))),
            ((0, 8), (82, audio_source(4, 10, 1))),
            ((0, 9), (83, object(vec![]))),
        ]))
    }

    #[test]
    fn authored_states_duplicate_slots_null_and_missing_clips_are_distinct() {
        let effect = inventory(&fixture(), "Effect.prefab", (0, 1)).unwrap();
        assert!(effect.authoring_only);
        assert_eq!(effect.audio_sources.len(), 4);
        for (ordinal, source) in effect.audio_sources.iter().enumerate() {
            assert_eq!(source.clip.ordinal, ordinal);
            assert!(!source.game_object_active_in_prefab);
            assert!(!source.play_on_awake);
        }
        assert!(!effect.audio_sources[0].game_object_active_self);
        assert!(effect.audio_sources[1].game_object_active_self);
        assert!(!effect.audio_sources[1].enabled);
        assert_eq!(
            effect.audio_sources[0]
                .clip
                .target
                .as_ref()
                .unwrap()
                .path_id,
            "9"
        );
        assert_eq!(
            effect.audio_sources[1]
                .clip
                .target
                .as_ref()
                .unwrap()
                .path_id,
            "9"
        );
        assert_eq!(effect.audio_sources[2].clip.status, "authored_null");
        assert!(effect.audio_sources[2].clip.diagnostic.is_none());
        assert_eq!(effect.audio_sources[3].clip.status, "unresolved");
        assert!(effect.audio_sources[3].clip.diagnostic.is_some());
    }

    #[test]
    fn cyclic_shared_or_inconsistent_hierarchies_fail_closed() {
        let mut cycle = fixture();
        cycle.0.insert((0, 5), (4, transform(4, &[2])));
        assert!(
            inventory(&cycle, "Effect.prefab", (0, 1))
                .unwrap_err()
                .contains("cycle")
        );
        let mut shared = fixture();
        shared.0.insert((0, 1), (1, game_object(&[2, 3, 3], true)));
        assert!(
            inventory(&shared, "Effect.prefab", (0, 1))
                .unwrap_err()
                .contains("component ownership")
        );
        let mut owner_mismatch = fixture();
        owner_mismatch.0.insert((0, 6), (82, audio_source(1, 9, 1)));
        assert!(
            inventory(&owner_mismatch, "Effect.prefab", (0, 1))
                .unwrap_err()
                .contains("ownership mismatch")
        );
    }

    #[test]
    fn exact_audio_fields_and_class_are_required() {
        let mut wrong_class = fixture();
        wrong_class.0.insert((0, 9), (28, object(vec![])));
        let report = inventory(&wrong_class, "Effect.prefab", (0, 1)).unwrap();
        assert_eq!(report.audio_sources[0].clip.status, "unresolved");
        let mut wrong_case = fixture();
        let mut tree = audio_source(1, 9, 1);
        if let TypeValue::Object(fields) = &mut tree {
            fields
                .iter_mut()
                .find(|field| field.name == "m_audioClip")
                .unwrap()
                .name = "m_AudioClip".into();
        }
        wrong_case.0.insert((0, 3), (82, tree));
        assert!(
            inventory(&wrong_case, "Effect.prefab", (0, 1))
                .unwrap_err()
                .contains("m_audioClip")
        );
        assert!(enabled(&audio_source(1, 9, 2)).is_err());
    }

    #[test]
    fn hierarchy_and_cumulative_component_budgets_are_enforced() {
        let mut broad = fixture();
        let children: Vec<i64> = (100..228).collect();
        broad.0.insert((0, 2), (4, transform(1, &children)));
        for child in children {
            broad
                .0
                .insert((0, child), (4, transform(child + 1000, &[])));
        }
        assert!(
            inventory(&broad, "Effect.prefab", (0, 1))
                .unwrap_err()
                .contains("exceeds128")
        );

        let mut many = Fixture::default();
        let children: Vec<i64> = (1..9).map(|i| i * 1000 + 1).collect();
        for index in 0..9 {
            let base = index * 1000;
            let components: Vec<i64> = (1..129).map(|offset| base + offset).collect();
            many.0
                .insert((0, base + 200), (1, game_object(&components, true)));
            many.0.insert(
                (0, base + 1),
                (
                    4,
                    transform(base + 200, if index == 0 { &children } else { &[] }),
                ),
            );
            for component in components.into_iter().skip(1) {
                many.0.insert((0, component), (114, object(vec![])));
            }
        }
        assert!(
            inventory(&many, "Effect.prefab", (0, 200))
                .unwrap_err()
                .contains("1024 total components")
        );
    }
}
