//! Synthetic metadata only: exercise the production builder without Unity files.
use super::*;
use sha2::{Digest, Sha256};
use surfaces::{
    ColliderMaterial, MaterialStatus,
    query::{
        ActivityNode, ColliderQuery, HierarchyActivity, HierarchyStatus, ReferenceStatus,
        SourceLink,
    },
    tags::{TagName, TagNameStatus},
};
use unity_rs_core::type_tree::TypeField;

const ROOT: Key = (0, 1);
const TRANSFORM: Key = (0, 2);
const COLLIDER: Key = (0, 3);
const RENDERER: Key = (0, 5);

#[derive(Clone, Copy)]
enum Fault {
    Data,
    Budget,
}
#[derive(Clone)]
struct Item {
    class: i32,
    tree: TypeValue,
    object_fault: Option<Fault>,
    tree_fault: Option<Fault>,
}
#[derive(Clone, Default)]
struct MockSource {
    items: BTreeMap<Key, Item>,
    external: BTreeMap<(usize, i32), usize>,
    object_reads: Vec<Key>,
    tree_reads: Vec<Key>,
    resolutions: Vec<(usize, i32, i64)>,
    hashed: BTreeSet<Key>,
    hash_limit: Option<u64>,
}
impl MockSource {
    fn insert(&mut self, key: Key, class: i32, tree: TypeValue) {
        self.items.insert(
            key,
            Item {
                class,
                tree,
                object_fault: None,
                tree_fault: None,
            },
        );
    }
    fn identity(&self, key: Key) -> WitnessObject {
        let item = &self.items[&key];
        // Distinct deterministic fixture fingerprints, never real asset bytes.
        let digest = Sha256::digest(format!("synthetic:{key:?}:{}:{:?}", item.class, item.tree));
        WitnessObject {
            serialized_file: format!("CAB-fixture-{}", key.0),
            path_id: key.1.to_string(),
            class_id: item.class,
            object_bytes: 128,
            object_sha256: Some(format!("{digest:x}")),
            status: WitnessStatus::Resolved,
            diagnostic: None,
        }
    }
    fn surface_object(&self, key: Key) -> SurfaceObject {
        let object = self.identity(key);
        SurfaceObject {
            serialized_file: object.serialized_file,
            path_id: object.path_id,
            class_id: object.class_id,
            object_bytes: object.object_bytes,
            object_sha256: object.object_sha256.expect("synthetic hash"),
        }
    }
    fn set(&mut self, key: Key, name: &str, value: TypeValue) {
        let TypeValue::Object(fields) = &mut self.items.get_mut(&key).expect("fixture item").tree
        else {
            panic!("fixture object");
        };
        fields.retain(|field| field.name != name);
        fields.push(TypeField {
            name: name.into(),
            value,
        });
    }
    fn remove(&mut self, key: Key, name: &str) {
        let TypeValue::Object(fields) = &mut self.items.get_mut(&key).expect("fixture item").tree
        else {
            panic!("fixture object");
        };
        fields.retain(|field| field.name != name);
    }
    fn duplicate(&mut self, key: Key, name: &str) {
        let TypeValue::Object(fields) = &mut self.items.get_mut(&key).expect("fixture item").tree
        else {
            panic!("fixture object");
        };
        let duplicate = fields
            .iter()
            .find(|field| field.name == name)
            .expect("fixture field")
            .clone();
        fields.push(duplicate);
    }
}
fn failure(fault: Fault) -> ReadError {
    match fault {
        Fault::Data => ReadError::Data("synthetic source data unavailable".into()),
        Fault::Budget => ReadError::Budget("synthetic source budget exceeded before read".into()),
    }
}
impl WitnessSource for MockSource {
    fn object(&mut self, key: Key) -> ReadResult<WitnessObject> {
        self.object_reads.push(key);
        let item = self
            .items
            .get(&key)
            .ok_or_else(|| ReadError::Data("missing fixture object".into()))?;
        if let Some(fault) = item.object_fault {
            return Err(failure(fault));
        }
        if !self.hashed.contains(&key) {
            let next = (self.hashed.len() as u64 + 1) * 128;
            if self.hash_limit.is_some_and(|limit| next > limit) {
                return Err(ReadError::Budget(
                    "synthetic hash budget exceeded before hash".into(),
                ));
            }
            self.hashed.insert(key);
        }
        Ok(self.identity(key))
    }
    fn tree(&mut self, key: Key) -> ReadResult<TypeValue> {
        self.tree_reads.push(key);
        let item = self
            .items
            .get(&key)
            .ok_or_else(|| ReadError::Data("missing fixture tree".into()))?;
        if let Some(fault) = item.tree_fault {
            return Err(failure(fault));
        }
        Ok(item.tree.clone())
    }
    fn resolve(&mut self, source: usize, pointer: ObjectReference) -> ImportResult<Key> {
        self.resolutions
            .push((source, pointer.file_id, pointer.path_id));
        if pointer.file_id < 0 || pointer.path_id == 0 {
            return Err("invalid fixture pointer".into());
        }
        let file = if pointer.file_id == 0 {
            source
        } else {
            *self
                .external
                .get(&(source, pointer.file_id))
                .ok_or("missing fixture external file")?
        };
        let key = (file, pointer.path_id);
        self.items
            .contains_key(&key)
            .then_some(key)
            .ok_or_else(|| "missing fixture target".into())
    }
    fn hashed_bytes(&self) -> u64 {
        self.hashed.len() as u64 * 128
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
fn pointer(file: i32, path: i64) -> TypeValue {
    object(vec![
        ("m_FileID", TypeValue::Signed(i64::from(file))),
        ("m_PathID", TypeValue::Signed(path)),
    ])
}
fn components(values: &[(i32, i64)]) -> TypeValue {
    TypeValue::Array(
        values
            .iter()
            .map(|(file, path)| object(vec![("component", pointer(*file, *path))]))
            .collect(),
    )
}
fn game_object(name: &str, active: bool, entries: &[(i32, i64)]) -> TypeValue {
    object(vec![
        ("m_Name", TypeValue::String(name.into())),
        ("m_IsActive", TypeValue::Boolean(active)),
        ("m_Layer", TypeValue::Signed(15)),
        ("m_Tag", TypeValue::Unsigned(20006)),
        ("m_Component", components(entries)),
    ])
}
fn transform(owner: i64, parent: i64, children: &[i64]) -> TypeValue {
    object(vec![
        ("m_GameObject", pointer(0, owner)),
        ("m_Father", pointer(0, parent)),
        (
            "m_Children",
            TypeValue::Array(children.iter().map(|path| pointer(0, *path)).collect()),
        ),
    ])
}
fn fixture() -> MockSource {
    let mut source = MockSource::default();
    source.insert(
        ROOT,
        1,
        game_object("Root", true, &[(0, 2), (0, 3), (0, 5)]),
    );
    source.insert(TRANSFORM, 4, transform(1, 0, &[]));
    source.insert(COLLIDER, 65, object(vec![("m_GameObject", pointer(0, 1))]));
    source.insert(RENDERER, 23, object(vec![("m_GameObject", pointer(0, 1))]));
    source
}
fn child(source: &mut MockSource, go: i64, tf: i64, name: &str, active: bool) {
    source.insert((0, go), 1, game_object(name, active, &[(0, tf)]));
    source.insert((0, tf), 4, transform(go, 2, &[]));
}
fn present<T>(value: T) -> SourceFact<T> {
    SourceFact {
        status: FactStatus::Present,
        raw: None,
        value: Some(value),
        diagnostic: None,
    }
}
fn source_link(source: &MockSource, target: Option<Key>) -> SourceLink {
    SourceLink {
        raw: Some(RawMaterialPointer {
            file_id: 0,
            path_id: target.map_or(0, |key| key.1).to_string(),
        }),
        status: if target.is_some() {
            ReferenceStatus::Resolved
        } else {
            ReferenceStatus::AuthoredNull
        },
        target: target.map(|key| source.surface_object(key)),
        diagnostic: None,
    }
}
fn companions(
    source: &MockSource,
    collider: Key,
    chain: &[(Key, Key)],
    ordinal: usize,
) -> (ColliderSurface, ColliderQueryRecord) {
    let collider = source.surface_object(collider);
    let collision = CollisionRange::Box { ordinal };
    let surface = ColliderSurface {
        collider: collider.clone(),
        collision: collision.clone(),
        material: ColliderMaterial {
            raw: Some(RawMaterialPointer {
                file_id: 0,
                path_id: "0".into(),
            }),
            status: MaterialStatus::AuthoredNull,
            target: None,
            name: None,
            diagnostic: None,
        },
    };
    let query = ColliderQueryRecord {
        collider,
        collision,
        query: ColliderQuery {
            owner: source_link(source, Some(chain[0].0)),
            owner_matches_traversed_game_object: Some(true),
            layer: present(15),
            tag_id: present(20006),
            tag_name: TagName {
                status: TagNameStatus::Unavailable,
                name: None,
                diagnostic: Some("fixture has no tag catalog".into()),
            },
            is_trigger: present(false),
            enabled: present(true),
            hierarchy: HierarchyActivity {
                owner_to_root: chain
                    .iter()
                    .enumerate()
                    .map(|(index, (go, tf))| ActivityNode {
                        game_object: source.surface_object(*go),
                        active_self: present(true),
                        transform: source_link(source, Some(*tf)),
                        parent_transform: Some(source_link(
                            source,
                            chain.get(index + 1).map(|pair| pair.1),
                        )),
                    })
                    .collect(),
                status: HierarchyStatus::CompleteToPrefabRoot,
                authored_active_in_prefab: Some(true),
                diagnostic: None,
                inclusion_context: "synthetic authored source only",
            },
            block_collision_layer_member: Some(true),
        },
    };
    (surface, query)
}
fn build(source: &mut MockSource) -> PrefabRuntimeWitness {
    build_witness(source, ROOT, &[], &[], WitnessLimits::default()).expect("synthetic builder")
}
fn selected<'a>(witness: &'a PrefabRuntimeWitness, name: &str) -> &'a NameSelection {
    witness
        .named_links
        .iter()
        .find(|link| link.parent_node == 0 && link.name == name)
        .expect("root selector")
}

