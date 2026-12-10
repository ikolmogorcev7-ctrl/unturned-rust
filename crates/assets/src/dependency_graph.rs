//! Shared deterministic, metadata-only dependency traversal. Readers own format parsing
//! and must not put raw geometry, image payloads or shader programs in `facts`.
use rayon::prelude::*;
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Supported,
    Pending,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub kind: String,
    pub version: String,
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Reference {
    pub slot: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub status: Status,
    pub source: Source,
    pub object_sha256: Option<String>,
    pub facts: BTreeMap<String, serde_json::Value>,
    pub references: Vec<Reference>,
    pub diagnostics: Vec<String>,
}

/// A read-only adapter. A missing reference still needs its known source
/// provenance, supplied by `source`, without inventing the target's contents.
pub trait Reader: Sync {
    fn source(&self, id: &str) -> Source;
    fn read_node(&self, id: &str) -> Result<Node, String>;
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub max_nodes: usize,
    /// Counts authored references before deduplication to bound malformed input.
    pub max_edges: usize,
    /// Total serialized bytes of all fact maps, including JSON punctuation.
    pub max_fact_bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_nodes: 4096,
            max_edges: 32_768,
            max_fact_bytes: 4 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Manifest {
    pub schema: u32,
    pub roots: Vec<String>,
    pub nodes: Vec<Node>,
    pub diagnostics: Vec<String>,
}

/// Traverse each unique identity once. Parallel reads are merged in sorted
/// frontiers, so results and the first budget error do not depend on scheduling.
/// Worker count and elapsed time deliberately do not enter the manifest.
pub fn audit<R: Reader>(
    roots: &[String],
    reader: &R,
    workers: u16,
    budget: Budget,
) -> Result<Manifest, String> {
    if !(1..=64).contains(&workers) {
        return Err("audit workers must be between 1 and 64".into());
    }
    let mut diagnostics = Vec::new();
    let mut scheduled = BTreeSet::new();
    for root in roots {
        if !scheduled.insert(root.clone()) {
            diagnostics.push(format!("duplicate root: {root}"));
        }
        if scheduled.len() > budget.max_nodes {
            return Err(format!(
                "audit node budget exceeded (limit {})",
                budget.max_nodes
            ));
        }
    }
    let roots: Vec<_> = scheduled.iter().cloned().collect();
    let mut frontier = roots.clone();
    let mut nodes = BTreeMap::new();
    let mut edge_count = 0_usize;
    let mut fact_bytes = 0_usize;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(usize::from(workers))
        .build()
        .map_err(|error| format!("could not create audit worker pool: {error}"))?;
    while !frontier.is_empty() {
        let mut next = BTreeSet::new();
        // Validate each bounded batch before reading more of a broad frontier.
        // Otherwise all returned fact maps could accumulate before the first
        // global byte/edge budget check. Readers still bound one parsed node.
        for batch in frontier.chunks(usize::from(workers)) {
            let results: Vec<_> =
                pool.install(|| batch.par_iter().map(|id| reader.read_node(id)).collect());
            for (requested, result) in batch.iter().zip(results) {
                let mut node = match result {
                    Ok(node) if node.id == *requested => node,
                    Ok(node) => unresolved(
                        requested,
                        reader,
                        format!(
                            "reader identity mismatch: requested {requested}, returned {}",
                            node.id
                        ),
                    ),
                    Err(error) => unresolved(requested, reader, format!("unresolved: {error}")),
                };
                edge_count = edge_count
                    .checked_add(node.references.len())
                    .filter(|count| *count <= budget.max_edges)
                    .ok_or_else(|| {
                        format!("audit edge budget exceeded (limit {})", budget.max_edges)
                    })?;
                let mut counter = FactCounter {
                    bytes: 0,
                    remaining: budget.max_fact_bytes.saturating_sub(fact_bytes),
                };
                serde_json::to_writer(&mut counter, &node.facts).map_err(|_| {
                    format!(
                        "audit fact byte budget exceeded (limit {})",
                        budget.max_fact_bytes
                    )
                })?;
                fact_bytes += counter.bytes;
                node.references.sort();
                for pair in node.references.windows(2) {
                    if pair[0] == pair[1] {
                        node.diagnostics.push(format!(
                            "duplicate reference: {} -> {}",
                            pair[0].slot, pair[0].target
                        ));
                    }
                }
                node.references.dedup();
                for reference in &node.references {
                    if scheduled.insert(reference.target.clone()) {
                        if scheduled.len() > budget.max_nodes {
                            return Err(format!(
                                "audit node budget exceeded (limit {})",
                                budget.max_nodes
                            ));
                        }
                        next.insert(reference.target.clone());
                    }
                }
                node.diagnostics.sort();
                node.diagnostics.dedup();
                for diagnostic in &node.diagnostics {
                    diagnostics.push(format!("{}: {diagnostic}", node.id));
                }
                nodes.insert(requested.clone(), node);
            }
        }
        frontier = next.into_iter().collect();
    }
    for (from, target) in cycle_edges(&nodes) {
        let message = format!("cycle reference: {from} -> {target}");
        diagnostics.push(message.clone());
        if let Some(node) = nodes.get_mut(&from) {
            node.diagnostics.push(message);
            node.diagnostics.sort();
            node.diagnostics.dedup();
        }
    }
    diagnostics.sort();
    diagnostics.dedup();
    Ok(Manifest {
        schema: 1,
        roots,
        nodes: nodes.into_values().collect(),
        diagnostics,
    })
}

fn unresolved<R: Reader>(id: &str, reader: &R, diagnostic: String) -> Node {
    Node {
        id: id.into(),
        kind: "unresolved".into(),
        status: Status::Unresolved,
        source: reader.source(id),
        object_sha256: None,
        facts: BTreeMap::new(),
        references: Vec::new(),
        diagnostics: vec![diagnostic],
    }
}

/// Iterative DFS uses a gray (active) state to distinguish cycles from shared
/// dependencies. It reports back edges, without enumerating exponentially many
/// possible paths through one cycle or recursing on an untrusted graph.
fn cycle_edges(nodes: &BTreeMap<String, Node>) -> BTreeSet<(String, String)> {
    let ids: Vec<_> = nodes.keys().collect();
    let indices: BTreeMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    let adjacency: Vec<Vec<usize>> = nodes
        .values()
        .map(|node| {
            let mut targets: Vec<_> = node
                .references
                .iter()
                .filter_map(|reference| indices.get(reference.target.as_str()).copied())
                .collect();
            targets.sort_unstable();
            targets.dedup();
            targets
        })
        .collect();
    let mut colors = vec![0_u8; ids.len()];
    let mut cycles = BTreeSet::new();
    for start in 0..ids.len() {
        if colors[start] != 0 {
            continue;
        }
        colors[start] = 1;
        let mut stack = vec![(start, 0_usize)];
        while let Some((at, next)) = stack.pop() {
            let Some(&target) = adjacency[at].get(next) else {
                colors[at] = 2;
                continue;
            };
            stack.push((at, next + 1));
            match colors[target] {
                0 => {
                    colors[target] = 1;
                    stack.push((target, 0));
                }
                1 => {
                    cycles.insert((ids[at].as_str().to_owned(), ids[target].as_str().to_owned()));
                }
                _ => {}
            }
        }
    }
    cycles
}

/// Count encoded facts without materializing another potentially large buffer.
struct FactCounter {
    bytes: usize,
    remaining: usize,
}
impl Write for FactCounter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.len() > self.remaining {
            return Err(io::Error::other("audit fact budget exceeded"));
        }
        self.bytes += buffer.len();
        self.remaining -= buffer.len();
        Ok(buffer.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(BTreeMap<String, Node>);
    impl Reader for Fixture {
        fn source(&self, _id: &str) -> Source {
            source()
        }
        fn read_node(&self, id: &str) -> Result<Node, String> {
            self.0
                .get(id)
                .cloned()
                .ok_or_else(|| "missing target".into())
        }
    }

    fn source() -> Source {
        Source {
            kind: "synthetic".into(),
            version: "fixture-v1".into(),
            path: "test.bundle".into(),
            sha256: "1".repeat(64),
        }
    }
    fn node(id: &str, references: &[(&str, &str)]) -> Node {
        Node {
            id: id.into(),
            kind: "fixture_metadata".into(),
            status: Status::Supported,
            source: source(),
            object_sha256: Some("2".repeat(64)),
            facts: BTreeMap::new(),
            references: references
                .iter()
                .map(|(slot, target)| Reference {
                    slot: (*slot).into(),
                    target: (*target).into(),
                })
                .collect(),
            diagnostics: Vec::new(),
        }
    }
    fn fixture(nodes: Vec<Node>) -> Fixture {
        Fixture(
            nodes
                .into_iter()
                .map(|node| (node.id.clone(), node))
                .collect(),
        )
    }
    fn run(roots: &[&str], fixture: &Fixture, budget: Budget) -> Result<Manifest, String> {
        audit(
            &roots.iter().map(|id| (*id).into()).collect::<Vec<_>>(),
            fixture,
            1,
            budget,
        )
    }

    #[test]
    fn manifest_is_identical_at_one_two_four_workers_with_missing_cycle_and_duplicates() {
        let fixture = fixture(vec![
            node(
                "a",
                &[
                    ("shared", "shared"),
                    ("material", "b"),
                    ("missing", "missing"),
                    ("material", "b"),
                ],
            ),
            node("b", &[("shared", "shared"), ("cycle", "a")]),
            node("shared", &[]),
        ]);
        let roots = vec!["a".into(), "a".into()];
        let manifests: Vec<_> = [1, 2, 4]
            .into_iter()
            .map(|workers| audit(&roots, &fixture, workers, Budget::default()).unwrap())
            .collect();
        let bytes: Vec<_> = manifests
            .iter()
            .map(|manifest| serde_json::to_vec_pretty(manifest).unwrap())
            .collect();
        assert_eq!(bytes[0], bytes[1]);
        assert_eq!(bytes[0], bytes[2]);
        let manifest = &manifests[0];
        assert_eq!(manifest.roots, ["a"]);
        assert_eq!(
            manifest
                .nodes
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "missing", "shared"]
        );
        assert_eq!(manifest.nodes[0].references.len(), 3);
        assert_eq!(manifest.nodes[2].status, Status::Unresolved);
        assert_eq!(manifest.nodes[2].source, source());
        assert!(manifest.nodes[2].object_sha256.is_none());
        assert!(manifest.diagnostics.contains(&"duplicate root: a".into()));
        assert!(
            manifest
                .diagnostics
                .contains(&"a: duplicate reference: material -> b".into())
        );
        assert!(
            manifest
                .diagnostics
                .contains(&"missing: unresolved: missing target".into())
        );
        assert!(
            manifest
                .diagnostics
                .contains(&"cycle reference: b -> a".into())
        );
    }

