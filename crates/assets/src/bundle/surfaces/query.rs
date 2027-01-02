//! Source query facts, independent from legacy collision inclusion or audio.
//! An accepted collider does not prove that Unity's checkGround can hit it.
use super::*;

const MAX_HIERARCHY: usize = 64;
const MAX_SOURCE_WORK: usize = 32_768;
pub const BLOCK_COLLISION_MASK: u32 = 0x1c39c000;
fn mask_member(layer: Option<u8>) -> Option<bool> {
    layer
        .filter(|v| *v < 32)
        .map(|v| BLOCK_COLLISION_MASK & (1_u32 << v) != 0)
}
#[derive(Default)]
struct HierarchyWalk {
    seen: BTreeSet<Key>,
}
impl HierarchyWalk {
    fn visit(&mut self, key: Key) -> Option<HierarchyStatus> {
        if self.seen.contains(&key) {
            return Some(HierarchyStatus::Cycle);
        }
        if self.seen.len() >= MAX_HIERARCHY {
            return Some(HierarchyStatus::DepthLimit);
        }
        self.seen.insert(key);
        None
    }
}
fn authored_activity(nodes: &[ActivityNode]) -> Option<bool> {
    nodes
        .iter()
        .try_fold(true, |all, node| node.active_self.value.map(|v| all && v))
}
fn confirms_parent_transform(expected: Option<Key>, actual: Option<Key>) -> bool {
    expected.is_none() || expected == actual
}
#[derive(Clone, Copy)]
pub(in super::super) struct QueryContext {
    pub owner: Key,
    pub root: Key,
    pub intact_rubble: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FactStatus {
    Present,
    Missing,
    Malformed,
    Unavailable,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum RawScalar {
    Signed(String),
    Unsigned(String),
    Boolean(bool),
    Character(u16),
    Float32Bits(u32),
    Float64Bits(u64),
    String(String),
    NonScalar(&'static str),
}
#[derive(Clone, Debug, Serialize)]
pub struct SourceFact<T> {
    pub status: FactStatus,
    pub raw: Option<RawScalar>,
    pub value: Option<T>,
    pub diagnostic: Option<String>,
}
impl<T> SourceFact<T> {
    fn unavailable(reason: &str) -> Self {
        Self {
            status: FactStatus::Unavailable,
            raw: None,
            value: None,
            diagnostic: Some(reason.into()),
        }
    }
}
fn scalar(value: &TypeValue) -> RawScalar {
    match value {
        TypeValue::Signed(v) => RawScalar::Signed(v.to_string()),
        TypeValue::Unsigned(v) => RawScalar::Unsigned(v.to_string()),
        TypeValue::Boolean(v) => RawScalar::Boolean(*v),
        TypeValue::Character(v) => RawScalar::Character(*v),
        TypeValue::Float32(v) => RawScalar::Float32Bits(v.to_bits()),
        TypeValue::Float(v) => RawScalar::Float64Bits(v.to_bits()),
        TypeValue::String(v) => RawScalar::String(v.clone()),
        TypeValue::Object(_) => RawScalar::NonScalar("object; inspect source object hash"),
        TypeValue::Array(_) => RawScalar::NonScalar("array; inspect source object hash"),
        TypeValue::Map(_) => RawScalar::NonScalar("map; inspect source object hash"),
        TypeValue::ByteArray { .. } => {
            RawScalar::NonScalar("byte_array; inspect source object hash")
        }
        TypeValue::TypelessData { .. } => {
            RawScalar::NonScalar("typeless_data; inspect source object hash")
        }
        _ => RawScalar::NonScalar("unsupported TypeValue"),
    }
}
pub(in crate::bundle) fn fact<T>(
    tree: &TypeValue,
    name: &str,
    parse: impl FnOnce(&TypeValue) -> Option<T>,
) -> SourceFact<T> {
    match field_unique(tree, name) {
        Ok(Some(raw)) => {
            let value = parse(raw);
            SourceFact {
                status: if value.is_some() {
                    FactStatus::Present
                } else {
                    FactStatus::Malformed
                },
                raw: Some(scalar(raw)),
                diagnostic: value
                    .is_none()
                    .then(|| format!("Invalid {name}; no fallback inferred")),
                value,
            }
        }
        Ok(None) => SourceFact {
            status: FactStatus::Missing,
            raw: None,
            value: None,
            diagnostic: Some(format!("Missing {name}")),
        },
        Err(error) => SourceFact {
            status: FactStatus::Malformed,
            raw: None,
            value: None,
            diagnostic: Some(error),
        },
    }
}
pub(in crate::bundle) fn boolean(tree: &TypeValue, name: &str) -> SourceFact<bool> {
    fact(tree, name, |v| {
        if let TypeValue::Boolean(v) = v {
            Some(*v)
        } else {
            None
        }
    })
}
pub(in crate::bundle) fn layer(tree: &TypeValue) -> SourceFact<u8> {
    fact(tree, "m_Layer", |v| {
        integer_value(v)
            .and_then(|v| u8::try_from(v).ok())
            .filter(|v| *v < 32)
    })
}
pub(in crate::bundle) fn tag(tree: &TypeValue) -> SourceFact<u16> {
    fact(tree, "m_Tag", |v| {
        integer_value(v).and_then(|v| u16::try_from(v).ok())
    })
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceStatus {
    Resolved,
    AuthoredNull,
    MissingField,
    MalformedReference,
    Unresolved,
    WrongClass,
}
#[derive(Clone, Debug, Serialize)]
pub struct SourceLink {
    pub raw: Option<RawMaterialPointer>,
    pub status: ReferenceStatus,
    pub target: Option<SurfaceObject>,
    pub diagnostic: Option<String>,
}
fn reference(
    tree: &TypeValue,
    name: &str,
    class: i32,
    mut resolve: impl FnMut(ObjectReference) -> Result<SurfaceObject, String>,
) -> SourceLink {
    let mut result = SourceLink {
        raw: None,
        status: ReferenceStatus::MissingField,
        target: None,
        diagnostic: None,
    };
    let pointer = match field_unique(tree, name) {
        Ok(Some(raw)) => raw_pointer(raw),
        Ok(None) => {
            result.diagnostic = Some(format!("Missing {name}"));
            return result;
        }
        Err(e) => Err(e),
    };
    let pointer = match pointer {
        Ok(pointer) => pointer,
        Err(e) => {
            result.status = ReferenceStatus::MalformedReference;
            result.diagnostic = Some(e);
            return result;
        }
    };
    result.raw = Some(RawMaterialPointer {
        file_id: pointer.file_id,
        path_id: pointer.path_id.to_string(),
    });
    if pointer.file_id < 0 {
        result.status = ReferenceStatus::MalformedReference;
        result.diagnostic = Some(format!("Negative {name} fileID"));
    } else if pointer.path_id == 0 {
        result.status = ReferenceStatus::AuthoredNull;
    } else {
        match resolve(pointer) {
            Ok(object) => {
                result.status = if object.class_id == class {
                    ReferenceStatus::Resolved
                } else {
                    ReferenceStatus::WrongClass
                };
                if object.class_id != class {
                    result.diagnostic = Some(format!(
                        "{name} targets class{}, expected{class}",
                        object.class_id
                    ));
                }
                result.target = Some(object);
            }
            Err(e) => {
                result.status = ReferenceStatus::Unresolved;
                result.diagnostic = Some(e);
            }
        }
    }
    result
}

#[derive(Clone, Debug, Serialize)]
pub struct ActivityNode {
    pub game_object: SurfaceObject,
    pub active_self: SourceFact<bool>,
    pub transform: SourceLink,
    pub parent_transform: Option<SourceLink>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HierarchyStatus {
    CompleteToPrefabRoot,
    Incomplete,
    Cycle,
    DepthLimit,
    OutsidePrefab,
}
#[derive(Clone, Debug, Serialize)]
pub struct HierarchyActivity {
    /// Ordered owner first, prefab root last. Facts follow Transform.m_Father.
    pub owner_to_root: Vec<ActivityNode>,
    pub status: HierarchyStatus,
    pub authored_active_in_prefab: Option<bool>,
    pub diagnostic: Option<String>,
    /// Import inclusion can apply SDK intact-rubble overrides. It must not be
    /// mistaken for the raw hierarchy's activeSelf or runtime activeInHierarchy.
    pub inclusion_context: &'static str,
}
#[derive(Clone, Debug, Serialize)]
pub struct ColliderQuery {
    pub owner: SourceLink,
    pub owner_matches_traversed_game_object: Option<bool>,
    pub layer: SourceFact<u8>,
    pub tag_id: SourceFact<u16>,
    pub tag_name: tags::TagName,
    pub is_trigger: SourceFact<bool>,
    pub enabled: SourceFact<bool>,
    pub hierarchy: HierarchyActivity,
    /// SDK mask membership only, not a Unity raycast/ground-hit verdict.
    pub block_collision_layer_member: Option<bool>,
}
/// Separate companion preserves source compatibility of CONTENT-005's
/// ColliderSurface. Geometry/range identities provide the explicit join key.
#[derive(Clone, Debug, Serialize)]
pub struct ColliderQueryRecord {
    pub collider: SurfaceObject,
    pub collision: CollisionRange,
    pub query: ColliderQuery,
}
pub fn validate_query_links(
    surfaces: &[ColliderSurface],
    queries: &[ColliderQueryRecord],
) -> Result<(), String> {
    if queries.len() != surfaces.len() || queries.len() > MAX_RECORDS {
        return Err("Source query companion count differs from accepted collider records".into());
    }
    let mut budget = SurfaceBudget::default();
    for (surface, query) in surfaces.iter().zip(queries) {
        if surface.collider != query.collider || surface.collision != query.collision {
            return Err(
                "Source query companion identity/range/order differs from accepted collider".into(),
            );
        }
        budget.charge(surface)?;
        budget.charge_query(query)?;
    }
    Ok(())
}
impl ColliderQuery {
    pub fn bind_tags(&mut self, catalog: &tags::TagCatalog) {
        self.tag_name = catalog.resolve(self.tag_id.value);
    }
}
#[cfg(test)]
pub(super) fn synthetic_unavailable() -> ColliderQuery {
    ColliderQuery {
        owner: reference(
            &TypeValue::Object(vec![]),
            "m_GameObject",
            1,
            |_| unreachable!(),
        ),
        owner_matches_traversed_game_object: None,
        layer: SourceFact::unavailable("synthetic"),
        tag_id: SourceFact::unavailable("synthetic"),
        tag_name: tags::TagName::unavailable("synthetic"),
        is_trigger: SourceFact::unavailable("synthetic"),
        enabled: SourceFact::unavailable("synthetic"),
        hierarchy: HierarchyActivity {
            owner_to_root: vec![],
            status: HierarchyStatus::Incomplete,
            authored_active_in_prefab: None,
            diagnostic: None,
            inclusion_context: "synthetic",
        },
        block_collision_layer_member: None,
    }
}

#[derive(Default)]
pub(in super::super) struct QueryBudget {
    units: usize,
}
impl QueryBudget {
    fn read(&mut self) -> Result<(), String> {
        self.charge(1)
    }
    fn charge(&mut self, count: usize) -> Result<(), String> {
        let next = self
            .units
            .checked_add(count)
            .filter(|n| *n <= MAX_SOURCE_WORK)
            .ok_or("Surface owner/hierarchy exceeds32768 work units per prefab")?;
        self.units = next;
        Ok(())
    }
}

impl BundleReader {
    fn query_link(&self, source: usize, tree: &TypeValue, name: &str, class: i32) -> SourceLink {
        reference(tree, name, class, |p| {
            self.surface_identity(self.surface_reference(source, p)?)
        })
    }
    fn query_key(&self, source: usize, link: &SourceLink) -> Result<Key, String> {
        if link.status != ReferenceStatus::Resolved {
            return Err("Source link is not resolved".into());
        }
        let p = link.raw.as_ref().ok_or("Resolved link lacks raw pointer")?;
        self.surface_reference(
            source,
            ObjectReference {
                file_id: p.file_id,
                path_id: p.path_id.parse::<i64>().map_err(text_error)?,
            },
        )
    }
    fn owner_transform(
        &self,
        source: usize,
        tree: &TypeValue,
        work: &mut QueryBudget,
    ) -> Result<SourceLink, String> {
        if let Ok(Some(TypeValue::Array(components))) = field_unique(tree, "m_Component") {
            work.charge(components.len())?;
        }
        let resolve = || -> Result<SourceLink, String> {
            let Some(TypeValue::Array(components)) = field_unique(tree, "m_Component")? else {
                return Err("Missing/invalid owner GameObject.m_Component".into());
            };
            if components.len() > 256 {
                return Err("Owner component count exceeds256".into());
            }
            let mut selected = None;
            for component in components {
                let raw =
                    field_unique(component, "component")?.ok_or("Missing owner component PPtr")?;
                let pointer = raw_pointer(raw)?;
                if pointer.file_id < 0 || pointer.path_id == 0 {
                    return Err("Null/negative owner component reference".into());
                }
                let key = self.surface_reference(source, pointer)?;
                let (fi, oi) = self.locate(key)?;
                if self.collection.serialized_files()[fi].file.objects[oi].class_id == 4 {
                    let link = self.query_link(source, component, "component", 4);
                    if link.status != ReferenceStatus::Resolved {
                        return Err("Transform component identity unavailable".into());
                    }
                    if selected.replace(link).is_some() {
                        return Err("Duplicate Transform components on owner".into());
                    }
                }
            }
            selected.ok_or_else(|| "Owner has no confirmed Transform component".into())
        };
        Ok(match resolve() {
            Ok(link) => link,
            Err(error) => SourceLink {
                raw: None,
                status: ReferenceStatus::Unresolved,
                target: None,
                diagnostic: Some(error),
            },
        })
    }
    pub(in super::super) fn collider_query(
        &self,
        collider: Key,
        tree: &TypeValue,
        context: QueryContext,
        work: &mut QueryBudget,
    ) -> Result<ColliderQuery, String> {
        work.read()?;
        let owner = self.query_link(collider.0, tree, "m_GameObject", 1);
        let mut result = ColliderQuery {
            owner_matches_traversed_game_object: None,
            layer: SourceFact::unavailable("Collider owner unavailable"),
            tag_id: SourceFact::unavailable("Collider owner unavailable"),
            tag_name: tags::TagName::unavailable("No verified TagCatalog supplied"),
            is_trigger: boolean(tree, "m_IsTrigger"),
            enabled: boolean(tree, "m_Enabled"),
            hierarchy: HierarchyActivity {
                owner_to_root: Vec::new(),
                status: HierarchyStatus::Incomplete,
                authored_active_in_prefab: None,
                diagnostic: None,
                inclusion_context: if context.intact_rubble {
                    "accepted_legacy_geometry_with_sdk_intact_rubble_overrides"
                } else {
                    "accepted_legacy_geometry_authored_activity_policy"
                },
            },
            block_collision_layer_member: None,
            owner,
        };
        let Ok(mut current) = self.query_key(collider.0, &result.owner) else {
            return Ok(result);
        };
        result.owner_matches_traversed_game_object = Some(current == context.owner);
        let mut walk = HierarchyWalk::default();
        let mut expected_transform = None;
        loop {
            if let Some(status) = walk.visit(current) {
                result.hierarchy.diagnostic =
                    Some(format!("Owner hierarchy {status:?}; maximum64 nodes"));
                result.hierarchy.status = status;
                break;
            }
            work.read()?;
            let go = match self.surface_tree(current) {
                Ok(tree) => tree,
                Err(e) => {
                    result.hierarchy.diagnostic = Some(e);
                    break;
                }
            };
            if walk.seen.len() == 1 {
                result.layer = layer(&go);
                result.tag_id = tag(&go);
                result.block_collision_layer_member = mask_member(result.layer.value);
            }
            let transform = self.owner_transform(current.0, &go, work)?;
            let mut node = ActivityNode {
                game_object: self.surface_identity(current)?,
                active_self: boolean(&go, "m_IsActive"),
                transform,
                parent_transform: None,
            };
            if !confirms_parent_transform(
                expected_transform,
                self.query_key(current.0, &node.transform).ok(),
            ) {
                result.hierarchy.diagnostic = Some(
                    "Parent Transform is not the Transform attached to its claimed GameObject"
                        .into(),
                );
                result.hierarchy.owner_to_root.push(node);
                break;
            }
            let next = match self.query_key(current.0, &node.transform) {
                Ok(tkey) => {
                    work.read()?;
                    match self.surface_tree(tkey) {
                        Ok(t) => {
                            // Confirm Transform belongs to the GO whose activity
                            // we report; a malformed reverse link is not guessed.
                            let back = self.query_link(tkey.0, &t, "m_GameObject", 1);
                            if self.query_key(tkey.0, &back).ok() != Some(current) {
                                result.hierarchy.diagnostic = Some(
                                    "Transform owner reverse link differs or is unavailable".into(),
                                );
                                None
                            } else {
                                let parent = self.query_link(tkey.0, &t, "m_Father", 4);
                                let next = self.query_key(tkey.0, &parent).ok();
                                node.parent_transform = Some(parent);
                                next
                            }
                        }
                        Err(e) => {
                            result.hierarchy.diagnostic = Some(e);
                            None
                        }
                    }
                }
                Err(e) => {
                    result.hierarchy.diagnostic = Some(e);
                    None
                }
            };
            let valid_root = current == context.root
                && node.transform.status == ReferenceStatus::Resolved
                && result.hierarchy.diagnostic.is_none();
            result.hierarchy.owner_to_root.push(node);
            if valid_root {
                result.hierarchy.status = HierarchyStatus::CompleteToPrefabRoot;
                result.hierarchy.authored_active_in_prefab =
                    authored_activity(&result.hierarchy.owner_to_root);
                break;
            }
            let Some(parent_transform) = next else {
                result.hierarchy.status = if result
                    .hierarchy
                    .owner_to_root
                    .last()
                    .and_then(|n| n.parent_transform.as_ref())
                    .is_some_and(|p| p.status == ReferenceStatus::AuthoredNull)
                    && result.hierarchy.diagnostic.is_none()
                {
                    HierarchyStatus::OutsidePrefab
                } else {
                    HierarchyStatus::Incomplete
                };
                break;
            };
            work.read()?;
            let parent_tree = match self.surface_tree(parent_transform) {
                Ok(t) => t,
                Err(e) => {
                    result.hierarchy.diagnostic = Some(e);
                    break;
                }
            };
            let parent_owner = self.query_link(parent_transform.0, &parent_tree, "m_GameObject", 1);
            match self.query_key(parent_transform.0, &parent_owner) {
                Ok(key) => {
                    current = key;
                    expected_transform = Some(parent_transform);
                }
                Err(e) => {
                    result.hierarchy.diagnostic = Some(e);
                    break;
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unity_rs_core::type_tree::TypeField;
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
    fn identity(id: i64, class: i32) -> SurfaceObject {
        SurfaceObject {
            serialized_file: "CAB-source".into(),
            path_id: id.to_string(),
            class_id: class,
            object_bytes: 64,
            object_sha256: "a".repeat(64),
        }
    }
    fn ptr(file: i64, id: i64) -> TypeValue {
        object(vec![
            ("m_FileID", TypeValue::Signed(file)),
            ("m_PathID", TypeValue::Signed(id)),
        ])
    }
    fn node(id: i64, active: SourceFact<bool>) -> ActivityNode {
        ActivityNode {
            game_object: identity(id, 1),
            active_self: active,
            transform: reference(
                &object(vec![("component", ptr(0, id + 100))]),
                "component",
                4,
                |p| Ok(identity(p.path_id, 4)),
            ),
            parent_transform: None,
        }
    }
    #[test]
    fn raw_flags_keep_false_missing_invalid_and_duplicate_separate() {
        let tree = object(vec![
            ("m_IsTrigger", TypeValue::Boolean(false)),
            ("m_Enabled", TypeValue::Boolean(true)),
            ("m_Layer", TypeValue::Signed(20)),
            ("m_Tag", TypeValue::Unsigned(20012)),
        ]);
        assert_eq!(boolean(&tree, "m_IsTrigger").value, Some(false));
        assert_eq!(boolean(&tree, "m_Enabled").value, Some(true));
        assert_eq!(layer(&tree).value, Some(20));
        assert_eq!(tag(&tree).value, Some(20012));
        assert_eq!(boolean(&tree, "m_IsActive").status, FactStatus::Missing);
        let malformed = object(vec![
            ("m_Enabled", TypeValue::Signed(1)),
            ("m_Layer", TypeValue::Unsigned(u64::MAX)),
            ("m_Tag", TypeValue::Signed(-1)),
        ]);
        assert_eq!(
            boolean(&malformed, "m_Enabled").status,
            FactStatus::Malformed
        );
        assert_eq!(
            layer(&malformed).raw,
            Some(RawScalar::Unsigned(u64::MAX.to_string()))
        );
        assert_eq!(layer(&malformed).value, None);
        assert_eq!(tag(&malformed).value, None);
        let duplicate = object(vec![
            ("m_Layer", TypeValue::Signed(20)),
            ("m_Layer", TypeValue::Signed(15)),
        ]);
        assert_eq!(layer(&duplicate).status, FactStatus::Malformed);
        assert_eq!(
            scalar(&TypeValue::Float(f64::NAN)),
            RawScalar::Float64Bits(f64::NAN.to_bits())
        );
        assert_eq!(
            layer(&object(vec![("m_Layer", TypeValue::Signed(32))])).status,
            FactStatus::Malformed
        );
    }
    #[test]
    fn owner_reference_checks_actual_class_and_preserves_full_signed_ids() {
        let owner = object(vec![("m_GameObject", ptr(2, i64::MIN + 1))]);
        let r = reference(&owner, "m_GameObject", 1, |p| {
            assert_eq!(p.file_id, 2);
            assert_eq!(p.path_id, i64::MIN + 1);
            Ok(identity(p.path_id, 1))
        });
        assert_eq!(r.status, ReferenceStatus::Resolved);
        assert_eq!(r.target.unwrap().path_id, (i64::MIN + 1).to_string());
        assert_eq!(
            reference(&owner, "m_GameObject", 1, |_| Ok(identity(9, 4))).status,
            ReferenceStatus::WrongClass
        );
        assert_eq!(
            reference(&owner, "m_GameObject", 1, |_| Err(
                "external unavailable".into()
            ))
            .status,
            ReferenceStatus::Unresolved
        );
        for (tree, status) in [
            (object(vec![]), ReferenceStatus::MissingField),
            (
                object(vec![("m_GameObject", ptr(0, 0))]),
                ReferenceStatus::AuthoredNull,
            ),
            (
                object(vec![("m_GameObject", ptr(-1, 0))]),
                ReferenceStatus::MalformedReference,
            ),
            (
                object(vec![
                    ("m_GameObject", ptr(0, 1)),
                    ("m_GameObject", ptr(0, 2)),
                ]),
                ReferenceStatus::MalformedReference,
            ),
            (
                object(vec![(
                    "m_GameObject",
                    object(vec![("m_FileID", TypeValue::Signed(0))]),
                )]),
                ReferenceStatus::MalformedReference,
            ),
        ] {
            assert_eq!(
                reference(&tree, "m_GameObject", 1, |_| unreachable!()).status,
                status
            );
        }
    }
    #[test]
    fn sdk_block_mask_excludes_ladder_and_default_without_changing_geometry() {
        for bit in 0..32_u8 {
            assert_eq!(
                mask_member(Some(bit)),
                Some([14, 15, 16, 19, 20, 21, 26, 27, 28].contains(&bit))
            );
        }
        assert_eq!(mask_member(None), None);
        assert_eq!(mask_member(Some(32)), None);
        assert_eq!(mask_member(Some(25)), Some(false));
        assert_eq!(mask_member(Some(20)), Some(true));
    }
    #[test]
    fn hierarchy_activity_is_not_active_self_or_intact_rubble_override() {
        let active = || {
            boolean(
                &object(vec![("m_IsActive", TypeValue::Boolean(true))]),
                "m_IsActive",
            )
        };
        let inactive = boolean(
            &object(vec![("m_IsActive", TypeValue::Boolean(false))]),
            "m_IsActive",
        );
        let mut nodes = vec![node(1, active()), node(2, inactive)];
        assert_eq!(authored_activity(&nodes), Some(false));
        nodes[1].active_self = active();
        assert_eq!(authored_activity(&nodes), Some(true));
        nodes[0].active_self = boolean(&object(vec![]), "m_IsActive");
        assert_eq!(authored_activity(&nodes), None);
        let mut walk = HierarchyWalk::default();
        assert_eq!(walk.visit((0, 1)), None);
        assert_eq!(walk.visit((1, 1)), None);
        assert_eq!(walk.visit((0, 1)), Some(HierarchyStatus::Cycle));
        let mut walk = HierarchyWalk::default();
        for id in 0..MAX_HIERARCHY {
            assert_eq!(walk.visit((0, id as i64)), None);
        }
        assert_eq!(walk.visit((0, 999)), Some(HierarchyStatus::DepthLimit));
        assert_eq!(walk.seen.len(), MAX_HIERARCHY);
        assert!(confirms_parent_transform(None, Some((0, 100))));
        assert!(confirms_parent_transform(Some((0, 100)), Some((0, 100))));
        assert!(!confirms_parent_transform(Some((0, 100)), Some((0, 101))));
        assert!(!confirms_parent_transform(Some((0, 100)), Some((1, 100))));
        assert!(!confirms_parent_transform(Some((0, 100)), None));
    }
    #[test]
    fn graph_work_budget_checks_aggregate_before_reading() {
        let mut work = QueryBudget {
            units: MAX_SOURCE_WORK - 1,
        };
        assert!(work.charge(2).is_err());
        assert_eq!(work.units, MAX_SOURCE_WORK - 1);
        work.read().unwrap();
        assert!(work.read().is_err());
        assert!(work.charge(usize::MAX).is_err());
        assert_eq!(work.units, MAX_SOURCE_WORK);
    }
    #[test]
    fn query_companion_preserves_legacy_surface_construction_and_requires_exact_links() {
        // Same three-field initializer used by the lead's surface-map fixtures.
        let surface = ColliderSurface {
            collider: identity(1, 65),
            material: material_link(&object(vec![("m_Material", ptr(0, 0))]), |_| unreachable!()),
            collision: CollisionRange::Box { ordinal: 0 },
        };
        let facts = ColliderQueryRecord {
            collider: surface.collider.clone(),
            collision: surface.collision.clone(),
            query: synthetic_unavailable(),
        };
        validate_query_links(std::slice::from_ref(&surface), std::slice::from_ref(&facts)).unwrap();
        assert!(validate_query_links(std::slice::from_ref(&surface), &[]).is_err());
        let mut bad = facts.clone();
        bad.collider.path_id = "2".into();
        assert!(validate_query_links(std::slice::from_ref(&surface), &[bad]).is_err());
        let mut bad = facts.clone();
        bad.collision = CollisionRange::Mesh { triangles: [0, 0] };
        assert!(validate_query_links(std::slice::from_ref(&surface), &[bad]).is_err());
        let mut budget = SurfaceBudget {
            records: 1,
            bytes: MAX_METADATA,
        };
        assert!(budget.charge_query(&facts).is_err());
        assert_eq!(budget.bytes, MAX_METADATA);
        assert_eq!(budget.records, 1);
    }
}