#[test]
fn complete_reciprocal_component_inventory_proves_source_rigidbody_absence() {
    let mut source = fixture();
    let (surface, query) = companions(&source, COLLIDER, &[(ROOT, TRANSFORM)], 0);
    let witness = build_witness(
        &mut source,
        ROOT,
        std::slice::from_ref(&surface),
        std::slice::from_ref(&query),
        WitnessLimits::default(),
    )
    .unwrap();
    let node = &witness.nodes[0];
    assert_eq!(node.components.status, WitnessStatus::Resolved);
    assert_eq!(
        node.components.rigidbody_presence,
        RigidbodyPresence::ConfirmedAbsent
    );
    assert_eq!(
        node.components
            .entries
            .iter()
            .map(|entry| entry.ordinal)
            .collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(
        node.components
            .entries
            .iter()
            .map(|entry| entry.component.target.as_ref().unwrap().class_id)
            .collect::<Vec<_>>(),
        vec![4, 65, 23]
    );
    assert!(
        node.components
            .entries
            .iter()
            .all(|entry| entry.owner_matches_node == Some(true))
    );
    assert_eq!(node.active_self.value, Some(true));
    assert_eq!(node.layer.value, Some(15));
    assert_eq!(node.tag_id.value, Some(20006));
    assert_eq!(witness.colliders[0].status, WitnessStatus::Resolved);
    assert_eq!(witness.colliders[0].owner_to_root, vec![0]);
    assert_eq!(witness.schema, 1);
    assert_eq!(
        witness.context,
        "authored_prefab_only_runtime_repairs_and_external_parent_not_applied"
    );
    validate_witness_links(&[surface], &[query], &witness).unwrap();
}

#[test]
fn rigidbody_external_owner_reverse_link_preserves_full_signed_path_id() {
    let mut source = fixture();
    let rb = (2, i64::MIN + 1);
    source.insert(rb, 54, object(vec![("m_GameObject", pointer(1, 1))]));
    source.external.insert((0, 2), 2);
    source.external.insert((2, 1), 0);
    source.set(
        ROOT,
        "m_Component",
        components(&[(0, 2), (0, 3), (0, 5), (2, rb.1)]),
    );
    let witness = build(&mut source);
    let inventory = &witness.nodes[0].components;
    assert_eq!(inventory.status, WitnessStatus::Resolved);
    assert_eq!(
        inventory.rigidbody_presence,
        RigidbodyPresence::ConfirmedPresent
    );
    assert_eq!(inventory.rigidbody_ordinals, vec![3]);
    let entry = &inventory.entries[3];
    assert_eq!(entry.component.raw.as_ref().unwrap().file_id, 2);
    assert_eq!(
        entry.component.raw.as_ref().unwrap().path_id,
        rb.1.to_string()
    );
    assert_eq!(
        entry.component.target.as_ref().unwrap().serialized_file,
        "CAB-fixture-2"
    );
    assert_eq!(entry.owner_matches_node, Some(true));
    assert_eq!(
        entry.owner.as_ref().unwrap().target.as_ref(),
        Some(&source.identity(ROOT))
    );
}

#[test]
fn unresolved_null_duplicate_or_noncomponent_entries_never_prove_absence() {
    for case in 0..9 {
        let mut source = fixture();
        let mut entries = vec![(0, 2), (0, 3), (0, 5)];
        match case {
            0 => entries.push((0, 90)),
            1 => entries.push((7, 90)),
            2 => {
                source.insert((0, 90), 999, object(vec![("m_GameObject", pointer(0, 1))]));
                entries.push((0, 90));
            }
            3 => {
                source.insert((0, 90), 21, object(vec![("m_GameObject", pointer(0, 1))]));
                entries.push((0, 90));
            }
            4 => source.items.get_mut(&RENDERER).unwrap().tree_fault = Some(Fault::Data),
            5 => source.items.get_mut(&RENDERER).unwrap().object_fault = Some(Fault::Data),
            6 => entries.push((0, 3)),
            7 => entries.push((-1, 90)),
            8 => entries.push((0, 0)),
            _ => unreachable!(),
        }
        source.set(ROOT, "m_Component", components(&entries));
        let witness = build(&mut source);
        let inventory = &witness.nodes[0].components;
        assert_ne!(inventory.status, WitnessStatus::Resolved, "case {case}");
        assert_eq!(
            inventory.rigidbody_presence,
            RigidbodyPresence::Unknown,
            "case {case}"
        );
        assert_eq!(inventory.entries.len(), entries.len(), "case {case}");
        if case == 2 || case == 3 {
            let entry = inventory.entries.last().unwrap();
            assert_eq!(
                entry.component.status,
                if case == 2 {
                    WitnessStatus::Unsupported
                } else {
                    WitnessStatus::WrongClass
                }
            );
            assert!(
                entry
                    .component
                    .target
                    .as_ref()
                    .unwrap()
                    .object_sha256
                    .is_some()
            );
            assert!(
                entry.owner.is_none(),
                "do not parse asset/unknown classes as components"
            );
            assert!(!source.tree_reads.contains(&(0, 90)));
        }
        if case == 6 {
            assert_eq!(inventory.status, WitnessStatus::Ambiguous);
        }
    }
}

#[test]
fn rigidbody_with_wrong_owner_is_retained_but_not_confirmed_present() {
    let mut source = fixture();
    child(&mut source, 10, 11, "Other", true);
    source.insert((0, 13), 54, object(vec![("m_GameObject", pointer(0, 10))]));
    source.set(
        ROOT,
        "m_Component",
        components(&[(0, 2), (0, 3), (0, 5), (0, 13)]),
    );
    let witness = build(&mut source);
    let inventory = &witness.nodes[0].components;
    assert_eq!(inventory.rigidbody_presence, RigidbodyPresence::Unknown);
    assert_eq!(inventory.rigidbody_ordinals, vec![3]);
    assert_eq!(inventory.entries[3].owner_matches_node, Some(false));
    assert_eq!(
        inventory.entries[3]
            .owner
            .as_ref()
            .unwrap()
            .target
            .as_ref()
            .unwrap()
            .path_id,
        "10"
    );
}

#[test]
fn whole_prefab_keeps_order_duplicate_names_and_inactive_children() {
    let mut source = fixture();
    child(&mut source, 10, 11, "Decal", false);
    child(&mut source, 20, 21, "Model_0", true);
    child(&mut source, 30, 31, "Decal", true);
    source.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11), pointer(0, 21), pointer(0, 31)]),
    );
    let witness = build(&mut source);
    assert_eq!(
        witness
            .nodes
            .iter()
            .map(|node| node.game_object.path_id.as_str())
            .collect::<Vec<_>>(),
        vec!["1", "10", "20", "30"]
    );
    assert_eq!(
        witness.nodes[0]
            .children
            .iter()
            .map(|edge| (edge.ordinal, edge.node))
            .collect::<Vec<_>>(),
        vec![(0, Some(1)), (1, Some(2)), (2, Some(3))]
    );
    assert_eq!(witness.nodes[1].active_self.value, Some(false));
    assert_eq!(
        selected(&witness, "Decal").status,
        NameSelectionStatus::Ambiguous
    );
    assert_eq!(selected(&witness, "Decal").matches, vec![1, 3]);
    assert_eq!(
        selected(&witness, "Model_0").status,
        NameSelectionStatus::Unique
    );
    assert_eq!(selected(&witness, "Model_0").matches, vec![2]);
    assert_eq!(
        selected(&witness, "Alive").status,
        NameSelectionStatus::Absent
    );
}

