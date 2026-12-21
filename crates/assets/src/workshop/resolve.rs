//! Pure resolution of caller-inventoried Workshop identities. No file discovery,
//! Steam ownership checks, dependency-field guessing or runtime loading happens here.
use crate::{
    dependency_graph::{Node, Reader, Reference, Source, Status},
    source::canonical_guid,
};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Debug)]
pub struct PackageInput {
    pub node: Node,
    pub item_id: String,
    pub required_items: Vec<ItemReference>,
    pub assets: Vec<AssetInput>,
}

#[derive(Clone, Debug)]
pub struct ItemReference {
    /// The actual metadata field supplying this reference, including its index.
    pub field: String,
    pub item_id: String,
}

#[derive(Clone, Debug)]
pub struct AssetInput {
    pub node: Node,
    pub guid: Option<String>,
    pub references: Vec<GuidReference>,
}

#[derive(Clone, Debug)]
pub struct GuidReference {
    /// The actual, explicitly recognized asset-reference field.
    pub field: String,
    pub guid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Conflict {
    pub kind: String,
    pub identity: String,
    pub candidates: Vec<String>,
}

#[derive(Debug)]
pub struct Resolution {
    pub roots: Vec<String>,
    pub nodes: BTreeMap<String, Node>,
    pub conflicts: Vec<Conflict>,
    pub diagnostics: Vec<String>,
}

type Index = BTreeMap<String, Vec<String>>;

/// Index every candidate before resolving references. Input node identities must
/// be distinct even when their claimed item IDs or asset GUIDs conflict. No
/// source wins based on discovery order, filename, identical bytes or thread count.
/// The inventory caller bounds input sizes; the graph auditor bounds traversal.
pub fn resolve(mut packages: Vec<PackageInput>) -> Result<Resolution, String> {
    packages.sort_by(|a, b| a.node.id.cmp(&b.node.id));
    let mut nodes = BTreeMap::new();
    let mut roots = Vec::new();
    let mut item_index = Index::new();
    let mut guid_index = Index::new();
    let mut item_requests = Vec::new();
    let mut guid_requests = Vec::new();
    for mut package in packages {
        let item = canonical_item(&package.item_id)
            .ok_or_else(|| format!("Invalid package published item ID {:?}", package.item_id))?;
        let owner = package.node.id.clone();
        item_index.entry(item).or_default().push(owner.clone());
        roots.push(owner.clone());
        for reference in package.required_items {
            item_requests.push((owner.clone(), reference));
        }
        package.assets.sort_by(|a, b| a.node.id.cmp(&b.node.id));
        for (index, asset) in package.assets.into_iter().enumerate() {
            let id = asset.node.id.clone();
            package.node.references.push(Reference {
                slot: format!("assets/{index}"),
                target: id.clone(),
            });
            let mut node = asset.node;
            if let Some(raw) = asset.guid {
                if let Some(guid) = canonical_guid(&raw) {
                    guid_index.entry(guid).or_default().push(id.clone());
                } else {
                    node.status = Status::Unresolved;
                    node.diagnostics.push(format!(
                        "Invalid asset GUID {raw:?}; no GUID identity was registered"
                    ));
                }
            }
            for reference in asset.references {
                guid_requests.push((id.clone(), reference));
            }
            insert_input(&mut nodes, node)?;
        }
        insert_input(&mut nodes, package.node)?;
    }
    let mut conflicts = Vec::new();
    for (kind, index) in [("item_id", &mut item_index), ("guid", &mut guid_index)] {
        for (identity, candidates) in index {
            candidates.sort();
            if candidates.len() > 1 {
                conflicts.push(Conflict {
                    kind: kind.into(),
                    identity: identity.clone(),
                    candidates: candidates.clone(),
                });
                let message = format!(
                    "Conflicting {kind} {identity}; no candidate selected: {} candidates; see conflicts",
                    candidates.len()
                );
                for id in candidates {
                    fail(&mut nodes, id, message.clone())?;
                }
            }
        }
    }
    item_requests
        .sort_by(|a, b| (&a.0, &a.1.field, &a.1.item_id).cmp(&(&b.0, &b.1.field, &b.1.item_id)));
    for (owner, reference) in item_requests {
        let Some(identity) = canonical_item(&reference.item_id) else {
            fail(
                &mut nodes,
                &owner,
                format!(
                    "Invalid published item reference in {}: {:?}",
                    reference.field, reference.item_id
                ),
            )?;
            continue;
        };
        resolve_reference(
            &mut nodes,
            &item_index,
            &owner,
            &format!("required_item/{}", reference.field),
            "item",
            &identity,
        )?;
    }
    guid_requests.sort_by(|a, b| (&a.0, &a.1.field, &a.1.guid).cmp(&(&b.0, &b.1.field, &b.1.guid)));
    for (owner, reference) in guid_requests {
        let Some(identity) = canonical_guid(&reference.guid) else {
            fail(
                &mut nodes,
                &owner,
                format!(
                    "Invalid GUID reference in {}: {:?}",
                    reference.field, reference.guid
                ),
            )?;
            continue;
        };
        resolve_reference(
            &mut nodes,
            &guid_index,
            &owner,
            &format!("guid/{}", reference.field),
            "guid",
            &identity,
        )?;
    }
    // Keep invalid claims in the indexes so conflicts stay visible, then propagate
    // unresolved dependencies through the complete graph in linear work.
    propagate_unresolved(&mut nodes);
    roots.sort();
    conflicts.sort_by(|a, b| (&a.kind, &a.identity).cmp(&(&b.kind, &b.identity)));
    let mut diagnostics = Vec::new();
    for node in nodes.values_mut() {
        node.references.sort();
        // Keep authored duplicate edges for the generic auditor's diagnostics.
        node.diagnostics.sort();
        node.diagnostics.dedup();
        diagnostics.extend(
            node.diagnostics
                .iter()
                .map(|message| format!("{}: {message}", node.id)),
        );
    }
    diagnostics.sort();
    diagnostics.dedup();
    Ok(Resolution {
        roots,
        nodes,
        conflicts,
        diagnostics,
    })
}

impl Reader for Resolution {
    fn source(&self, id: &str) -> Source {
        self.nodes
            .get(id)
            .map(|node| node.source.clone())
            .unwrap_or_else(|| unavailable_source(id))
    }
    fn read_node(&self, id: &str) -> Result<Node, String> {
        self.nodes
            .get(id)
            .cloned()
            .ok_or_else(|| "No node in the selected Workshop inventory".into())
    }
}

fn canonical_item(raw: &str) -> Option<String> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>()
        .ok()
        .filter(|value| *value != 0)
        .map(|value| value.to_string())
}

