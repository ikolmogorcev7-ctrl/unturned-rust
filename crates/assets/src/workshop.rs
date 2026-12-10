//! Read-only local Workshop metadata inventory. No Steam APIs, subscriptions,
//! bundle execution, runtime mod loading or ownership verification.
mod metadata;
mod resolve;
use crate::{
    cache::SourceFile,
    dependency_graph::{self, Budget, Manifest, Node, Reference, Source, Status},
    import_map,
    source::{self, SourceKind},
    source_io,
};
use metadata::Metadata;
use rayon::prelude::*;
pub use resolve::Conflict;
use resolve::{AssetInput, PackageInput};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

/// Work limits, not claims about supported Unity formats or a game's minimum RAM.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_packages: usize,
    pub max_files: usize,
    pub max_entries: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_metadata_bytes: u64,
    pub max_graph_nodes: usize,
    pub max_edges: usize,
    pub max_fact_bytes: usize,
    pub max_report_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_packages: 256,
            max_files: 4096,
            max_entries: 65_536,
            max_file_bytes: 512 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
            max_metadata_bytes: 1024 * 1024,
            max_graph_nodes: 8192,
            max_edges: 32_768,
            max_fact_bytes: 4 * 1024 * 1024,
            max_report_bytes: 8 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Options {
    /// Must be explicitly declared Workshop by the caller; paths are not proof.
    pub source_kind: SourceKind,
    pub source_version: Option<String>,
    pub workers: u16,
    pub limits: Limits,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            source_kind: SourceKind::Unknown,
            source_version: None,
            workers: 2,
            limits: Limits::default(),
        }
    }
}

#[derive(Serialize)]
pub struct Report {
    pub schema: u32,
    pub app_id: &'static str,
    pub root_status: &'static str,
    pub source_kind: SourceKind,
    pub source_version: Option<String>,
    pub identity_evidence: &'static str,
    pub subscription_state: &'static str,
    pub steam_child_dependencies: &'static str,
    pub compatibility_version: &'static str,
    pub rights_status: &'static str,
    pub sources_verified_unchanged: Option<bool>,
    pub sources: Vec<SourceFile>,
    pub conflicts: Vec<Conflict>,
    pub manifest: Manifest,
    pub diagnostics: Vec<String>,
}
impl Report {
    /// Strict mode concerns local identity/dependency errors, not runtime parity.
    pub fn has_errors(&self) -> bool {
        matches!(self.root_status, "not_found" | "present_no_packages")
            || !self.conflicts.is_empty()
            || self
                .manifest
                .nodes
                .iter()
                .any(|n| n.status == Status::Unresolved)
            || self
                .manifest
                .diagnostics
                .iter()
                .any(|d| d.starts_with("cycle reference:"))
    }
}

#[derive(Clone, PartialEq, Eq)]
struct PackageFiles {
    directory: String,
    item_id: String,
    files: Vec<String>,
    lengths: BTreeMap<String, u64>,
    child_directories: Vec<String>,
    diagnostics: Vec<String>,
    map_config: Option<String>,
    ugc_type: &'static str,
    invalid_layout: bool,
}
struct ScannedFile {
    node: Node,
    source: SourceFile,
    metadata: Option<Metadata>,
}
struct WorkBudget {
    entries: usize,
    files: usize,
    bytes: u64,
}

/// A library-only inventory does not publish any file. The report contains relative
/// paths and source hashes; changing worker count does not change its bytes.
pub fn inventory(root: &Path, options: Options) -> Result<Report, String> {
    validate_options(&options)?;
    let (root, present) = source_io::selected_directory(root)?;
    inventory_selected(&root, present, &options)
}

/// Validate the output before reading package data, then atomically create it.
pub fn inventory_to(root: &Path, output: &Path, options: Options) -> Result<Report, String> {
    validate_options(&options)?;
    let (root, present) = source_io::selected_directory(root)?;
    let output = source_io::checked_output(&root, output)?;
    let report = inventory_selected(&root, present, &options)?;
    source_io::save_json_new(&report, &root, &output, options.limits.max_report_bytes)?;
    Ok(report)
}

fn validate_options(options: &Options) -> Result<(), String> {
    if options.source_kind != SourceKind::Workshop {
        return Err("Workshop inventory requires explicit --source-kind workshop".into());
    }
    if !(1..=64).contains(&options.workers) {
        return Err("Workshop workers must be between 1 and 64".into());
    }
    if options
        .source_version
        .as_ref()
        .is_some_and(|v| v.is_empty() || v.len() > 256)
    {
        return Err("Source version must contain 1..256 bytes".into());
    }
    Ok(())
}