#[test]
fn missing_or_malformed_child_name_cannot_prove_named_child_absent() {
    for malformed in [false, true] {
        let mut source = fixture();
        child(&mut source, 10, 11, "Other", true);
        source.set(
            TRANSFORM,
            "m_Children",
            TypeValue::Array(vec![pointer(0, 11)]),
        );
        if malformed {
            source.set((0, 10), "m_Name", TypeValue::Unsigned(7));
        } else {
            source.remove((0, 10), "m_Name");
        }
        let witness = build(&mut source);
        assert_eq!(
            witness.nodes[1].name.status,
            if malformed {
                FactStatus::Malformed
            } else {
                FactStatus::Missing
            }
        );
        assert_eq!(
            selected(&witness, "Decal").status,
            NameSelectionStatus::Unknown
        );
        assert!(selected(&witness, "Decal").matches.is_empty());
    }
}

#[test]
fn missing_malformed_and_duplicate_arrays_remain_explicit_unknowns() {
    for component_array in [false, true] {
        for case in 0..3 {
            let mut source = fixture();
            let (key, name) = if component_array {
                (ROOT, "m_Component")
            } else {
                (TRANSFORM, "m_Children")
            };
            match case {
                0 => source.remove(key, name),
                1 => source.set(key, name, TypeValue::String("not an array".into())),
                2 => source.duplicate(key, name),
                _ => unreachable!(),
            }
            let witness = build(&mut source);
            let node = &witness.nodes[0];
            let expected = if case == 0 {
                WitnessStatus::Missing
            } else {
                WitnessStatus::Malformed
            };
            if component_array {
                assert_eq!(node.components.status, expected);
                assert_eq!(
                    node.components.rigidbody_presence,
                    RigidbodyPresence::Unknown
                );
            } else {
                assert_eq!(node.children_status, expected);
            }
            assert_eq!(
                selected(&witness, "Model_0").status,
                NameSelectionStatus::Unknown
            );
        }
    }
}