    #[test]
    fn shared_dependencies_are_not_cycles_and_self_reference_is_a_cycle() {
        let reader = fixture(vec![
            node("a", &[("left", "b"), ("right", "c")]),
            node("b", &[("texture", "d")]),
            node("c", &[("texture", "d")]),
            node("d", &[]),
        ]);
        let manifest = run(&["a"], &reader, Budget::default()).unwrap();
        assert!(manifest.diagnostics.is_empty());
        assert_eq!(manifest.nodes.len(), 4);
        let reader = fixture(vec![node("self", &[("loop", "self")])]);
        let manifest = run(&["self"], &reader, Budget::default()).unwrap();
        assert_eq!(manifest.diagnostics, ["cycle reference: self -> self"]);
    }

    #[test]
    fn mismatched_returned_identity_cannot_replace_the_requested_identity() {
        let reader = Fixture(BTreeMap::from([("requested".into(), node("wrong", &[]))]));
        let manifest = run(&["requested"], &reader, Budget::default()).unwrap();
        assert_eq!(manifest.nodes.len(), 1);
        assert_eq!(manifest.nodes[0].id, "requested");
        assert_eq!(manifest.nodes[0].status, Status::Unresolved);
        assert!(manifest.nodes[0].diagnostics[0].contains("identity mismatch"));
    }

