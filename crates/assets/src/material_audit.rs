//! Standalone metadata audit. This report is not a runtime scene/material DTO.
/// Backwards-compatible audit API; shared with metadata-only Workshop inventory.
pub mod graph {
    pub use crate::dependency_graph::*;
}
use crate::source_io::{checked_input, checked_output, plain_directory, within};
use crate::{
    bundle::{BundleReader, audit::Catalog},
    cache::SourceFile,
    import_map, registry,
};
use graph::{Budget, Manifest, Node, Reference, Source, Status};
use serde::Serialize;
use serde_json::json;
#[cfg(test)]
use std::fs;
use std::{collections::BTreeMap, path::Path};

const SDK_REVISION: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Serialize)]
pub struct TutorialAudit {
    pub schema: u32,
    pub scope: &'static str,
    pub sdk_revision: &'static str,
    pub source_version: String,
    pub version_evidence: &'static str,
    pub rights_status: &'static str,
    pub sources_verified_unchanged: bool,
    pub sources: Vec<SourceFile>,
    pub manifest: Manifest,
}

/// Audit exactly the object types selected by the current 256m Tutorial preview.
/// No source/scene file is written; publication is atomic and refuses an existing output.
pub fn audit_tutorial(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
    workers: u16,
) -> Result<TutorialAudit, String> {
    if source_version.is_empty() || source_version.len() > 256 {
        return Err("Source version must contain 1..256 bytes".into());
    }
    let root = plain_directory(installation)?;
    let scratch = plain_directory(scratch)?;
    let output = checked_output(&root, output)?;
    if within(&scratch, &root) {
        return Err("Scratch directory must be outside the source root".into());
    }
    // Validate parents before any reader canonicalizes them.
    checked_input(&root, "Maps/Tutorial")?;
    let input = import_map::load_tutorial(&root.join("Maps/Tutorial"))
        .map_err(|e| format!("Tutorial input: {e}"))?;
    let [columns, rows] = input.terrain.dimensions;
    let min = input.terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * 4.,
        min[1] + (rows - 1) as f32 * 4.,
    ];
    let mut guids: Vec<_> = input
        .placements
        .objects
        .iter()
        .filter(|p| {
            (min[0]..=max[0]).contains(&p.point[0]) && (min[1]..=max[1]).contains(&p.point[2])
        })
        .map(|p| {
            p.guid
                .clone()
                .ok_or_else(|| format!("Selected placement {} has no GUID", p.instance_id))
        })
        .collect::<Result<Vec<_>, _>>()?;
    guids.sort();
    guids.dedup();
    if guids.is_empty() {
        return Err("No Tutorial object definitions selected".into());
    }
    let registry = registry::resolve_tutorial_sources(&root, &guids)
        .map_err(|e| format!("Definitions: {e}"))?;
    let core = fingerprint(&root, "Bundles/core.masterbundle")
        .map_err(|e| format!("Bundle fingerprint: {e}"))?;
    let bundle = BundleReader::open(&checked_input(&root, &core.path)?, &scratch)
        .map_err(|e| format!("Bundle metadata: {e}"))?;
    let origin = Source {
        kind: "original".into(),
        version: source_version.into(),
        path: core.path.clone(),
        sha256: core.sha256.clone(),
    };
    let mut catalog = Catalog::new(&bundle, origin)?;
    let mut sources = input.sources;
    sources.push(registry.config);
    sources.push(core);
    let mut roots = Vec::new();
    for (definition, source) in registry.by_guid.into_values() {
        let id = format!("original:definition:{}", definition.guid);
        let mut node = Node {
            id: id.clone(),
            kind: "definition".into(),
            status: Status::Supported,
            source: Source {
                kind: "original".into(),
                version: source_version.into(),
                path: source.path.clone(),
                sha256: source.sha256.clone(),
            },
            object_sha256: None,
            facts: BTreeMap::from([
                ("definition".into(), json!(definition)),
                (
                    "support_scope".into(),
                    json!("metadata_only_not_runtime_parity"),
                ),
            ]),
            references: vec![],
            diagnostics: vec![],
        };
        sources.push(source);
        if let Some(path) = definition.prefab_path.as_deref() {
            match catalog.container_reference(path, 1) {
                Ok(target) => node.references.push(Reference {
                    slot: "prefab".into(),
                    target,
                }),
                Err(e) => {
                    node.status = Status::Unresolved;
                    node.diagnostics.push(format!("prefab {path}: {e}"));
                }
            }
        } else {
            node.status = Status::Unresolved;
            node.diagnostics
                .push("Definition has no prefab reference".into());
        }
        roots.push(id.clone());
        if catalog.definitions.insert(id, node).is_some() {
            return Err("Duplicate definition identity".into());
        }
    }
    let mut manifest = graph::audit(&roots, &catalog, workers, Budget::default())?;
    manifest.diagnostics.push("Scope: six current Tutorial object types when using the pinned installation; terrain materials, Workshop, animation and behavior parity are separate tasks".into());
    manifest.diagnostics.sort();
    verify_sources(&mut sources, |path, limit| {
        crate::source_io::fingerprint(&root, path, limit)
    })?;
    let report = TutorialAudit {
        schema: 1,
        scope: "tutorial_preview_object_material_dependencies",
        sdk_revision: SDK_REVISION,
        source_version: source_version.into(),
        version_evidence: "caller_supplied_game_version_not_verified; unity_version_is_format_only",
        rights_status: "not_assessed-local-audit-only-no-raw-assets",
        sources_verified_unchanged: true,
        sources,
        manifest,
    };
    save_new(&report, &root, &output).map_err(|e| format!("Report publication: {e}"))?;
    Ok(report)
}

/// One bounded recheck per distinct file after graph traversal, before publication.
fn verify_sources(
    sources: &mut Vec<SourceFile>,
    mut read: impl FnMut(&str, u64) -> Result<SourceFile, String>,
) -> Result<(), String> {
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    sources.dedup_by(|a, b| a.path == b.path && a.sha256 == b.sha256 && a.bytes == b.bytes);
    if sources.windows(2).any(|pair| pair[0].path == pair[1].path) {
        return Err("Conflicting fingerprints for the same source".into());
    }
    for source in sources {
        let after = read(&source.path, source.bytes.min(MAX_SOURCE_BYTES))
            .map_err(|why| format!("Rechecking {}: {why}", source.path))?;
        if source.sha256 != after.sha256 || source.bytes != after.bytes {
            return Err(format!("Source changed during audit: {}", source.path));
        }
    }
    Ok(())
}

fn fingerprint(root: &Path, relative: &str) -> Result<SourceFile, String> {
    crate::source_io::fingerprint(root, relative, MAX_SOURCE_BYTES)
}

fn save_new(report: &TutorialAudit, root: &Path, path: &Path) -> Result<(), String> {
    crate::source_io::save_json_new(report, root, path, 8 * 1024 * 1024)
}

#[cfg(test)]
mod tests;