#[test]
fn cycle_and_parent_or_reverse_transform_mismatches_are_not_valid_tree_edges() {
    let mut cyclic = fixture();
    cyclic.set(TRANSFORM, "m_Father", pointer(0, 2));
    cyclic.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 2)]),
    );
    let witness = build(&mut cyclic);
    assert_eq!(witness.nodes.len(), 1);
    assert_eq!(witness.nodes[0].children[0].node, Some(0));
    assert!(
        witness
            .diagnostics
            .iter()
            .any(|message| message.contains("Cyclic"))
    );

    let mut wrong_parent = fixture();
    child(&mut wrong_parent, 10, 11, "Decal", true);
    wrong_parent.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11)]),
    );
    wrong_parent.set((0, 11), "m_Father", pointer(0, 0));
    let witness = build(&mut wrong_parent);
    assert_eq!(
        witness.nodes[0].children[0].status,
        WitnessStatus::ParentMismatch
    );
    assert_eq!(
        selected(&witness, "Decal").status,
        NameSelectionStatus::Unknown
    );

    let mut wrong_reverse = fixture();
    child(&mut wrong_reverse, 10, 11, "Decal", true);
    wrong_reverse.insert((0, 12), 4, transform(10, 2, &[]));
    wrong_reverse.set((0, 10), "m_Component", components(&[(0, 12)]));
    wrong_reverse.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11)]),
    );
    let witness = build(&mut wrong_reverse);
    assert_eq!(
        witness.nodes[0].children[0].status,
        WitnessStatus::OwnerMismatch
    );
    assert_eq!(
        witness.nodes[1]
            .transform
            .as_ref()
            .unwrap()
            .target
            .as_ref()
            .unwrap()
            .path_id,
        "12"
    );
    assert_eq!(
        selected(&witness, "Decal").status,
        NameSelectionStatus::Unknown
    );
}