fn inventory_selected(root: &Path, present: bool, options: &Options) -> Result<Report, String> {
    let mut discovery = Vec::new();
    let packages = if present {
        discover(root, options.limits, &mut discovery)?
    } else {
        discovery.push(
            "Selected Workshop root was not found; no installed packages were inspected".into(),
        );
        Vec::new()
    };
    let root_status = if !present {
        "not_found"
    } else if packages.is_empty() {
        if discovery.is_empty() {
            "empty"
        } else {
            "present_no_packages"
        }
    } else {
        "present"
    };
    let known_nodes = packages
        .iter()
        .try_fold(packages.len(), |count, p| count.checked_add(p.files.len()))
        .ok_or("Workshop node count overflow")?;
    if known_nodes > options.limits.max_graph_nodes {
        return Err("Workshop graph node budget exceeded before file reads".into());
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(usize::from(options.workers))
        .build()
        .map_err(|e| e.to_string())?;
    let mut inputs = Vec::new();
    let mut sources = Vec::new();
    let mut retained_metadata_bytes = 0usize;
    let mut authored_dependencies = 0usize;
    for package in &packages {
        let package_root = source_io::checked_input(root, &package.directory)?;
        let mut scanned = Vec::new();
        for batch in package.files.chunks(usize::from(options.workers)) {
            let results: Vec<_> = pool.install(|| {
                batch
                    .par_iter()
                    .map(|path| scan_file(root, &package_root, package, path, options))
                    .collect()
            });
            for result in results {
                let file = result?;
                let mut retained = serde_json::to_vec(&file.node)
                    .map_err(|e| e.to_string())?
                    .len();
                if let Some(meta) = &file.metadata {
                    authored_dependencies = authored_dependencies
                        .checked_add(
                            meta.required_items.len()
                                + meta.guid_references.len()
                                + meta.file_references.len(),
                        )
                        .ok_or("Workshop dependency count overflow")?;
                    for dep in &meta.required_items {
                        retained = retained.saturating_add(dep.field.len() + dep.item_id.len());
                    }
                    for dep in &meta.guid_references {
                        retained = retained.saturating_add(dep.field.len() + dep.guid.len());
                    }
                    for dep in &meta.file_references {
                        retained = retained.saturating_add(dep.field.len() + dep.path.len());
                    }
                }
                retained_metadata_bytes = retained_metadata_bytes
                    .checked_add(retained)
                    .ok_or("Workshop retained metadata budget overflow")?;
                if authored_dependencies > options.limits.max_edges
                    || retained_metadata_bytes > options.limits.max_fact_bytes
                {
                    return Err("Workshop retained metadata/dependency budget exceeded before graph construction".into());
                }
                scanned.push(file);
            }
        }
        let file_ids: BTreeMap<_, _> =
            scanned
                .iter()
                .fold(BTreeMap::<String, Vec<String>>::new(), |mut map, file| {
                    let relative = file
                        .source
                        .path
                        .strip_prefix(&format!("{}/", package.directory))
                        .unwrap_or(&file.source.path);
                    map.entry(relative.to_ascii_lowercase())
                        .or_default()
                        .push(file.node.id.clone());
                    map
                });
        let mut digest = Sha256::new();
        digest.update(b"workshop-package-fingerprint-v1\0");
        for file in &scanned {
            digest.update(
                serde_json::to_vec(&(&file.source.path, file.source.bytes, &file.source.sha256))
                    .map_err(|e| e.to_string())?,
            );
        }
        let hash = format!("{:x}", digest.finalize());
        let definition_count = scanned
            .iter()
            .filter(|f| {
                f.metadata
                    .as_ref()
                    .is_some_and(|m| m.kind == "definition" && m.guid.is_some() && !m.unresolved)
            })
            .count();
        let mut package_node = Node {
            id: format!("workshop:item:{}:{}", package.item_id, package.directory),
            kind: "workshop_package".into(),
            status: if package.invalid_layout {
                Status::Unresolved
            } else {
                Status::Pending
            },
            source: Source {
                kind: "workshop".into(),
                version: options
                    .source_version
                    .clone()
                    .unwrap_or_else(|| "unverified".into()),
                path: package.directory.clone(),
                sha256: hash,
            },
            object_sha256: None,
            facts: BTreeMap::from([
                ("item_id".into(), json!(package.item_id)),
                ("ugc_marker".into(), json!(package.ugc_type)),
                (
                    "identity_evidence".into(),
                    json!("numeric_item_directory_candidate_not_verified_with_steam"),
                ),
                (
                    "fingerprint_kind".into(),
                    json!("sorted_relative_paths_lengths_sha256_v1"),
                ),
                ("asset_definitions".into(), json!(definition_count)),
                (
                    "rights_status".into(),
                    json!("not_assessed_owner_whitelist_not_read"),
                ),
                ("steam_children".into(), json!("not_queried_unknown")),
                ("compatibility_version".into(), json!("not_queried_unknown")),
            ]),
            references: vec![],
            diagnostics: package.diagnostics.clone(),
        };
        package_node.diagnostics.push("Local package candidate; SDK asset-origin availability, Steam install state and runtime compatibility remain unverified".into());
        if definition_count == 0 {
            package_node.diagnostics.push("No valid asset definitions discovered; directory presence alone does not establish an available SDK asset origin".into());
        }
        let mut required_items = Vec::new();
        let mut assets = Vec::new();
        for mut file in scanned {
            let mut guid = None;
            let mut references = Vec::new();
            if let Some(meta) = file.metadata.take() {
                guid = meta.guid;
                references = meta.guid_references;
                for mut dep in meta.required_items {
                    dep.field = format!("{}/{}", file.source.path, dep.field);
                    required_items.push(dep);
                }
                for reference in meta.file_references {
                    let normalized = reference.path.replace('\\', "/");
                    let valid = normalized
                        .split('/')
                        .all(|c| !c.is_empty() && c != "." && c != ".." && !c.contains(':'))
                        && !normalized.starts_with('/');
                    if !valid {
                        file.node.status = Status::Unresolved;
                        file.node.diagnostics.push(format!(
                            "{}: unsafe package-relative file reference {:?}; refused",
                            reference.field, reference.path
                        ));
                        continue;
                    }
                    let target = match file_ids.get(&normalized.to_ascii_lowercase()) {
                        Some(ids) if ids.len() == 1 => ids[0].clone(),
                        Some(ids) => {
                            file.node.status = Status::Unresolved;
                            file.node.diagnostics.push(format!(
                                "{}: ambiguous case-folded file reference {normalized:?}; {} candidates; see source paths",
                                reference.field, ids.len()
                            ));
                            continue;
                        }
                        None => {
                            file.node.status = Status::Unresolved;
                            file.node.diagnostics.push(format!(
                                "{}: missing package file {normalized}",
                                reference.field
                            ));
                            format!("missing:file:{}/{}", package.directory, normalized)
                        }
                    };
                    file.node.references.push(Reference {
                        slot: format!("file/{}", reference.field),
                        target,
                    });
                }
            }
            sources.push(file.source);
            assets.push(AssetInput {
                node: file.node,
                guid,
                references,
            });
        }
        inputs.push(PackageInput {
            node: package_node,
            item_id: package.item_id.clone(),
            required_items,
            assets,
        });
    }
    let resolution = resolve::resolve(inputs)?;
    let manifest = dependency_graph::audit(
        &resolution.roots,
        &resolution,
        options.workers,
        Budget {
            max_nodes: options.limits.max_graph_nodes,
            max_edges: options.limits.max_edges,
            max_fact_bytes: options.limits.max_fact_bytes,
        },
    )?;
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    // Re-discovery verifies the selected package/file set as well as file bytes.
    if present {
        let mut after_diagnostics = Vec::new();
        let after = discover(root, options.limits, &mut after_diagnostics)?;
        if packages != after || discovery != after_diagnostics {
            return Err("Workshop directory inventory changed during inspection".into());
        }
        for source in &sources {
            let after = source_io::fingerprint(
                root,
                &source.path,
                source.bytes.min(options.limits.max_file_bytes),
            )?;
            if after.sha256 != source.sha256 || after.bytes != source.bytes {
                return Err(format!(
                    "Workshop source changed during inspection: {}",
                    source.path
                ));
            }
        }
    }
    discovery.extend(resolution.diagnostics);
    discovery.sort();
    discovery.dedup();
    Ok(Report {
        schema: 1,
        app_id: "304930",
        root_status,
        source_kind: options.source_kind,
        source_version: options.source_version.clone(),
        identity_evidence: "caller_selected_root_and_source_kind; numeric_item_directory_candidate_not_verified_with_steam",
        subscription_state: "not_queried_unknown",
        steam_child_dependencies: "not_queried_unknown; only recognized_local_metadata_dependencies_resolved",
        compatibility_version: "not_queried_unknown; map_and_bundle_versions_are_separate",
        rights_status: "not_assessed_owner_whitelist_not_read",
        sources_verified_unchanged: (!sources.is_empty()).then_some(true),
        sources,
        conflicts: resolution.conflicts,
        manifest,
        diagnostics: discovery,
    })
}

fn discover(
    root: &Path,
    limits: Limits,
    diagnostics: &mut Vec<String>,
) -> Result<Vec<PackageFiles>, String> {
    let mut budget = WorkBudget {
        entries: 0,
        files: 0,
        bytes: 0,
    };
    let mut children = entries(root, &mut budget, limits)?;
    children.sort();
    let mut packages = Vec::new();
    for name in children {
        let path = source_io::checked_input(root, &name)?;
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_dir() {
            diagnostics.push(format!("Non-package root file: {name}"));
            continue;
        }
        let item = name
            .parse::<u64>()
            .ok()
            .filter(|id| *id != 0)
            .filter(|_| name.bytes().all(|c| c.is_ascii_digit()));
        let Some(item) = item else {
            diagnostics.push(format!(
                "Unrecognized item directory {name:?}; no published ID was inferred"
            ));
            continue;
        };
        if packages.len() >= limits.max_packages {
            return Err("Workshop package count budget exceeded".into());
        }
        let mut pending = BTreeSet::from([name.clone()]);
        let mut files = Vec::new();
        let mut lengths = BTreeMap::new();
        let mut child_directories = Vec::new();
        while let Some(relative) = pending.pop_first() {
            let directory = source_io::checked_input(root, &relative)?;
            for child in entries(&directory, &mut budget, limits)? {
                let relative = format!("{relative}/{child}");
                if relative.len() > 1024 {
                    return Err("Workshop relative path exceeds 1024 byte budget".into());
                }
                let path = source_io::checked_input(root, &relative)?;
                let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
                if meta.is_dir() {
                    if relative.matches('/').count() == 1 {
                        child_directories.push(child.clone());
                    }
                    pending.insert(relative);
                } else if meta.is_file() {
                    budget.files += 1;
                    budget.bytes = budget
                        .bytes
                        .checked_add(meta.len())
                        .ok_or("Workshop byte budget overflow")?;
                    if budget.files > limits.max_files
                        || meta.len() > limits.max_file_bytes
                        || budget.bytes > limits.max_total_bytes
                    {
                        return Err("Workshop file/count/total byte budget exceeded".into());
                    }
                    lengths.insert(relative.clone(), meta.len());
                    files.push(relative);
                } else {
                    return Err("Workshop entry is not a regular file/directory".into());
                }
            }
        }
        files.sort();
        child_directories.sort();
        let mut package = PackageFiles {
            directory: name,
            item_id: item.to_string(),
            files,
            lengths,
            child_directories,
            diagnostics: vec![],
            map_config: None,
            ugc_type: "unknown",
            invalid_layout: false,
        };
        classify_package(&mut package);
        packages.push(package);
    }
    Ok(packages)
}

fn entries(
    directory: &Path,
    budget: &mut WorkBudget,
    limits: Limits,
) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        budget.entries += 1;
        if budget.entries > limits.max_entries {
            return Err("Workshop directory entry budget exceeded".into());
        }
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        if import_map::is_link(&meta) {
            return Err("Workshop link/reparse entry refused".into());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Workshop path is not UTF-8")?;
        if name.contains(['\\', ':']) {
            return Err("Workshop path contains an ambiguous separator/stream".into());
        }
        names.push(name);
    }
    names.sort();
    Ok(names)
}

