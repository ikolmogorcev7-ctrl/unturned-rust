//! Standalone metadata audit. This report is not a runtime scene/material DTO.
pub mod graph;
use crate::{
    bundle::{BundleReader, audit::Catalog},
    cache::SourceFile,
    import_map, registry,
};
use graph::{Budget, Manifest, Node, Reference, Source, Status};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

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
    let registry = registry::resolve_tutorial_definitions(&root, &guids)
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
    sources.extend(registry.sources.clone());
    sources.push(core);
    let mut roots = Vec::new();
    for definition in registry.assets {
        // The resolver already refuses duplicate GUIDs. Recover exact definition provenance
        // from the bytes, never by assuming a filename or a directory is an identity.
        let mut matches = Vec::new();
        for source in &registry.sources {
            let bytes = import_map::read_regular_file(&root, &source.path, 1024 * 1024)
                .map_err(|e| e.to_string())?;
            if format!("{:x}", Sha256::digest(&bytes)) != source.sha256 {
                return Err("Definition changed during audit".into());
            }
            let Some(text) = std::str::from_utf8(&bytes).ok() else {
                continue;
            };
            let Ok(parsed) = native_dat::parse_report(text.trim_start_matches('\u{feff}')) else {
                continue;
            };
            let tree = &parsed.document.root;
            let metadata = tree.get("Metadata").and_then(native_dat::Value::as_object);
            let guid = metadata
                .and_then(|m| m.get_str("GUID"))
                .or_else(|| tree.get_str("GUID"));
            if guid.is_some_and(|g| g.replace('-', "").eq_ignore_ascii_case(&definition.guid)) {
                matches.push(source);
            }
        }
        if matches.len() != 1 {
            return Err(format!(
                "Expected one definition source for {}",
                definition.guid
            ));
        }
        let source = matches[0];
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
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    sources.dedup_by(|a, b| a.path == b.path && a.sha256 == b.sha256);
    for source in &sources {
        let after = fingerprint(&root, &source.path)?;
        if source.sha256 != after.sha256 || source.bytes != after.bytes {
            return Err(format!("Source changed during audit: {}", source.path));
        }
    }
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

fn plain_directory(path: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    if absolute
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Parent traversal is refused".into());
    }
    // Ancestors keep a complete drive root, including Windows verbatim paths.
    // Building components individually would query the invalid bare \\?\D: prefix.
    for ancestor in absolute.ancestors() {
        let meta =
            fs::symlink_metadata(ancestor).map_err(|e| format!("{}: {e}", ancestor.display()))?;
        if import_map::is_link(&meta) {
            return Err(format!("Link/reparse path refused: {}", ancestor.display()));
        }
    }
    let meta = fs::symlink_metadata(&absolute).map_err(|e| e.to_string())?;
    if !meta.is_dir() {
        return Err("Select a regular directory".into());
    }
    fs::canonicalize(absolute).map_err(|e| e.to_string())
}

fn checked_input(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            return Err("Invalid relative source reference".into());
        }
        path.push(part);
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if import_map::is_link(&meta) {
            return Err("Source reference traverses a link/reparse point".into());
        }
    }
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if !within(&path, root) {
        return Err("Source escaped selected root".into());
    }
    Ok(path)
}

fn fingerprint(root: &Path, relative: &str) -> Result<SourceFile, String> {
    let path = checked_input(root, relative)?;
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let before = file.metadata().map_err(|e| e.to_string())?;
    if !before.is_file() || before.len() > MAX_SOURCE_BYTES {
        return Err("Source exceeds regular-file/512MiB audit budget".into());
    }
    let mut buffer = [0; 64 * 1024];
    let mut bytes = 0u64;
    let mut hasher = Sha256::new();
    loop {
        let n = Read::by_ref(&mut file)
            .take(MAX_SOURCE_BYTES + 1 - bytes)
            .read(&mut buffer)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        hasher.update(&buffer[..n]);
        if bytes > MAX_SOURCE_BYTES {
            return Err("Source grew beyond audit budget".into());
        }
    }
    let after = file.metadata().map_err(|e| e.to_string())?;
    if bytes != before.len()
        || after.len() != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err("Source changed while hashing".into());
    }
    Ok(SourceFile {
        path: relative.into(),
        bytes,
        sha256: format!("{:x}", hasher.finalize()),
    })
}