#[test]
fn accepted_collider_requires_unique_reciprocal_owner_membership() {
    let mut source = fixture();
    source.set(ROOT, "m_Component", components(&[(0, 2), (0, 5)]));
    let (surface, query) = companions(&source, COLLIDER, &[(ROOT, TRANSFORM)], 0);
    let witness = build_witness(
        &mut source,
        ROOT,
        std::slice::from_ref(&surface),
        std::slice::from_ref(&query),
        WitnessLimits::default(),
    )
    .unwrap();
    assert_eq!(witness.colliders[0].status, WitnessStatus::OwnerMismatch);
    assert_eq!(
        witness.nodes[0].components.status,
        WitnessStatus::OwnerMismatch
    );
    assert_eq!(
        witness.nodes[0].components.rigidbody_presence,
        RigidbodyPresence::Unknown
    );
    let mut falsely_resolved = witness;
    falsely_resolved.colliders[0].status = WitnessStatus::Resolved;
    assert!(validate_witness_links(&[surface], &[query], &falsely_resolved).is_err());
}

#[test]
fn companion_and_binding_count_identity_range_and_indices_are_checked() {
    let mut source = fixture();
    let (surface, query) = companions(&source, COLLIDER, &[(ROOT, TRANSFORM)], 0);
    assert!(
        build_witness(
            &mut source,
            ROOT,
            std::slice::from_ref(&surface),
            &[],
            WitnessLimits::default()
        )
        .is_err()
    );
    assert!(
        source.object_reads.is_empty(),
        "invalid joins rejected before source IO"
    );
    let mut changed_query = query.clone();
    changed_query.collider.object_sha256 = "f".repeat(64);
    assert!(
        build_witness(
            &mut source,
            ROOT,
            std::slice::from_ref(&surface),
            &[changed_query],
            WitnessLimits::default()
        )
        .is_err()
    );
    assert!(source.object_reads.is_empty());
    let witness = build_witness(
        &mut source,
        ROOT,
        std::slice::from_ref(&surface),
        std::slice::from_ref(&query),
        WitnessLimits::default(),
    )
    .unwrap();
    for case in 0..5 {
        let mut invalid = witness.clone();
        match case {
            0 => invalid.colliders.clear(),
            1 => invalid.colliders[0].collider.object_sha256 = "e".repeat(64),
            2 => invalid.colliders[0].collision = CollisionRange::Box { ordinal: 1 },
            3 => invalid.colliders[0].owner_to_root = vec![invalid.nodes.len()],
            4 => invalid.nodes[0].game_object.object_bytes += 1,
            _ => unreachable!(),
        }
        assert!(
            validate_witness_links(
                std::slice::from_ref(&surface),
                std::slice::from_ref(&query),
                &invalid
            )
            .is_err(),
            "case {case}"
        );
    }
}