fn classify_package(package: &mut PackageFiles) {
    let prefix = format!("{}/", package.directory);
    let relative: Vec<_> = package
        .files
        .iter()
        .filter_map(|p| p.strip_prefix(&prefix))
        .collect();
    for (marker, kind) in [
        ("Map.meta", "map"),
        ("Localization.meta", "localization"),
        ("Object.meta", "object"),
        ("Item.meta", "item"),
        ("Vehicle.meta", "vehicle"),
    ] {
        if relative.contains(&marker) {
            package.ugc_type = kind;
            break;
        }
    }
    if package.ugc_type == "unknown" {
        package.diagnostics.push("No recognized root UGC type marker; metadata inventory does not establish an SDK-loadable package".into());
    }
    if package.ugc_type == "map" {
        let dirs: BTreeSet<_> = package.child_directories.iter().collect();
        if dirs.len() == 1 {
            if let Some(dir) = dirs.first() {
                if relative.contains(&format!("{dir}/Level.dat").as_str()) {
                    let config = format!("{dir}/Config.json");
                    if relative.contains(&config.as_str()) {
                        package.map_config = Some(format!("{prefix}{config}"));
                    }
                } else {
                    package.invalid_layout = true;
                    package.diagnostics.push(
                        "Map.meta package child has no Level.dat; map config not interpreted"
                            .into(),
                    );
                }
            }
        } else {
            package.invalid_layout = true;
            package.diagnostics.push("Map.meta package does not have exactly one child map directory; map config not interpreted".into());
        }
    }
}