    #[test]
    fn budgets_count_missing_nodes_authored_edges_and_total_encoded_facts() {
        let reader = fixture(vec![node("a", &[("missing", "missing")])]);
        let budget = Budget {
            max_nodes: 1,
            ..Budget::default()
        };
        assert!(
            run(&["a"], &reader, budget)
                .unwrap_err()
                .contains("node budget")
        );
        let reader = fixture(vec![node("a", &[("same", "b"), ("same", "b")])]);
        let budget = Budget {
            max_edges: 1,
            ..Budget::default()
        };
        assert!(
            run(&["a"], &reader, budget)
                .unwrap_err()
                .contains("edge budget")
        );
        let reader = fixture(vec![node("a", &[]), node("b", &[])]);
        let budget = Budget {
            max_fact_bytes: 3,
            ..Budget::default()
        };
        assert!(
            run(&["a", "b"], &reader, budget)
                .unwrap_err()
                .contains("fact byte budget")
        );
        let budget = Budget {
            max_fact_bytes: 4,
            ..Budget::default()
        };
        assert!(run(&["b", "a"], &reader, budget).is_ok());
        let mut large = node("large", &[]);
        large.facts.insert("name".into(), json!("n".repeat(128)));
        let reader = fixture(vec![large]);
        assert!(
            run(&["large"], &reader, budget)
                .unwrap_err()
                .contains("fact byte budget")
        );
    }