#[test]
fn lowered_limits_stop_before_component_expansion_or_child_node_read() {
    let mut source = fixture();
    let limits = WitnessLimits {
        links: 5,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
    assert_eq!(source.object_reads, vec![ROOT]);
    assert_eq!(source.tree_reads, vec![ROOT]);
    assert!(source.resolutions.is_empty());

    let mut source = fixture();
    let limits = WitnessLimits {
        work_units: 1,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
    assert_eq!(source.object_reads, vec![ROOT]);
    assert!(source.tree_reads.is_empty());

    let mut source = fixture();
    child(&mut source, 10, 11, "Decal", true);
    source.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11)]),
    );
    let limits = WitnessLimits {
        nodes: 1,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
    assert!(
        !source.tree_reads.contains(&(0, 10)),
        "child node budget checked before decoding node"
    );

    let mut source = fixture();
    let limits = WitnessLimits {
        metadata_bytes: 1,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
    assert!(
        !source.tree_reads.contains(&RENDERER),
        "record budget stops subsequent component decoding"
    );

    for limits in [
        WitnessLimits {
            nodes: 0,
            ..WitnessLimits::default()
        },
        WitnessLimits {
            links: MAX_LINKS + 1,
            ..WitnessLimits::default()
        },
    ] {
        let mut source = fixture();
        assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
        assert!(source.object_reads.is_empty());
    }
}

#[test]
fn declared_oversized_arrays_fail_before_referencing_their_elements() {
    let mut source = fixture();
    source.set(
        ROOT,
        "m_Component",
        components(&[(0, 90); MAX_COMPONENTS + 1]),
    );
    assert!(build_witness(&mut source, ROOT, &[], &[], WitnessLimits::default()).is_err());
    assert!(source.resolutions.is_empty());
    let mut source = fixture();
    source.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 90); MAX_CHILDREN + 1]),
    );
    assert!(build_witness(&mut source, ROOT, &[], &[], WitnessLimits::default()).is_err());
    assert!(!source.resolutions.iter().any(|(_, _, id)| *id == 90));
}