fn checked_output(root: &Path, output: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(output).map_err(|e| e.to_string())?;
    let parent = plain_directory(absolute.parent().ok_or("Output needs a parent directory")?)?;
    let name = absolute.file_name().ok_or("Output needs a filename")?;
    let name_text = name.to_str().ok_or("Output filename must be UTF-8")?;
    if name_text.contains([':', '/', '\\']) || name_text.ends_with(['.', ' ']) {
        return Err("Output filename contains an ambiguous path/stream suffix".into());
    }
    let output = parent.join(name);
    if within(&output, root) {
        return Err("Output must be outside the source root".into());
    }
    if fs::symlink_metadata(&output).is_ok() {
        return Err("Output already exists; overwrite is refused".into());
    }
    Ok(output)
}

fn within(path: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        path.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect::<Vec<_>>()
            .starts_with(
                &root
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                    .collect::<Vec<_>>(),
            )
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

fn save_new(report: &TutorialAudit, root: &Path, path: &Path) -> Result<(), String> {
    let output = checked_output(root, path)?;
    let mut temp = tempfile::NamedTempFile::new_in(output.parent().ok_or("Missing output parent")?)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut temp, report).map_err(|e| e.to_string())?;
    temp.write_all(b"\n").map_err(|e| e.to_string())?;
    if temp.as_file().metadata().map_err(|e| e.to_string())?.len() > 8 * 1024 * 1024 {
        return Err("Audit report exceeds 8MiB publication budget".into());
    }
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist_noclobber(output).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_traversal_and_source_outputs_before_opening_content() {
        let temp = tempfile::tempdir().unwrap();
        let root = plain_directory(temp.path()).unwrap();
        fs::write(root.join("source.dat"), "preserve").unwrap();
        for rel in [
            "../source.dat",
            "/source.dat",
            "a/../../source.dat",
            "a\\b",
            "C:foo",
            "./source.dat",
            "a//b",
        ] {
            assert!(checked_input(&root, rel).is_err(), "{rel}");
        }
        assert!(checked_output(&root, &root.join("new.json")).is_err());
        assert!(audit_tutorial(&root, &root, &root.join("source.dat"), "fixture", 1).is_err());
        assert_eq!(fs::read(root.join("source.dat")).unwrap(), b"preserve");
    }
    #[test]
    fn refuses_existing_output_and_checks_source_fingerprint() {
        let source = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        assert_eq!(plain_directory(&root).unwrap(), root);
        fs::write(root.join("a.dat"), "hello").unwrap();
        let before = fingerprint(&root, "a.dat").unwrap();
        assert_eq!(before.bytes, 5);
        assert_eq!(before.sha256, format!("{:x}", Sha256::digest(b"hello")));
        fs::write(out.path().join("audit.json"), "keep").unwrap();
        assert!(checked_output(&root, &out.path().join("audit.json")).is_err());
        assert_eq!(fs::read(out.path().join("audit.json")).unwrap(), b"keep");
    }
    #[test]
    fn publishes_metadata_atomically_and_never_replaces_a_report() {
        let source = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let root = plain_directory(source.path()).unwrap();
        let output = out.path().join("audit.json");
        let report = TutorialAudit {
            schema: 1,
            scope: "fixture",
            sdk_revision: SDK_REVISION,
            source_version: "fixture".into(),
            version_evidence: "fixture",
            rights_status: "fixture",
            sources_verified_unchanged: true,
            sources: vec![],
            manifest: Manifest {
                schema: 1,
                roots: vec![],
                nodes: vec![],
                diagnostics: vec![],
            },
        };
        let canonical_output = checked_output(&root, &output).unwrap();
        save_new(&report, &root, &canonical_output).unwrap();
        let before = fs::read(&output).unwrap();
        assert!(save_new(&report, &root, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), before);
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
        assert!(checked_output(&root, &out.path().join("audit.json:stream")).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_symlink_roots_parents_inputs_and_outputs() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("root");
        let outside = temp.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        symlink(&outside, root.join("link")).unwrap();
        let root = plain_directory(&root).unwrap();
        assert!(checked_input(&root, "link").is_err());
        assert!(plain_directory(&root.join("link")).is_err());
        assert!(checked_output(&root, &root.join("link/a.json")).is_err());
    }
}