fn insert_input(nodes: &mut BTreeMap<String, Node>, node: Node) -> Result<(), String> {
    if node.id.is_empty() {
        return Err("Input node ID must not be empty".into());
    }
    if node.id.starts_with("missing:item:") || node.id.starts_with("missing:guid:") {
        return Err(format!(
            "Synthetic missing identity namespace collides with input node ID {}",
            node.id
        ));
    }
    if nodes.contains_key(&node.id) {
        return Err(format!("Duplicate input node ID {}", node.id));
    }
    nodes.insert(node.id.clone(), node);
    Ok(())
}

fn fail(nodes: &mut BTreeMap<String, Node>, id: &str, message: String) -> Result<(), String> {
    let node = nodes
        .get_mut(id)
        .ok_or_else(|| format!("Resolver source node is absent: {id}"))?;
    node.status = Status::Unresolved;
    node.diagnostics.push(message);
    Ok(())
}

fn resolve_reference(
    nodes: &mut BTreeMap<String, Node>,
    index: &Index,
    owner: &str,
    slot: &str,
    kind: &str,
    identity: &str,
) -> Result<(), String> {
    let target = match index.get(identity).map(Vec::as_slice) {
        Some([only]) => {
            let target = only.clone();
            if kind == "item"
                && nodes
                    .get(&target)
                    .and_then(|n| n.facts.get("asset_definitions"))
                    .and_then(serde_json::Value::as_u64)
                    == Some(0)
            {
                fail(
                    nodes,
                    owner,
                    format!(
                        "{slot}: item {identity} directory exists but contains no valid asset definitions; SDK AssetOrigin availability remains unverified"
                    ),
                )?;
            }
            target
        }
        Some(candidates) => {
            return fail(
                nodes,
                owner,
                format!(
                    "Ambiguous {kind} reference {identity} in {slot}; no candidate selected: {} candidates; see conflicts",
                    candidates.len()
                ),
            );
        }
        None => {
            let missing = format!("missing:{kind}:{identity}");
            let message = format!(
                "Missing {kind} {identity} in the selected inventory; source/version/fingerprint unavailable; rights not assessed"
            );
            if let Some(existing) = nodes.get(&missing) {
                if existing.kind != format!("missing_{kind}")
                    || existing.source != unavailable_source(&missing)
                {
                    return Err(format!(
                        "Synthetic missing identity collides with input node ID {missing}"
                    ));
                }
            } else {
                nodes.insert(
                    missing.clone(),
                    Node {
                        id: missing.clone(),
                        kind: format!("missing_{kind}"),
                        status: Status::Unresolved,
                        source: unavailable_source(&missing),
                        object_sha256: None,
                        facts: BTreeMap::new(),
                        references: Vec::new(),
                        diagnostics: vec![message.clone()],
                    },
                );
            }
            fail(nodes, owner, format!("{slot}: {message}"))?;
            missing
        }
    };
    let node = nodes
        .get_mut(owner)
        .ok_or_else(|| format!("Resolver source node is absent: {owner}"))?;
    node.references.push(Reference {
        slot: slot.into(),
        target,
    });
    Ok(())
}