#[test]
fn data_failure_is_unknown_metadata_but_budget_failure_is_fatal() {
    let mut source = fixture();
    source.items.get_mut(&ROOT).unwrap().tree_fault = Some(Fault::Data);
    let witness = build(&mut source);
    assert_eq!(
        witness.nodes[0].components.status,
        WitnessStatus::Unsupported
    );
    assert_eq!(
        witness.nodes[0].components.rigidbody_presence,
        RigidbodyPresence::Unknown
    );
    assert_eq!(
        selected(&witness, "Decal").status,
        NameSelectionStatus::Unknown
    );
    let mut source = fixture();
    source.items.get_mut(&ROOT).unwrap().tree_fault = Some(Fault::Budget);
    assert!(
        build_witness(&mut source, ROOT, &[], &[], WitnessLimits::default())
            .unwrap_err()
            .contains("budget")
    );
    let mut source = fixture();
    source.hash_limit = Some(1);
    let limits = WitnessLimits {
        hashed_bytes: 1,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
    assert!(source.tree_reads.is_empty());
    assert_eq!(source.hashed_bytes(), 0);
}

#[test]
fn final_metadata_cap_includes_envelope_and_postprocessing_not_only_node_work() {
    let mut baseline = fixture();
    baseline.remove(ROOT, "m_Component");
    let witness = build(&mut baseline);
    let bytes = serde_json::to_vec(&witness).unwrap().len();
    assert!(bytes > 128);
    let mut source = fixture();
    source.remove(ROOT, "m_Component");
    // Margin covers decimal digit changes when the lowered limit is serialized.
    let limits = WitnessLimits {
        metadata_bytes: bytes - 128,
        ..WitnessLimits::default()
    };
    assert!(build_witness(&mut source, ROOT, &[], &[], limits).is_err());
}

#[test]
fn fixture_fingerprints_and_complete_report_are_repeatable() {
    let mut first = fixture();
    child(&mut first, 10, 11, "Decal", false);
    first.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11)]),
    );
    let mut second = first.clone();
    assert_ne!(
        first.identity(ROOT).object_sha256,
        first.identity(TRANSFORM).object_sha256
    );
    let one = build(&mut first);
    let two = build(&mut second);
    assert_eq!(
        serde_json::to_vec(&one).unwrap(),
        serde_json::to_vec(&two).unwrap()
    );
    assert_eq!(one.usage.hashed_bytes, first.hashed_bytes());
    assert_eq!(first.object_reads, second.object_reads);
    assert_eq!(first.tree_reads, second.tree_reads);
}