fn scan_file(
    root: &Path,
    package_root: &Path,
    package: &PackageFiles,
    path: &str,
    options: &Options,
) -> Result<ScannedFile, String> {
    let expected_length = *package
        .lengths
        .get(path)
        .ok_or("Missing discovered file length")?;
    let source = source_io::fingerprint(
        root,
        path,
        expected_length.min(options.limits.max_file_bytes),
    )?;
    if source.bytes != expected_length {
        return Err("Workshop source size changed since discovery".into());
    }
    let extension = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    let is_map = package.map_config.as_deref() == Some(path);
    let is_metadata =
        is_map || extension.eq_ignore_ascii_case("dat") || extension.eq_ignore_ascii_case("asset");
    let metadata = if is_metadata {
        let relative = path
            .strip_prefix(&format!("{}/", package.directory))
            .ok_or("Source is outside package prefix")?;
        let bytes = import_map::read_regular_file(
            package_root,
            relative,
            options.limits.max_metadata_bytes.min(expected_length),
        )
        .map_err(|e| e.to_string())?;
        if source::sha256(&bytes) != source.sha256 {
            return Err("Workshop metadata changed while parsing".into());
        }
        Some(
            if is_map {
                metadata::parse_map_config(&bytes)
            } else {
                metadata::parse_definition(relative, &bytes)
            }
            .unwrap_or_else(metadata_error),
        )
    } else {
        None
    };
    let mut node = Node {
        id: format!("workshop:file:{path}"),
        kind: "file_fingerprint".into(),
        status: Status::Pending,
        source: Source {
            kind: "workshop".into(),
            version: options
                .source_version
                .clone()
                .unwrap_or_else(|| "unverified".into()),
            path: path.into(),
            sha256: source.sha256.clone(),
        },
        object_sha256: None,
        facts: BTreeMap::from([
            ("bytes".into(), json!(source.bytes)),
            (
                "support_scope".into(),
                json!("local_metadata_inventory_not_runtime_compatibility"),
            ),
        ]),
        references: vec![],
        diagnostics: vec![],
    };
    if let Some(meta) = &metadata {
        node.kind = meta.kind.into();
        node.status = if meta.unresolved {
            Status::Unresolved
        } else if meta.pending {
            Status::Pending
        } else {
            Status::Supported
        };
        node.facts.extend(meta.facts.clone());
        node.facts.insert("guid".into(), json!(meta.guid));
        node.facts.insert("legacy_id".into(), json!(meta.legacy_id));
        node.facts
            .insert("asset_type".into(), json!(meta.asset_type));
        if meta.kind == "map_config" {
            node.facts
                .insert("declared_map_version".into(), json!(meta.version));
        }
        node.diagnostics.extend(meta.diagnostics.clone());
    } else {
        let format = if ["dll", "exe"]
            .iter()
            .any(|e| extension.eq_ignore_ascii_case(e))
        {
            "executable_not_loaded"
        } else if ["masterbundle", "unity3d"]
            .iter()
            .any(|e| extension.eq_ignore_ascii_case(e))
        {
            "container_not_decoded_owner_constraints_unassessed"
        } else {
            "uninterpreted_file"
        };
        node.facts.insert("format".into(), json!(format));
        if extension.eq_ignore_ascii_case("json") {
            node.diagnostics.push("JSON outside a verified map config context was fingerprinted without guessing dependency fields".into());
        }
    }
    Ok(ScannedFile {
        node,
        source,
        metadata,
    })
}

fn metadata_error(error: String) -> Metadata {
    Metadata {
        kind: "invalid_metadata",
        guid: None,
        legacy_id: None,
        asset_type: None,
        required_items: vec![],
        guid_references: vec![],
        file_references: vec![],
        version: None,
        diagnostics: vec![error],
        unresolved: true,
        pending: false,
        facts: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_source_growing_after_discovery_cannot_expand_hashing_budget() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("111")).unwrap();
        fs::write(temp.path().join("111/a.dat"), "Type Small\n").unwrap();
        let root = source_io::plain_directory(temp.path()).unwrap();
        let packages = discover(&root, Limits::default(), &mut vec![]).unwrap();
        fs::write(temp.path().join("111/a.dat"), vec![b'x'; 4096]).unwrap();
        let opts = Options {
            source_kind: SourceKind::Workshop,
            ..Default::default()
        };
        let package_root = source_io::checked_input(&root, "111").unwrap();
        assert!(scan_file(&root, &package_root, &packages[0], "111/a.dat", &opts).is_err());
    }
}
