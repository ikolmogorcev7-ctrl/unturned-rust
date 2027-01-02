//! CONTENT-007 source prefab witness. This is not a runtime eligibility resolver.
//! Source identities are scoped by the caller's verified container fingerprint.
use super::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use surfaces::{
    ColliderSurface, CollisionRange, RawMaterialPointer, SurfaceObject, field_unique,
    query::{ColliderQueryRecord, FactStatus, SourceFact, boolean, fact, layer, tag},
    raw_pointer,
};
mod reader;

const MAX_NODES: usize = 4096;
const MAX_LINKS: usize = 16384;
const MAX_METADATA: usize = 8 * 1024 * 1024;
const MAX_HASH: u64 = 32 * 1024 * 1024;
const MAX_WORK: usize = 131072;
const MAX_SELECTORS: usize = 256;
const MAX_DEPTH: usize = 64;
const MAX_COMPONENTS: usize = 256;
const MAX_CHILDREN: usize = 4096;
const MAX_NODE_OBJECT: u64 = 64 * 1024;
const MAX_HASH_OBJECT: u64 = 2 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Serialize)]
pub struct WitnessLimits {
    pub nodes: usize,
    pub links: usize,
    pub metadata_bytes: usize,
    pub hashed_bytes: u64,
    pub work_units: usize,
}
impl Default for WitnessLimits {
    fn default() -> Self {
        Self {
            nodes: MAX_NODES,
            links: MAX_LINKS,
            metadata_bytes: MAX_METADATA,
            hashed_bytes: MAX_HASH,
            work_units: MAX_WORK,
        }
    }
}
impl WitnessLimits {
    fn validate(self) -> ImportResult<()> {
        if self.nodes == 0
            || self.nodes > MAX_NODES
            || self.links == 0
            || self.links > MAX_LINKS
            || self.metadata_bytes == 0
            || self.metadata_bytes > MAX_METADATA
            || self.hashed_bytes == 0
            || self.hashed_bytes > MAX_HASH
            || self.work_units == 0
            || self.work_units > MAX_WORK
        {
            return Err("Invalid/excessive source witness limits".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WitnessStatus {
    Resolved,
    AuthoredNull,
    Missing,
    Malformed,
    Unresolved,
    WrongClass,
    Ambiguous,
    Unsupported,
    OwnerMismatch,
    ParentMismatch,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct WitnessObject {
    pub serialized_file: String,
    pub path_id: String,
    pub class_id: i32,
    pub object_bytes: u64,
    pub object_sha256: Option<String>,
    pub status: WitnessStatus,
    pub diagnostic: Option<String>,
}
impl WitnessObject {
    fn matches(&self, source: &SurfaceObject) -> bool {
        self.status == WitnessStatus::Resolved
            && self.serialized_file == source.serialized_file
            && self.path_id == source.path_id
            && self.class_id == source.class_id
            && self.object_bytes == source.object_bytes
            && self.object_sha256.as_deref() == Some(&source.object_sha256)
    }
    fn key(&self) -> (&str, &str) {
        (&self.serialized_file, &self.path_id)
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct WitnessLink {
    pub raw: Option<RawMaterialPointer>,
    pub status: WitnessStatus,
    pub target: Option<WitnessObject>,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ComponentWitness {
    pub ordinal: usize,
    pub component: WitnessLink,
    pub owner: Option<WitnessLink>,
    pub owner_matches_node: Option<bool>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RigidbodyPresence {
    ConfirmedAbsent,
    ConfirmedPresent,
    Unknown,
}
#[derive(Clone, Debug, Serialize)]
pub struct ComponentInventory {
    pub status: WitnessStatus,
    pub entries: Vec<ComponentWitness>,
    pub rigidbody_presence: RigidbodyPresence,
    pub rigidbody_ordinals: Vec<usize>,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct ChildWitness {
    pub ordinal: usize,
    pub transform: WitnessLink,
    pub game_object: Option<WitnessLink>,
    pub parent_transform: Option<WitnessLink>,
    pub node: Option<usize>,
    pub status: WitnessStatus,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct NodeWitness {
    pub game_object: WitnessObject,
    pub name: SourceFact<String>,
    pub active_self: SourceFact<bool>,
    pub layer: SourceFact<u8>,
    pub tag_id: SourceFact<u16>,
    pub components: ComponentInventory,
    pub transform: Option<WitnessLink>,
    pub parent_transform: Option<WitnessLink>,
    pub children_status: WitnessStatus,
    pub children: Vec<ChildWitness>,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NameSelectionStatus {
    Unique,
    Absent,
    Ambiguous,
    Unknown,
}
#[derive(Clone, Debug, Serialize)]
pub struct NameSelection {
    pub parent_node: usize,
    pub name: String,
    pub matches: Vec<usize>,
    pub status: NameSelectionStatus,
}
#[derive(Clone, Debug, Serialize)]
pub struct ColliderWitnessBinding {
    pub collider: SurfaceObject,
    pub collision: CollisionRange,
    pub owner_to_root: Vec<usize>,
    pub status: WitnessStatus,
    pub diagnostic: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct WitnessUsage {
    pub nodes: usize,
    pub links: usize,
    pub metadata_bytes: usize,
    pub work_units: usize,
    pub hashed_bytes: u64,
}
#[derive(Clone, Debug, Serialize)]
pub struct PrefabRuntimeWitness {
    pub schema: u32,
    pub context: &'static str,
    pub root_node: usize,
    pub nodes: Vec<NodeWitness>,
    pub named_links: Vec<NameSelection>,
    pub colliders: Vec<ColliderWitnessBinding>,
    pub diagnostics: Vec<String>,
    pub limits: WitnessLimits,
    pub usage: WitnessUsage,
}
#[derive(Debug)]
enum ReadError {
    Budget(String),
    Data(String),
}
type ReadResult<T> = Result<T, ReadError>;
trait WitnessSource {
    fn object(&mut self, key: Key) -> ReadResult<WitnessObject>;
    fn tree(&mut self, key: Key) -> ReadResult<TypeValue>;
    fn resolve(&mut self, source: usize, pointer: ObjectReference) -> ImportResult<Key>;
    fn hashed_bytes(&self) -> u64 {
        0
    }
}
struct WorkBudget {
    limits: WitnessLimits,
    links: usize,
    bytes: usize,
    work: usize,
}
impl WorkBudget {
    fn work(&mut self, count: usize) -> ImportResult<()> {
        let next = self
            .work
            .checked_add(count)
            .filter(|n| *n <= self.limits.work_units)
            .ok_or("Witness work budget exceeded before work")?;
        self.work = next;
        Ok(())
    }
    fn links(&mut self, count: usize) -> ImportResult<()> {
        let next = self
            .links
            .checked_add(count)
            .filter(|n| *n <= self.limits.links)
            .ok_or("Witness link budget exceeded before expansion")?;
        self.links = next;
        Ok(())
    }
    fn charge(&mut self, value: &impl Serialize) -> ImportResult<()> {
        struct Count {
            bytes: usize,
            limit: usize,
        }
        impl Write for Count {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.bytes = self
                    .bytes
                    .checked_add(data.len())
                    .filter(|n| *n <= self.limit)
                    .ok_or_else(|| std::io::Error::other("Witness metadata exceeds budget"))?;
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut count = Count {
            bytes: self.bytes,
            limit: self.limits.metadata_bytes,
        };
        serde_json::to_writer(&mut count, value).map_err(text_error)?;
        self.bytes = count.bytes;
        Ok(())
    }
}

fn unknown<T>(reason: &str) -> SourceFact<T> {
    SourceFact {
        status: FactStatus::Unavailable,
        raw: None,
        value: None,
        diagnostic: Some(reason.into()),
    }
}
fn unavailable_link(status: WitnessStatus, reason: String) -> WitnessLink {
    WitnessLink {
        raw: None,
        status,
        target: None,
        diagnostic: Some(reason),
    }
}
fn read_data<T>(value: ReadResult<T>) -> ImportResult<Result<T, String>> {
    match value {
        Ok(v) => Ok(Ok(v)),
        Err(ReadError::Data(e)) => Ok(Err(e)),
        Err(ReadError::Budget(e)) => Err(e),
    }
}
fn link(
    source: &mut impl WitnessSource,
    budget: &mut WorkBudget,
    file: usize,
    raw: Result<Option<&TypeValue>, String>,
    class: Option<i32>,
) -> ImportResult<(WitnessLink, Option<Key>)> {
    budget.links(1)?;
    budget.work(1)?;
    let raw = match raw {
        Ok(Some(v)) => v,
        Ok(None) => {
            return Ok((
                unavailable_link(WitnessStatus::Missing, "Missing source PPtr field".into()),
                None,
            ));
        }
        Err(e) => return Ok((unavailable_link(WitnessStatus::Malformed, e), None)),
    };
    let p = match raw_pointer(raw) {
        Ok(p) => p,
        Err(e) => return Ok((unavailable_link(WitnessStatus::Malformed, e), None)),
    };
    let mut out = WitnessLink {
        raw: Some(RawMaterialPointer {
            file_id: p.file_id,
            path_id: p.path_id.to_string(),
        }),
        status: WitnessStatus::Resolved,
        target: None,
        diagnostic: None,
    };
    if p.file_id < 0 {
        out.status = WitnessStatus::Malformed;
        out.diagnostic = Some("Negative source PPtr fileID".into());
        return Ok((out, None));
    }
    if p.path_id == 0 {
        out.status = WitnessStatus::AuthoredNull;
        return Ok((out, None));
    }
    let key = match source.resolve(file, p) {
        Ok(k) => k,
        Err(e) => {
            out.status = WitnessStatus::Unresolved;
            out.diagnostic = Some(e);
            return Ok((out, None));
        }
    };
    budget.work(1)?;
    match read_data(source.object(key))? {
        Ok(object) => {
            out.status = object.status.clone();
            out.diagnostic = object.diagnostic.clone();
            if class.is_some_and(|class| class != object.class_id) {
                out.status = WitnessStatus::WrongClass;
                out.diagnostic = Some(format!(
                    "Expected class{class:?}, observed{}",
                    object.class_id
                ));
            }
            out.target = Some(object);
        }
        Err(e) => {
            out.status = WitnessStatus::Unresolved;
            out.diagnostic = Some(e);
        }
    }
    let resolved = (out.status == WitnessStatus::Resolved).then_some(key);
    Ok((out, resolved))
}
fn target_same(link: &WitnessLink, object: &WitnessObject) -> bool {
    link.status == WitnessStatus::Resolved && link.target.as_ref() == Some(object)
}
fn inventory_status(entries: &[ComponentWitness], duplicate: bool) -> WitnessStatus {
    if duplicate {
        WitnessStatus::Ambiguous
    } else if entries.iter().all(|e| {
        e.component.status == WitnessStatus::Resolved && e.owner_matches_node == Some(true)
    }) {
        WitnessStatus::Resolved
    } else {
        WitnessStatus::Unresolved
    }
}
fn component_class(class: i32) -> WitnessStatus {
    // Audited native Component subset, not a claim about every Unity class.
    // Unknown class identity is retained but cannot prove a complete inventory.
    match class {
        4 | 20 | 23 | 33 | 54 | 64 | 65 | 81 | 82 | 95 | 108 | 111 | 114 | 120 | 135 | 136
        | 137 | 143 | 198 | 199 | 205 => WitnessStatus::Resolved,
        1 | 21 | 28 | 43 | 48 | 74 | 83 | 115 | 128 | 134 | 142 | 213 => WitnessStatus::WrongClass,
        _ => WitnessStatus::Unsupported,
    }
}
fn rigidbody_state(
    status: &WitnessStatus,
    entries: &[ComponentWitness],
) -> (RigidbodyPresence, Vec<usize>) {
    let ordinals = entries
        .iter()
        .filter(|e| {
            e.component
                .target
                .as_ref()
                .is_some_and(|o| o.class_id == 54)
        })
        .map(|e| e.ordinal)
        .collect::<Vec<_>>();
    let state = if *status != WitnessStatus::Resolved || ordinals.len() > 1 {
        RigidbodyPresence::Unknown
    } else if ordinals.is_empty() {
        RigidbodyPresence::ConfirmedAbsent
    } else {
        RigidbodyPresence::ConfirmedPresent
    };
    (state, ordinals)
}
fn empty_node(object: WitnessObject, reason: &str) -> NodeWitness {
    NodeWitness {
        game_object: object,
        name: unknown(reason),
        active_self: unknown(reason),
        layer: unknown(reason),
        tag_id: unknown(reason),
        components: ComponentInventory {
            status: WitnessStatus::Unsupported,
            entries: vec![],
            rigidbody_presence: RigidbodyPresence::Unknown,
            rigidbody_ordinals: vec![],
            diagnostic: Some(reason.into()),
        },
        transform: None,
        parent_transform: None,
        children_status: WitnessStatus::Unsupported,
        children: vec![],
        diagnostic: Some(reason.into()),
    }
}
fn preflight_links(budget: &WorkBudget, count: usize, multiplier: usize) -> ImportResult<()> {
    count
        .checked_mul(multiplier)
        .and_then(|n| budget.links.checked_add(n))
        .filter(|n| *n <= budget.limits.links)
        .ok_or("Witness declared links exceed budget before allocation/expansion")?;
    Ok(())
}
fn load_node(
    source: &mut impl WitnessSource,
    budget: &mut WorkBudget,
    key: Key,
    identity: WitnessObject,
) -> ImportResult<(NodeWitness, Vec<Option<Key>>)> {
    budget.work(1)?;
    let tree = match read_data(source.tree(key))? {
        Ok(t) => t,
        Err(e) => return Ok((empty_node(identity, &e), vec![])),
    };
    let mut node = empty_node(identity, "Source node not yet resolved");
    node.diagnostic = None;
    node.name = fact(&tree, "m_Name", |v| {
        if let TypeValue::String(v) = v {
            Some(v.clone())
        } else {
            None
        }
    });
    node.active_self = boolean(&tree, "m_IsActive");
    node.layer = layer(&tree);
    node.tag_id = tag(&tree);
    let components = match field_unique(&tree, "m_Component") {
        Ok(Some(TypeValue::Array(v))) if v.len() <= MAX_COMPONENTS => v,
        Ok(Some(TypeValue::Array(_))) => {
            return Err("Witness component array exceeds256 before expansion".into());
        }
        Ok(None) => {
            node.components.status = WitnessStatus::Missing;
            node.components.diagnostic =
                Some("Missing GameObject.m_Component; Rigidbody absence unknown".into());
            return Ok((node, vec![]));
        }
        Ok(_) | Err(_) => {
            node.components.status = WitnessStatus::Malformed;
            node.components.diagnostic = Some(
                "Malformed/duplicate GameObject.m_Component; Rigidbody absence unknown".into(),
            );
            return Ok((node, vec![]));
        }
    };
    preflight_links(budget, components.len(), 2)?;
    node.components.entries = Vec::with_capacity(components.len());
    let mut seen = BTreeSet::new();
    let mut duplicate = false;
    let mut transforms = Vec::new();
    for (ordinal, entry) in components.iter().enumerate() {
        let (mut component, mut component_key) = link(
            source,
            budget,
            key.0,
            field_unique(entry, "component"),
            None,
        )?;
        if let Some(target) = component.target.as_ref() {
            let class_status = component_class(target.class_id);
            if class_status != WitnessStatus::Resolved {
                component.status = class_status;
                component.diagnostic = Some(format!(
                    "Class{} is outside the audited Component subset; no complete inventory inferred",
                    target.class_id
                ));
                component_key = None;
            }
        }
        let mut record = ComponentWitness {
            ordinal,
            component,
            owner: None,
            owner_matches_node: None,
        };
        if let Some(ckey) = component_key {
            if !seen.insert(ckey) {
                duplicate = true;
            }
            budget.work(1)?;
            let owner = match read_data(source.tree(ckey))? {
                Ok(tree) => {
                    link(
                        source,
                        budget,
                        ckey.0,
                        field_unique(&tree, "m_GameObject"),
                        Some(1),
                    )?
                    .0
                }
                Err(e) => unavailable_link(WitnessStatus::Unsupported, e),
            };
            record.owner_matches_node = (owner.status == WitnessStatus::Resolved)
                .then(|| target_same(&owner, &node.game_object));
            if record
                .component
                .target
                .as_ref()
                .is_some_and(|o| o.class_id == 4)
            {
                transforms.push((ckey, record.component.clone()));
            }
            record.owner = Some(owner);
        }
        budget.charge(&record)?;
        node.components.entries.push(record);
    }
    node.components.status = inventory_status(&node.components.entries, duplicate);
    let (presence, ordinals) = rigidbody_state(&node.components.status, &node.components.entries);
    node.components.rigidbody_presence = presence;
    node.components.rigidbody_ordinals = ordinals;
    node.components.diagnostic=(node.components.status!=WitnessStatus::Resolved).then(||"Component list is not completely resolved with unique matching owners; no Rigidbody absence inferred".into());
    if transforms.len() != 1 || node.components.status != WitnessStatus::Resolved {
        node.children_status = if transforms.len() > 1 {
            WitnessStatus::Ambiguous
        } else {
            WitnessStatus::Unresolved
        };
        node.diagnostic =
            Some("Unique attached Transform requires a complete component inventory".into());
        return Ok((node, vec![]));
    }
    let (transform_key, transform) = transforms.remove(0);
    node.transform = Some(transform);
    budget.work(1)?;
    let transform = match read_data(source.tree(transform_key))? {
        Ok(t) => t,
        Err(e) => {
            node.children_status = WitnessStatus::Unsupported;
            node.diagnostic = Some(e);
            return Ok((node, vec![]));
        }
    };
    node.parent_transform = Some(
        link(
            source,
            budget,
            transform_key.0,
            field_unique(&transform, "m_Father"),
            Some(4),
        )?
        .0,
    );
    let children = match field_unique(&transform, "m_Children") {
        Ok(Some(TypeValue::Array(v))) if v.len() <= MAX_CHILDREN => v,
        Ok(Some(TypeValue::Array(_))) => {
            return Err("Witness child array exceeds4096 before expansion".into());
        }
        Ok(None) => {
            node.children_status = WitnessStatus::Missing;
            return Ok((node, vec![]));
        }
        _ => {
            node.children_status = WitnessStatus::Malformed;
            return Ok((node, vec![]));
        }
    };
    preflight_links(budget, children.len(), 3)?;
    node.children = Vec::with_capacity(children.len());
    let mut child_keys = Vec::with_capacity(children.len());
    let mut seen = BTreeSet::new();
    for (ordinal, raw) in children.iter().enumerate() {
        let (tf, tfkey) = link(source, budget, transform_key.0, Ok(Some(raw)), Some(4))?;
        let mut child = ChildWitness {
            ordinal,
            status: tf.status.clone(),
            transform: tf,
            game_object: None,
            parent_transform: None,
            node: None,
            diagnostic: None,
        };
        let mut next = None;
        if let Some(tfkey) = tfkey {
            budget.work(1)?;
            match read_data(source.tree(tfkey))? {
                Ok(tree) => {
                    let (owner, owner_key) = link(
                        source,
                        budget,
                        tfkey.0,
                        field_unique(&tree, "m_GameObject"),
                        Some(1),
                    )?;
                    let parent = link(
                        source,
                        budget,
                        tfkey.0,
                        field_unique(&tree, "m_Father"),
                        Some(4),
                    )?
                    .0;
                    if owner.status != WitnessStatus::Resolved {
                        child.status = WitnessStatus::Unresolved;
                    } else if !target_same(
                        &parent,
                        node.transform
                            .as_ref()
                            .and_then(|l| l.target.as_ref())
                            .ok_or("Missing verified source Transform")?,
                    ) {
                        child.status = WitnessStatus::ParentMismatch;
                    }
                    if !seen.insert(tfkey) {
                        child.status = WitnessStatus::Ambiguous;
                        child.diagnostic =
                            Some("Duplicate ordered child Transform reference".into());
                    }
                    child.game_object = Some(owner);
                    child.parent_transform = Some(parent);
                    next = owner_key;
                }
                Err(e) => {
                    child.status = WitnessStatus::Unsupported;
                    child.diagnostic = Some(e);
                }
            }
        }
        budget.charge(&child)?;
        node.children.push(child);
        child_keys.push(next);
    }
    node.children_status = if node
        .children
        .iter()
        .all(|c| c.status == WitnessStatus::Resolved)
    {
        WitnessStatus::Resolved
    } else {
        WitnessStatus::Unresolved
    };
    Ok((node, child_keys))
}

fn finalize_edges(nodes: &mut [NodeWitness], budget: &mut WorkBudget) -> ImportResult<Vec<String>> {
    let mut diagnostics = BTreeSet::new();
    let mut indegree = vec![0_usize; nodes.len()];
    for parent in 0..nodes.len() {
        for ordinal in 0..nodes[parent].children.len() {
            budget.work(1)?;
            if let Some(child) = nodes[parent].children[ordinal].node {
                indegree[child] = indegree[child]
                    .checked_add(1)
                    .ok_or("Witness indegree overflow")?;
                let expected = &nodes[parent].children[ordinal].transform;
                let actual = nodes[child].transform.as_ref();
                let verified = actual.is_some_and(|actual| {
                    actual.status == WitnessStatus::Resolved && actual.target == expected.target
                });
                if !verified {
                    nodes[parent].children[ordinal].status = WitnessStatus::OwnerMismatch;
                    nodes[parent].children[ordinal].diagnostic=Some("Child Transform is not the unique Transform attached to its claimed GameObject".into());
                }
            }
        }
        nodes[parent].children_status = if nodes[parent].children_status == WitnessStatus::Resolved
            && nodes[parent]
                .children
                .iter()
                .all(|c| c.status == WitnessStatus::Resolved)
        {
            WitnessStatus::Resolved
        } else {
            nodes[parent].children_status.clone()
        };
        if nodes[parent]
            .children
            .iter()
            .any(|c| c.status != WitnessStatus::Resolved)
            && nodes[parent].children_status == WitnessStatus::Resolved
        {
            nodes[parent].children_status = WitnessStatus::Unresolved;
        }
    }
    if indegree
        .iter()
        .enumerate()
        .any(|(i, n)| *n > 1 || (i == 0 && *n > 0))
    {
        diagnostics.insert(
            "Ambiguous source hierarchy: repeated child or multiple incoming parents".into(),
        );
    }
    let mut ready = VecDeque::new();
    for (i, n) in indegree.iter().enumerate() {
        if *n == 0 {
            ready.push_back(i);
        }
    }
    let mut processed = 0;
    while let Some(index) = ready.pop_front() {
        budget.work(1)?;
        processed += 1;
        for edge in &nodes[index].children {
            if let Some(child) = edge.node {
                indegree[child] -= 1;
                if indegree[child] == 0 {
                    ready.push_back(child);
                }
            }
        }
    }
    if processed != nodes.len() {
        diagnostics
            .insert("Cyclic source child hierarchy; runtime topology is not inferred".into());
    }
    Ok(diagnostics.into_iter().collect())
}
fn named_selection(
    nodes: &[NodeWitness],
    parent: usize,
    name: &str,
    budget: &mut WorkBudget,
) -> ImportResult<NameSelection> {
    budget.work(nodes[parent].children.len())?;
    let mut matches = Vec::new();
    let mut complete = nodes[parent].children_status == WitnessStatus::Resolved;
    for edge in &nodes[parent].children {
        if let Some(index) = edge.node {
            if let Some(observed) = nodes[index].name.value.as_deref() {
                if observed == name {
                    matches.push(index);
                }
            } else {
                complete = false;
            }
        } else {
            complete = false;
        }
    }
    let status = if matches.len() > 1 {
        NameSelectionStatus::Ambiguous
    } else if !complete {
        NameSelectionStatus::Unknown
    } else if matches.is_empty() {
        NameSelectionStatus::Absent
    } else {
        NameSelectionStatus::Unique
    };
    let result = NameSelection {
        parent_node: parent,
        name: name.into(),
        matches,
        status,
    };
    budget.charge(&result)?;
    Ok(result)
}
fn semantic_links(
    nodes: &[NodeWitness],
    budget: &mut WorkBudget,
) -> ImportResult<Vec<NameSelection>> {
    let mut out = Vec::new();
    for name in ["Model_0", "Decal", "Alive", "Dead", "Sections"] {
        out.push(named_selection(nodes, 0, name, budget)?);
    }
    let sections = out
        .last()
        .ok_or("Missing Sections selector")?
        .matches
        .clone();
    for parent in sections {
        for ordinal in 0..8 {
            if out.len() >= MAX_SELECTORS {
                return Err("Witness named selection budget exceeds256 before expansion".into());
            }
            let selection = named_selection(nodes, parent, &format!("Section_{ordinal}"), budget)?;
            for section in &selection.matches {
                if out.len() + 3 > MAX_SELECTORS {
                    return Err("Witness named selection budget exceeds256 before expansion".into());
                }
                out.push(named_selection(nodes, *section, "Alive", budget)?);
                out.push(named_selection(nodes, *section, "Dead", budget)?);
            }
            out.push(selection);
        }
    }
    Ok(out)
}
fn bind_colliders(
    nodes: &[NodeWitness],
    surfaces: &[ColliderSurface],
    queries: &[ColliderQueryRecord],
    budget: &mut WorkBudget,
) -> ImportResult<(Vec<ColliderWitnessBinding>, BTreeSet<usize>)> {
    let mut out = Vec::new();
    let mut contradictions = BTreeSet::new();
    budget.work(nodes.len())?;
    let node_index: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.game_object.key(), i))
        .collect();
    for (surface, query) in surfaces.iter().zip(queries) {
        let mut binding = ColliderWitnessBinding {
            collider: surface.collider.clone(),
            collision: surface.collision.clone(),
            owner_to_root: vec![],
            status: WitnessStatus::Resolved,
            diagnostic: None,
        };
        if query.query.hierarchy.owner_to_root.is_empty()
            || query.query.hierarchy.owner_to_root.len() > MAX_DEPTH
        {
            binding.status = WitnessStatus::Unresolved;
            binding.diagnostic = Some("C006 owner chain unavailable/oversized".into());
        } else {
            budget.work(query.query.hierarchy.owner_to_root.len())?;
            for source_node in &query.query.hierarchy.owner_to_root {
                if let Some(index) = node_index
                    .get(&(
                        source_node.game_object.serialized_file.as_str(),
                        source_node.game_object.path_id.as_str(),
                    ))
                    .copied()
                    .filter(|i| nodes[*i].game_object.matches(&source_node.game_object))
                {
                    let same_transform = nodes[index]
                        .transform
                        .as_ref()
                        .and_then(|l| l.target.as_ref())
                        .zip(source_node.transform.target.as_ref())
                        .is_some_and(|(node, source)| node.matches(source));
                    if !same_transform {
                        binding.status = WitnessStatus::OwnerMismatch;
                        binding.diagnostic =
                            Some("Witness Transform differs from C006 chain".into());
                    }
                    binding.owner_to_root.push(index);
                } else {
                    binding.status = WitnessStatus::Unresolved;
                    binding.diagnostic =
                        Some("C006 owner/root node is not resolved in source witness".into());
                    break;
                }
            }
            if binding.owner_to_root.last() != Some(&0)
                || !binding.owner_to_root.first().is_some_and(|i| {
                    query
                        .query
                        .owner
                        .target
                        .as_ref()
                        .is_some_and(|o| nodes[*i].game_object.matches(o))
                })
            {
                binding.status = WitnessStatus::OwnerMismatch;
                binding.diagnostic =
                    Some("Witness owner/root boundary differs from C006 source links".into());
            }
            for pair in binding.owner_to_root.windows(2) {
                if !nodes[pair[1]].children.iter().any(|child| {
                    child.node == Some(pair[0]) && child.status == WitnessStatus::Resolved
                }) {
                    binding.status = WitnessStatus::ParentMismatch;
                    binding.diagnostic = Some(
                        "Ordered child/reverse parent links do not confirm C006 owner chain".into(),
                    );
                }
            }
            if let Some(owner) = binding.owner_to_root.first()
                && !collider_member(&nodes[*owner], surface)
            {
                binding.status = WitnessStatus::OwnerMismatch;
                binding.diagnostic = Some(
                    "Accepted collider is not a unique reciprocal component of its claimed owner"
                        .into(),
                );
                contradictions.insert(*owner);
            }
        }
        budget.charge(&binding)?;
        out.push(binding);
    }
    Ok((out, contradictions))
}
fn collider_member(node: &NodeWitness, surface: &ColliderSurface) -> bool {
    node.components
        .entries
        .iter()
        .filter(|entry| {
            entry.component.status == WitnessStatus::Resolved
                && entry
                    .component
                    .target
                    .as_ref()
                    .is_some_and(|o| o.matches(&surface.collider))
                && entry.owner_matches_node == Some(true)
                && entry
                    .owner
                    .as_ref()
                    .is_some_and(|owner| target_same(owner, &node.game_object))
        })
        .count()
        == 1
}
fn build_witness(
    source: &mut impl WitnessSource,
    root: Key,
    surfaces: &[ColliderSurface],
    queries: &[ColliderQueryRecord],
    limits: WitnessLimits,
) -> ImportResult<PrefabRuntimeWitness> {
    limits.validate()?;
    surfaces::query::validate_query_links(surfaces, queries)?;
    let mut budget = WorkBudget {
        limits,
        links: 0,
        bytes: 0,
        work: 0,
    };
    budget.work(1)?;
    let object = read_data(source.object(root))?
        .map_err(|e| format!("Witness root identity unavailable: {e}"))?;
    if object.class_id != 1 {
        return Err("Source witness root is not GameObject class1".into());
    }
    let mut keys = BTreeMap::new();
    keys.insert(root, 0);
    let mut identities = vec![object];
    let mut nodes = vec![None];
    let mut pending = VecDeque::from([(root, 0_usize, 0_usize)]);
    let mut diagnostics = BTreeSet::new();
    while let Some((key, index, depth)) = pending.pop_front() {
        budget.work(1)?;
        let (mut node, children) = load_node(source, &mut budget, key, identities[index].clone())?;
        for (edge, next) in node.children.iter_mut().zip(children) {
            if let Some(next) = next {
                let next_index = if let Some(existing) = keys.get(&next) {
                    *existing
                } else {
                    if nodes.len() >= limits.nodes {
                        return Err("Witness node limit exceeded before node retention".into());
                    }
                    if depth + 1 >= MAX_DEPTH {
                        edge.status = WitnessStatus::Unsupported;
                        edge.diagnostic = Some("Witness source hierarchy exceeds64levels".into());
                        diagnostics.insert(
                            "Depth-limited source hierarchy; unknown descendants retained as links"
                                .into(),
                        );
                        continue;
                    }
                    let identity = edge
                        .game_object
                        .as_ref()
                        .and_then(|l| l.target.clone())
                        .ok_or("Resolved child lacks source identity")?;
                    let next_index = nodes.len();
                    keys.insert(next, next_index);
                    identities.push(identity);
                    nodes.push(None);
                    pending.push_back((next, next_index, depth + 1));
                    next_index
                };
                edge.node = Some(next_index);
            }
        }
        budget.charge(&node)?;
        nodes[index] = Some(node);
    }
    let mut nodes = nodes
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("Unprocessed witness nodes")?;
    diagnostics.extend(finalize_edges(&mut nodes, &mut budget)?);
    let named_links = semantic_links(&nodes, &mut budget)?;
    let (colliders, contradictions) = bind_colliders(&nodes, surfaces, queries, &mut budget)?;
    for owner in contradictions {
        nodes[owner].components.status = WitnessStatus::OwnerMismatch;
        nodes[owner].components.rigidbody_presence = RigidbodyPresence::Unknown;
        nodes[owner].components.diagnostic=Some("Accepted collider is missing or ambiguous in this owner component list; no Rigidbody absence inferred".into());
    }
    let result = PrefabRuntimeWitness {
        schema: 1,
        context: "authored_prefab_only_runtime_repairs_and_external_parent_not_applied",
        root_node: 0,
        nodes,
        named_links,
        colliders,
        diagnostics: diagnostics.into_iter().collect(),
        limits,
        usage: WitnessUsage {
            nodes: keys.len(),
            links: budget.links,
            metadata_bytes: budget.bytes,
            work_units: budget.work,
            hashed_bytes: source.hashed_bytes(),
        },
    };
    // Work counter and final envelope are separate checks. Post-link diagnostics,
    // context/usage/limits must also fit; no payload-size claim is inferred from
    // the earlier per-record work charges.
    WorkBudget {
        limits,
        links: 0,
        bytes: 0,
        work: 0,
    }
    .charge(&result)?;
    validate_witness_links(surfaces, queries, &result)?;
    Ok(result)
}
/// Verify exact source joins without changing existing C005/C006 DTOs or meaning.
pub fn validate_witness_links(
    surfaces: &[ColliderSurface],
    queries: &[ColliderQueryRecord],
    witness: &PrefabRuntimeWitness,
) -> ImportResult<()> {
    witness.limits.validate()?;
    surfaces::query::validate_query_links(surfaces, queries)?;
    if surfaces.len() != witness.colliders.len()
        || witness.nodes.is_empty()
        || witness.nodes.len() > witness.limits.nodes
        || witness.root_node != 0
        || witness.named_links.len() > MAX_SELECTORS
    {
        return Err("Witness count/root limits disagree with source companions".into());
    }
    let mut identities = BTreeSet::new();
    for node in &witness.nodes {
        if node.game_object.class_id != 1
            || !identities.insert(node.game_object.key())
            || node.children.len() > MAX_CHILDREN
            || node.components.entries.len() > MAX_COMPONENTS
        {
            return Err("Witness node identity/class/array limits are invalid".into());
        }
        if node
            .children
            .iter()
            .enumerate()
            .any(|(i, c)| c.ordinal != i || c.node.is_some_and(|n| n >= witness.nodes.len()))
            || node
                .components
                .entries
                .iter()
                .enumerate()
                .any(|(i, c)| c.ordinal != i)
        {
            return Err("Witness child/component order or node index is invalid".into());
        }
        if node.components.rigidbody_presence == RigidbodyPresence::ConfirmedAbsent
            && (node.components.status != WitnessStatus::Resolved
                || !node.components.rigidbody_ordinals.is_empty()
                || node.components.entries.iter().any(|c| {
                    c.component
                        .target
                        .as_ref()
                        .is_some_and(|o| o.class_id == 54)
                }))
        {
            return Err("Witness Rigidbody absence lacks complete component evidence".into());
        }
    }
    for selection in &witness.named_links {
        if selection.parent_node >= witness.nodes.len()
            || selection.matches.len() > MAX_CHILDREN
            || selection.matches.iter().any(|n| *n >= witness.nodes.len())
        {
            return Err("Witness named selection has an invalid source node index".into());
        }
    }
    for ((surface, query), binding) in surfaces.iter().zip(queries).zip(&witness.colliders) {
        if surface.collider != binding.collider
            || surface.collision != binding.collision
            || binding.owner_to_root.len() > MAX_DEPTH
            || binding
                .owner_to_root
                .iter()
                .any(|i| *i >= witness.nodes.len())
        {
            return Err("Witness source identity/range/path join mismatch".into());
        }
        if binding.status == WitnessStatus::Resolved {
            if binding.owner_to_root.len() != query.query.hierarchy.owner_to_root.len()
                || binding.owner_to_root.last() != Some(&0)
            {
                return Err("Resolved witness owner chain differs from source query".into());
            }
            for (index, source) in binding
                .owner_to_root
                .iter()
                .zip(&query.query.hierarchy.owner_to_root)
            {
                if !witness.nodes[*index]
                    .game_object
                    .matches(&source.game_object)
                {
                    return Err("Resolved witness node identity differs from source query".into());
                }
            }
            if !binding
                .owner_to_root
                .first()
                .is_some_and(|i| collider_member(&witness.nodes[*i], surface))
            {
                return Err(
                    "Resolved witness collider is missing or ambiguous in its owner inventory"
                        .into(),
                );
            }
        }
    }
    Ok(())
}
impl BundleReader {
    /// Full ordered prefab metadata, including authored inactive nodes. A source
    /// Rigidbody is not assumed to survive LevelObject runtime initialization.
    pub fn prefab_runtime_witness(
        &self,
        path: &str,
        prefab: &ImportedPrefab,
        limits: WitnessLimits,
    ) -> ImportResult<PrefabRuntimeWitness> {
        surfaces::validate_file_catalog(
            self.collection
                .serialized_files()
                .iter()
                .map(|f| f.path.as_str()),
        )?;
        surfaces::validate_ranges(
            &prefab.collider_surfaces,
            prefab.boxes.len(),
            prefab.triangles.len(),
        )?;
        let root = self.container(path, 1)?;
        let mut source = reader::ReaderSource::new(self, limits);
        build_witness(
            &mut source,
            root,
            &prefab.collider_surfaces,
            &prefab.collider_queries,
            limits,
        )
    }
}

#[cfg(test)]
mod tests;