fn unavailable_source(id: &str) -> Source {
    Source {
        kind: "workshop".into(),
        version: "unavailable".into(),
        path: format!("{id} (source evidence missing)"),
        sha256: String::new(),
    }
}

fn propagate_unresolved(nodes: &mut BTreeMap<String, Node>) {
    let mut reverse = BTreeMap::<String, Vec<String>>::new();
    for (owner, node) in nodes.iter() {
        for reference in &node.references {
            reverse
                .entry(reference.target.clone())
                .or_default()
                .push(owner.clone());
        }
    }
    let mut pending: VecDeque<_> = nodes
        .iter()
        .filter(|(_, n)| n.status == Status::Unresolved)
        .map(|(id, _)| id.clone())
        .collect();
    while let Some(target) = pending.pop_front() {
        for owner in reverse.get(&target).into_iter().flatten() {
            if let Some(node) = nodes.get_mut(owner)
                && node.status != Status::Unresolved
            {
                node.status = Status::Unresolved;
                node.diagnostics.push(format!(
                    "Dependency {target} is unresolved; this node is not locally validated"
                ));
                pending.push_back(owner.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dependency_graph::{Budget, audit};
    use serde_json::json;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "1123456789abcdef0123456789abcdef";
    const C: &str = "2123456789abcdef0123456789abcdef";

    fn node(id: &str) -> Node {
        Node {
            id: id.into(),
            kind: "synthetic_metadata".into(),
            status: Status::Pending,
            source: Source {
                kind: "workshop".into(),
                version: "fixture-v1".into(),
                path: format!("{id}.dat"),
                sha256: "1".repeat(64),
            },
            object_sha256: None,
            facts: BTreeMap::from([
                (
                    "identity_evidence".into(),
                    json!("caller_declared_unverified"),
                ),
                ("rights_status".into(), json!("not_assessed")),
            ]),
            references: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
    fn asset(id: &str, guid: Option<&str>, target: Option<&str>) -> AssetInput {
        AssetInput {
            node: node(id),
            guid: guid.map(str::to_owned),
            references: target
                .map(|guid| GuidReference {
                    field: "ConfirmedGuidField".into(),
                    guid: guid.into(),
                })
                .into_iter()
                .collect(),
        }
    }
    fn package(id: &str, item: &str, assets: Vec<AssetInput>, required: &[&str]) -> PackageInput {
        PackageInput {
            node: node(id),
            item_id: item.into(),
            required_items: required
                .iter()
                .enumerate()
                .map(|(index, id)| ItemReference {
                    field: format!("RequiredWorkshopFileIds/{index}"),
                    item_id: (*id).into(),
                })
                .collect(),
            assets,
        }
    }
    fn target<'a>(resolution: &'a Resolution, id: &str, slot: &str) -> Option<&'a str> {
        resolution.nodes[id]
            .references
            .iter()
            .find(|reference| reference.slot == slot)
            .map(|reference| reference.target.as_str())
    }

    #[test]
    fn unique_item_and_shared_guid_references_resolve_without_ownership_claims() {
        let resolution = resolve(vec![
            package("p1", "1", vec![asset("a", Some(A), Some(B))], &["2"]),
            package("p2", "2", vec![asset("b", Some(B), None)], &[]),
            package("p3", "3", vec![asset("c", Some(C), Some(B))], &[]),
        ])
        .unwrap();
        assert_eq!(
            target(&resolution, "p1", "required_item/RequiredWorkshopFileIds/0"),
            Some("p2")
        );
        assert_eq!(
            target(&resolution, "a", "guid/ConfirmedGuidField"),
            Some("b")
        );
        assert_eq!(
            target(&resolution, "c", "guid/ConfirmedGuidField"),
            Some("b")
        );
        assert_eq!(resolution.nodes["b"].status, Status::Pending);
        assert_eq!(resolution.nodes["b"].facts["rights_status"], "not_assessed");
        assert!(resolution.conflicts.is_empty());
        let manifest = audit(&resolution.roots, &resolution, 2, Budget::default()).unwrap();
        assert!(
            !manifest
                .diagnostics
                .iter()
                .any(|message| message.contains("cycle"))
        );
    }

    #[test]
    fn missing_targets_are_explicit_shared_nodes_with_unavailable_fingerprints() {
        let resolution = resolve(vec![package(
            "p",
            "1",
            vec![asset("a", Some(A), Some(B)), asset("c", Some(C), Some(B))],
            &["18446744073709551615"],
        )])
        .unwrap();
        for id in [
            "missing:item:18446744073709551615".to_owned(),
            format!("missing:guid:{B}"),
        ] {
            let missing = &resolution.nodes[&id];
            assert_eq!(missing.status, Status::Unresolved);
            assert!(missing.source.sha256.is_empty());
            assert_eq!(missing.source.version, "unavailable");
            assert!(missing.object_sha256.is_none());
            assert!(missing.diagnostics[0].contains("selected inventory"));
        }
        assert_eq!(resolution.nodes["a"].status, Status::Unresolved);
        assert_eq!(resolution.nodes["c"].status, Status::Unresolved);
        assert_eq!(resolution.nodes.len(), 5);
        let manifest = audit(&resolution.roots, &resolution, 1, Budget::default()).unwrap();
        assert_eq!(manifest.nodes.len(), resolution.nodes.len());
    }

    #[test]
    fn duplicate_items_and_guids_preserve_all_candidates_and_never_choose_one() {
        let resolution = resolve(vec![
            package("first", "00042", vec![asset("a", Some(A), None)], &[]),
            package("second", "42", vec![asset("b", Some(A), None)], &[]),
            package("consumer", "7", vec![asset("c", Some(C), Some(A))], &["42"]),
        ])
        .unwrap();
        assert_eq!(resolution.nodes.len(), 6);
        assert_eq!(resolution.conflicts.len(), 2);
        assert_eq!(resolution.conflicts[0].kind, "guid");
        assert_eq!(resolution.conflicts[0].candidates, ["a", "b"]);
        assert_eq!(resolution.conflicts[1].identity, "42");
        assert_eq!(resolution.conflicts[1].candidates, ["first", "second"]);
        for id in ["first", "second", "a", "b", "consumer", "c"] {
            assert_eq!(resolution.nodes[id].status, Status::Unresolved, "{id}");
        }
        assert!(target(&resolution, "c", "guid/ConfirmedGuidField").is_none());
        assert!(
            target(
                &resolution,
                "consumer",
                "required_item/RequiredWorkshopFileIds/0"
            )
            .is_none()
        );
    }

    #[test]
    fn conflict_diagnostics_do_not_repeat_long_candidate_lists() {
        let assets = (0..256)
            .map(|i| {
                asset(
                    &format!("candidate-{i:03}-{}", "x".repeat(900)),
                    Some(A),
                    None,
                )
            })
            .collect();
        let resolution = resolve(vec![package("owner", "1", assets, &[])]).unwrap();
        assert_eq!(resolution.conflicts.len(), 1);
        assert_eq!(resolution.conflicts[0].candidates.len(), 256);
        for id in &resolution.conflicts[0].candidates {
            let diagnostics = &resolution.nodes[id].diagnostics;
            assert!(diagnostics.iter().all(|d| d.len() < 256));
            assert!(diagnostics.iter().all(|d| !d.contains("candidate-")));
        }
    }

    #[test]
    fn shuffled_inventory_and_worker_counts_produce_identical_manifests() {
        let packages = vec![
            package(
                "p1",
                "1",
                vec![asset("z", Some(A), Some(B)), asset("a", None, None)],
                &["2", "3"],
            ),
            package("p2", "2", vec![asset("b", Some(B), None)], &[]),
        ];
        let first = resolve(packages.clone()).unwrap();
        let mut shuffled = packages;
        shuffled.reverse();
        for package in &mut shuffled {
            package.assets.reverse();
            package.required_items.reverse();
            for asset in &mut package.assets {
                asset.references.reverse();
            }
        }
        let second = resolve(shuffled).unwrap();
        assert_eq!(first.conflicts, second.conflicts);
        assert_eq!(first.diagnostics, second.diagnostics);
        let expected =
            serde_json::to_vec_pretty(&audit(&first.roots, &first, 1, Budget::default()).unwrap())
                .unwrap();
        for workers in [1, 2, 4] {
            let manifest = audit(&second.roots, &second, workers, Budget::default()).unwrap();
            assert_eq!(expected, serde_json::to_vec_pretty(&manifest).unwrap());
        }
    }

    #[test]
    fn self_and_asset_dependency_cycles_remain_reachable_for_the_generic_auditor() {
        let resolution = resolve(vec![package(
            "p",
            "18446744073709551615",
            vec![asset("a", Some(A), Some(B)), asset("b", Some(B), Some(A))],
            &["18446744073709551615"],
        )])
        .unwrap();
        assert_eq!(
            target(&resolution, "p", "required_item/RequiredWorkshopFileIds/0"),
            Some("p")
        );
        let manifest = audit(&resolution.roots, &resolution, 4, Budget::default()).unwrap();
        assert!(
            manifest
                .diagnostics
                .contains(&"cycle reference: p -> p".into())
        );
        assert!(
            manifest
                .diagnostics
                .contains(&"cycle reference: b -> a".into())
        );
    }

    #[test]
    fn malformed_identities_and_duplicate_node_ids_never_silently_replace_nodes() {
        for invalid in ["0", "-1", "+1", " 1", "18446744073709551616", ""] {
            assert!(resolve(vec![package("p", invalid, vec![], &[])]).is_err());
        }
        assert!(
            resolve(vec![package(
                "same",
                "1",
                vec![asset("same", None, None)],
                &[]
            )])
            .unwrap_err()
            .contains("Duplicate input node")
        );
        let resolution = resolve(vec![package(
            "p",
            "1",
            vec![asset("bad", Some("not-a-guid"), Some("invalid"))],
            &["+2"],
        )])
        .unwrap();
        assert_eq!(resolution.nodes["bad"].status, Status::Unresolved);
        assert_eq!(resolution.nodes["p"].status, Status::Unresolved);
        assert_eq!(resolution.nodes.len(), 2);
        let absent_guid = resolve(vec![package(
            "p",
            "1",
            vec![asset("legacy", None, None)],
            &[],
        )])
        .unwrap();
        assert_eq!(absent_guid.nodes["legacy"].status, Status::Pending);
    }

    #[test]
    fn synthetic_missing_id_cannot_overwrite_an_authored_node() {
        let result = resolve(vec![package(
            "p",
            "1",
            vec![asset("missing:item:2", None, None)],
            &["2"],
        )]);
        assert!(result.unwrap_err().contains("collides with input node"));
    }
}