#[test]
fn rubble_named_links_preserve_section_names_instead_of_source_child_ordinals() {
    let mut source = fixture();
    for (go, tf, name) in [
        (10, 11, "Sections"),
        (20, 21, "Section_7"),
        (30, 31, "Section_0"),
        (40, 41, "Alive"),
        (50, 51, "Dead"),
        (60, 61, "Alive"),
        (70, 71, "Dead"),
    ] {
        child(&mut source, go, tf, name, true);
    }
    source.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 11)]),
    );
    source.set(
        (0, 11),
        "m_Children",
        TypeValue::Array(vec![pointer(0, 21), pointer(0, 31)]),
    );
    for tf in [21, 31] {
        source.set((0, tf), "m_Father", pointer(0, 11));
    }
    // Both section and Alive/Dead orders differ from their semantic names.
    source.set(
        (0, 21),
        "m_Children",
        TypeValue::Array(vec![pointer(0, 51), pointer(0, 41)]),
    );
    source.set(
        (0, 31),
        "m_Children",
        TypeValue::Array(vec![pointer(0, 61), pointer(0, 71)]),
    );
    for (tf, parent) in [(41, 21), (51, 21), (61, 31), (71, 31)] {
        source.set((0, tf), "m_Father", pointer(0, parent));
    }
    let witness = build(&mut source);
    let index = |path: &str| {
        witness
            .nodes
            .iter()
            .position(|node| node.game_object.path_id == path)
            .expect("fixture source node")
    };
    let selection = |parent, name: &str| {
        witness
            .named_links
            .iter()
            .find(|link| link.parent_node == parent && link.name == name)
            .expect("named witness selector")
    };
    let sections = index("10");
    assert_eq!(
        selected(&witness, "Sections").status,
        NameSelectionStatus::Unique
    );
    assert_eq!(selected(&witness, "Sections").matches, vec![sections]);
    assert_eq!(
        witness.nodes[sections]
            .children
            .iter()
            .map(|edge| (edge.ordinal, edge.node))
            .collect::<Vec<_>>(),
        vec![(0, Some(index("20"))), (1, Some(index("30")))]
    );
    for (name, path) in [("Section_0", "30"), ("Section_7", "20")] {
        assert_eq!(
            selection(sections, name).status,
            NameSelectionStatus::Unique
        );
        assert_eq!(selection(sections, name).matches, vec![index(path)]);
    }
    for missing in [
        "Section_1",
        "Section_2",
        "Section_3",
        "Section_4",
        "Section_5",
        "Section_6",
    ] {
        assert_eq!(
            selection(sections, missing).status,
            NameSelectionStatus::Absent
        );
        assert!(selection(sections, missing).matches.is_empty());
    }
    for (section, alive, dead) in [("20", "40", "50"), ("30", "60", "70")] {
        let parent = index(section);
        assert_eq!(
            selection(parent, "Alive").status,
            NameSelectionStatus::Unique
        );
        assert_eq!(selection(parent, "Alive").matches, vec![index(alive)]);
        assert_eq!(
            selection(parent, "Dead").status,
            NameSelectionStatus::Unique
        );
        assert_eq!(selection(parent, "Dead").matches, vec![index(dead)]);
    }
    // The witness preserves authored links; it does not infer runtime rubble bits
    // or renumber Section_7 to Section_0 merely because it was first in the array.
    assert_eq!(
        selected(&witness, "Alive").status,
        NameSelectionStatus::Absent
    );
    assert_eq!(
        selected(&witness, "Dead").status,
        NameSelectionStatus::Absent
    );

    let mut without_sections = fixture();
    child(&mut without_sections, 80, 81, "Dead", true);
    child(&mut without_sections, 90, 91, "Alive", true);
    without_sections.set(
        TRANSFORM,
        "m_Children",
        TypeValue::Array(vec![pointer(0, 81), pointer(0, 91)]),
    );
    let witness = build(&mut without_sections);
    assert_eq!(
        selected(&witness, "Sections").status,
        NameSelectionStatus::Absent
    );
    for (name, path) in [("Alive", "90"), ("Dead", "80")] {
        let link = selected(&witness, name);
        assert_eq!(link.status, NameSelectionStatus::Unique);
        assert_eq!(link.matches.len(), 1);
        assert_eq!(witness.nodes[link.matches[0]].game_object.path_id, path);
    }
    assert!(witness.named_links.iter().all(|link| link.parent_node == 0));
}