    #[test]
    fn invalid_workers_and_excess_roots_fail_and_empty_input_is_valid() {
        let fixture = fixture(Vec::new());
        for workers in [0, 65] {
            assert!(audit(&[], &fixture, workers, Budget::default()).is_err());
        }
        let budget = Budget {
            max_nodes: 0,
            max_edges: 0,
            max_fact_bytes: 0,
        };
        assert!(run(&["a"], &fixture, budget).is_err());
        let manifest = run(&[], &fixture, budget).unwrap();
        assert!(manifest.nodes.is_empty());
        assert!(manifest.roots.is_empty());
        assert!(manifest.diagnostics.is_empty());
    }

    #[test]
    fn fact_budget_stops_reading_a_broad_frontier_before_retaining_all_results() {
        struct CountingReader(AtomicUsize);
        impl Reader for CountingReader {
            fn source(&self, _id: &str) -> Source {
                source()
            }
            fn read_node(&self, id: &str) -> Result<Node, String> {
                self.0.fetch_add(1, Ordering::Relaxed);
                let mut value = node(id, &[]);
                if id == "root" {
                    value.references = (0..128)
                        .map(|index| Reference {
                            slot: format!("child/{index:03}"),
                            target: format!("child/{index:03}"),
                        })
                        .collect();
                } else {
                    value
                        .facts
                        .insert("metadata".into(), json!("x".repeat(256)));
                }
                Ok(value)
            }
        }
        let reader = CountingReader(AtomicUsize::new(0));
        let budget = Budget {
            max_fact_bytes: 128,
            ..Budget::default()
        };
        let error = audit(&["root".into()], &reader, 1, budget).unwrap_err();
        assert!(error.contains("fact byte budget"));
        // The root and first child are read. The other 127 children must never
        // be materialized once this first child's facts exhaust the budget.
        assert_eq!(reader.0.load(Ordering::Relaxed), 2);
    }
}
