//! Read-only SDK inventory and offline import. Never loads Unity/CLR or changes original files.
use clap::{Parser, Subcommand};
use native_assets::source;
mod inspect;
use serde::Serialize;
use source::{Origin, SourceKind};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};

const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 10_000;

#[derive(Parser)]
#[command(version, about = "Inspect U3 SDK text .dat metadata without Unity")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    /// Cook effective ground-query facts for the settled native Tutorial scene.
    #[cfg(feature = "import-bundles")]
    ImportEffectiveSurfaces {
        installation: PathBuf,
        #[arg(long)]
        scene: PathBuf,
        #[arg(long)]
        collision_surfaces: PathBuf,
        #[arg(long)]
        scratch: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Cook normal-context physical terrain material cells without Unity runtime.
    #[cfg(feature = "import-bundles")]
    ImportTerrainSurfaces {
        installation: PathBuf,
        #[arg(long)]
        scene: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    /// Decode original movement clips into a separate native PCM bank.
    #[cfg(feature = "import-bundles")]
    ImportMovementAudio {
        installation: PathBuf,
        #[arg(long)]
        scratch: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value = "installed-version-unverified")]
        source_version: String,
    },
    /// Inventory original movement audio bindings and optionally verify one decode.
    #[cfg(feature = "import-bundles")]
    AuditMovementAudio {
        installation: PathBuf,
        #[arg(long)]
        scratch: PathBuf,
        /// New metadata-only report outside the source root; never overwritten.
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value = "installed-version-unverified")]
        source_version: String,
        #[arg(long)]
        decode_one: bool,
        /// Return failure if any reference, codec or requested decode is blocked.
        #[arg(long)]
        strict: bool,
    },
    /// Inventory explicitly selected local Workshop packages without using Steam APIs.
    Workshop {
        root: PathBuf,
        /// Explicit source declaration; numeric directories are not Steam verification.
        #[arg(long, value_enum)]
        source_kind: SourceKind,
        #[arg(long)]
        source_version: Option<String>,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
        workers: u16,
        /// New report outside the source root. Existing outputs are refused.
        #[arg(long)]
        output: PathBuf,
        /// Return failure for missing roots, dependencies, cycles and conflicts.
        #[arg(long)]
        strict: bool,
    },
    /// Audit Tutorial prefab/material dependencies without changing the preview cache.
    #[cfg(feature = "import-bundles")]
    AuditTutorial {
        /// Explicit original installation root; source files are read-only.
        installation: PathBuf,
        #[arg(long)]
        scratch: PathBuf,
        /// New metadata-only report outside the installation. Overwrite is refused.
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value = "installed-version-unverified")]
        source_version: String,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
        workers: u16,
    },
    /// Import the first original Tutorial patch into a separate native preview cache.
    #[cfg(feature = "import-bundles")]
    ImportTutorial {
        /// Explicitly selected original Unturned installation (read-only).
        installation: PathBuf,
        /// Directory for bounded decoded bundle storage, e.g. on D:.
        #[arg(long)]
        scratch: PathBuf,
        /// New cache file outside the original installation. Existing files are refused.
        #[arg(long)]
        output: PathBuf,
        /// Caller-provided game version, or an explicit unverified label.
        #[arg(long, default_value = "installed-version-unverified")]
        source_version: String,
    },
    /// Inventory SDK .dat/.asset text metadata without following links or loading Unity assets.
    Inspect {
        path: PathBuf,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
        workers: u16,
        /// Return failure for SDK parser diagnostics as well as fatal errors.
        #[arg(long)]
        strict: bool,
        /// Explicit source declaration; no Steam ownership is inferred from paths.
        #[arg(long, value_enum, default_value_t = SourceKind::Unknown)]
        source_kind: SourceKind,
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        workshop_id: Option<u64>,
        /// Caller-provided source version or pinned revision.
        #[arg(long)]
        source_version: Option<String>,
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Parse one text file and print its recovered tree and diagnostics as JSON.
    Dump { path: PathBuf },
}

#[derive(Serialize)]
struct Record {
    path: String,
    status: &'static str,
    bytes: u64,
    nodes: usize,
    asset_type: Option<String>,
    id: Option<String>,
    guid: Option<String>,
    name: Option<String>,
    diagnostics: Vec<String>,
    sha256: Option<String>,
    format: &'static str,
    canonical_guid: Option<String>,
    identity_status: &'static str,
    bundle_references: Vec<String>,
}
impl Record {
    fn new(path: String) -> Self {
        Self {
            path,
            status: "error",
            bytes: 0,
            nodes: 0,
            asset_type: None,
            id: None,
            guid: None,
            name: None,
            diagnostics: vec![],
            sha256: None,
            format: "unknown",
            canonical_guid: None,
            identity_status: "not_applicable",
            bundle_references: vec![],
        }
    }
}

#[derive(Serialize)]
struct Inventory {
    schema: u32,
    origin: Origin,
    files: usize,
    parsed: usize,
    with_diagnostics: usize,
    skipped_binary: usize,
    skipped_unsupported_asset: usize,
    errors: usize,
    skipped_links: usize,
    unsupported_containers: usize,
    unsupported_executables: usize,
    other_files: Vec<String>,
    identity_conflicts: Vec<IdentityConflict>,
    records: Vec<Record>,
}

#[derive(Serialize)]
struct IdentityConflict {
    guid: String,
    paths: Vec<String>,
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn is_asset(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("asset"))
}
fn is_metadata(path: &Path) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("dat"))
        || is_asset(path)
}

fn is_candidate(path: &Path) -> bool {
    is_metadata(path)
        || path.extension().is_some_and(|s| {
            ["masterbundle", "unity3d", "dll"]
                .iter()
                .any(|extension| s.eq_ignore_ascii_case(extension))
        })
}

/// Iterative traversal avoids recursion in directory trees. Limit applies before reading file content.
struct CollectedFiles {
    paths: Vec<PathBuf>,
    skipped_links: usize,
    other_files: Vec<String>,
}

fn collect(root: &Path) -> Result<CollectedFiles, Box<dyn std::error::Error>> {
    let meta = fs::symlink_metadata(root)?;
    if is_link(&meta) {
        return Err(
            "The input path is a link or reparse point; select a regular file or directory".into(),
        );
    }
    if meta.is_file() {
        if !is_candidate(root) {
            return Err("Select SDK metadata, a bundle, a DLL candidate, or a directory".into());
        }
        return Ok(CollectedFiles {
            paths: vec![root.to_path_buf()],
            skipped_links: 0,
            other_files: vec![],
        });
    }
    if !meta.is_dir() {
        return Err("The input is neither a regular file nor a directory".into());
    }
    let mut pending = vec![root.to_path_buf()];
    let mut files = vec![];
    let mut skipped = 0;
    let mut other_files = vec![];
    let mut visited = 0_usize;
    while let Some(directory) = pending.pop() {
        // A directory may have changed since it was queued. Never traverse a new reparse point.
        if is_link(&fs::symlink_metadata(&directory)?) {
            skipped += 1;
            continue;
        }
        for item in fs::read_dir(&directory)? {
            let path = item?.path();
            let meta = fs::symlink_metadata(&path)?;
            visited += 1;
            if visited > MAX_FILES * 10 {
                return Err(
                    "Directory inventory exceeds 100000 entries; select a smaller directory".into(),
                );
            }
            if is_link(&meta) {
                skipped += 1;
                continue;
            }
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_file() {
                if is_candidate(&path) {
                    files.push(path);
                } else {
                    other_files.push(
                        path.strip_prefix(root)?
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
                if files.len() + other_files.len() > MAX_FILES {
                    return Err(
                        "Inventory exceeds 10000 metadata files; select a smaller directory".into(),
                    );
                }
            }
        }
    }
    files.sort();
    other_files.sort();
    Ok(CollectedFiles {
        paths: files,
        skipped_links: skipped,
        other_files,
    })
}

fn read_bounded(path: &Path) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || is_link(&meta) {
        return Err(io::Error::other("File is no longer a regular file"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(io::Error::other(
            "File exceeds the 8 MiB text metadata limit",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let after = fs::symlink_metadata(path)?;
    if bytes.len() as u64 != meta.len()
        || after.len() != meta.len()
        || after.modified().ok() != meta.modified().ok()
    {
        return Err(io::Error::other(
            "File changed while being read; retry with a stable source",
        ));
    }
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other(
            "File grew beyond the 8 MiB text metadata limit",
        ));
    }
    Ok(bytes)
}

fn text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}');
    // Binary .dat map files are distinct formats. Do not feed control bytes into the text parser.
    (!text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')))
    .then_some(text)
}

fn inspect_file(path: &Path, root: &Path) -> Record {
    let display = if path == root {
        path.file_name().map(Path::new).unwrap_or(path)
    } else {
        path.strip_prefix(root).unwrap_or(path)
    };
    let mut record = Record::new(display.to_string_lossy().replace('\\', "/"));
    if !is_metadata(path) {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && !is_link(&meta) => (),
            _ => {
                record
                    .diagnostics
                    .push("Input is no longer a regular file".into());
                return record;
            }
        }
        match source::fingerprint(path) {
            Ok((bytes, hash, header)) => {
                record.bytes = bytes;
                record.sha256 = Some(hash);
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("dll"))
                {
                    record.status = "unsupported_executable";
                    record.format = if header.starts_with(b"MZ") {
                        "pe_dll_candidate"
                    } else {
                        "unknown_dll"
                    };
                } else {
                    record.status = "unsupported_container";
                    record.format = [b"UnityFS\0".as_slice(), b"UnityRaw\0", b"UnityWeb\0"]
                        .iter()
                        .find(|signature| header.starts_with(signature))
                        .map_or("unknown_bundle", |signature| {
                            if signature.starts_with(b"UnityFS") {
                                "unity_fs"
                            } else if signature.starts_with(b"UnityRaw") {
                                "unity_raw"
                            } else {
                                "unity_web"
                            }
                        });
                }
            }
            Err(error) => record.diagnostics.push(error.to_string()),
        }
        return record;
    }
    let bytes = match read_bounded(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            record.diagnostics.push(e.to_string());
            return record;
        }
    };
    record.bytes = bytes.len() as u64;
    record.sha256 = Some(source::sha256(&bytes));
    let Some(source) = text(&bytes) else {
        record.status = "skipped_binary";
        return record;
    };
    record.format = "sdk_text_candidate";
    let header = source.trim_start();
    if is_asset(path)
        && ["%YAML", "%TAG !u!", "--- !u!"]
            .iter()
            .any(|prefix| header.starts_with(prefix))
    {
        record.status = "skipped_unsupported_asset";
        record
            .diagnostics
            .push("Unity YAML .asset is a separate format, not SDK text metadata".into());
        return record;
    }
    match native_dat::parse_report(source) {
        Ok(parsed) => {
            record.diagnostics = parsed.diagnostics.iter().map(ToString::to_string).collect();
            record.nodes = parsed.document.node_count();
            let root = &parsed.document.root;
            let metadata = root.get("Metadata").and_then(native_dat::Value::as_object);
            if is_asset(path)
                && !metadata.is_some_and(|m| {
                    m.get_str("Type").is_some_and(|s| !s.is_empty())
                        && m.get_str("GUID").is_some_and(|s| !s.is_empty())
                })
            {
                // A recovered duplicate can replace a required field with a
                // flag. Keep the parser diagnostic, never fall back to a
                // different identity for this damaged SDK record.
                if !record.diagnostics.is_empty()
                    && metadata.is_some_and(|m| m.get("Type").is_some() && m.get("GUID").is_some())
                {
                    record.status = "parsed_with_diagnostics";
                    return record;
                }
                record.status = "skipped_unsupported_asset";
                record.diagnostics.push("Unrecognized .asset: expected SDK Metadata with Type and GUID; no Unity loading attempted".into());
                return record;
            }
            let asset = root
                .get("Asset")
                .and_then(native_dat::Value::as_object)
                .unwrap_or(root);
            record.asset_type = metadata
                .and_then(|m| m.get_str("Type"))
                .or_else(|| asset.get_str("Type"))
                .map(str::to_owned);
            record.guid = metadata
                .and_then(|m| m.get_str("GUID"))
                .or_else(|| root.get_str("GUID"))
                .map(str::to_owned);
            record.id = asset.get_str("ID").map(str::to_owned);
            record.name = asset.get_str("Name").map(str::to_owned);
            record.canonical_guid = record.guid.as_deref().and_then(source::canonical_guid);
            record.identity_status = if record.canonical_guid.is_some() {
                "guid"
            } else if record.guid.is_some() {
                "invalid_guid"
            } else {
                "unresolved_missing_guid"
            };
            if record.identity_status == "invalid_guid" {
                record
                    .diagnostics
                    .push("GUID is malformed or empty; SDK asset identity must be nonzero".into());
            }
            if let Some(bundle) = asset.get_str("Asset_Bundle_Name") {
                record.bundle_references.push(bundle.to_owned());
                if !source::safe_relative_reference(bundle) {
                    record.diagnostics.push("Bundle reference is rooted or contains parent traversal; it will not be resolved".into());
                }
            }
            record.status = if record.diagnostics.is_empty() {
                "parsed"
            } else {
                "parsed_with_diagnostics"
            };
        }
        Err(e) => record.diagnostics.push(e.to_string()),
    }
    record
}

fn run(cli: Cli) -> Result<bool, Box<dyn std::error::Error>> {
    match cli.command {
        #[cfg(feature = "import-bundles")]
        Action::ImportEffectiveSurfaces {
            installation,
            scene,
            collision_surfaces,
            scratch,
            output,
        } => {
            let scene = read_native(&scene, native_assets::cache::MAX_CACHE_BYTES)?;
            let collision = read_native(
                &collision_surfaces,
                native_assets::cache::surfaces::MAX_JSON_BYTES as u64,
            )?;
            let result =
                native_assets::audio_inventory::surface_map::runtime::write_tutorial_effective(
                    &installation,
                    &scratch,
                    &scene,
                    &collision,
                    &output,
                )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "output":output,"scene_sha256":result.binding().scene_sha256(),
                    "collision_sha256":result.collision_sha256(),"witness_sha256":result.witness_sha256(),
                    "records":result.records().len(),"included":result.records().iter().filter(|r|r.included()).count(),
                    "context":result.context(),"terrain_included":result.terrain().included(),
                }))?
            );
            Ok(true)
        }
        #[cfg(feature = "import-bundles")]
        Action::ImportTerrainSurfaces {
            installation,
            scene,
            output,
        } => {
            let scene = read_native(&scene, native_assets::cache::MAX_CACHE_BYTES)?;
            let result =
                native_assets::audio_inventory::surface_map::terrain::write_tutorial_terrain(
                    &installation,
                    &scene,
                    &output,
                )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "output":output,"tiles":result.tiles().len(),"palette":result.palette().len(),
                    "scene_sha256":result.binding().scene_sha256(),
                }))?
            );
            Ok(true)
        }
        #[cfg(feature = "import-bundles")]
        Action::ImportMovementAudio {
            installation,
            scratch,
            output,
            source_version,
        } => {
            let report = native_assets::audio_inventory::import_bank(
                &installation,
                &scratch,
                &output,
                &source_version,
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(true)
        }
        #[cfg(feature = "import-bundles")]
        Action::AuditMovementAudio {
            installation,
            scratch,
            output,
            source_version,
            decode_one,
            strict,
        } => {
            let report = native_assets::audio_inventory::inventory(
                &installation,
                &scratch,
                &output,
                &source_version,
                decode_one,
            )?;
            eprintln!(
                "Movement audio: {} surfaces, {} definitions, {} clips, {} blockers; source unchanged; report {}",
                report.surfaces.len(),
                report.definitions.len(),
                report.clips.len(),
                report.blockers.len(),
                output.display()
            );
            Ok(!strict || report.blockers.is_empty())
        }
        Action::Workshop {
            root,
            source_kind,
            source_version,
            workers,
            output,
            strict,
        } => {
            let report = native_assets::workshop::inventory_to(
                &root,
                &output,
                native_assets::workshop::Options {
                    source_kind,
                    source_version,
                    workers,
                    ..Default::default()
                },
            )?;
            eprintln!(
                "Workshop root={}, packages={}, nodes={}, conflicts={}; source identity/Steam children remain unverified; report: {}",
                report.root_status,
                report.manifest.roots.len(),
                report.manifest.nodes.len(),
                report.conflicts.len(),
                output.display()
            );
            Ok(!strict || !report.has_errors())
        }
        #[cfg(feature = "import-bundles")]
        Action::AuditTutorial {
            installation,
            scratch,
            output,
            source_version,
            workers,
        } => {
            let report = native_assets::material_audit::audit_tutorial(
                &installation,
                &scratch,
                &output,
                &source_version,
                workers,
            )?;
            eprintln!(
                "Audited {} definitions, {} dependency nodes; metadata report: {}",
                report.manifest.roots.len(),
                report.manifest.nodes.len(),
                output.display()
            );
            Ok(true)
        }
        Action::Inspect {
            path,
            workers,
            strict,
            source_kind,
            workshop_id,
            source_version,
            report,
        } => {
            let origin = Origin::new(source_kind, workshop_id, source_version)?;
            let CollectedFiles {
                paths: files,
                skipped_links,
                other_files,
            } = collect(&path)?;
            // Never replace an input metadata file with a report.
            if let Some(output) = &report {
                let absolute_output = std::path::absolute(output)?;
                for input in &files {
                    if std::path::absolute(input)? == absolute_output {
                        return Err("The report path must differ from every input file".into());
                    }
                }
                if output.exists() {
                    return Err("Report already exists; choose a new output file".into());
                }
            }
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(usize::from(workers))
                .build()?;
            let records = inspect::records(&pool, &files, inspect::MAX_RETAINED, |p| {
                inspect_file(p, &path)
            })?;
            let mut guids = std::collections::BTreeMap::<String, Vec<String>>::new();
            for record in &records {
                if let Some(guid) = &record.canonical_guid {
                    guids
                        .entry(guid.clone())
                        .or_default()
                        .push(record.path.clone());
                }
            }
            let identity_conflicts = guids
                .into_iter()
                .filter(|(_, paths)| paths.len() > 1)
                .map(|(guid, paths)| IdentityConflict { guid, paths })
                .collect();
            let inventory = Inventory {
                schema: 2,
                origin,
                files: records.len(),
                parsed: records.iter().filter(|r| r.status == "parsed").count(),
                with_diagnostics: records
                    .iter()
                    .filter(|r| r.status == "parsed_with_diagnostics")
                    .count(),
                skipped_binary: records
                    .iter()
                    .filter(|r| r.status == "skipped_binary")
                    .count(),
                skipped_unsupported_asset: records
                    .iter()
                    .filter(|r| r.status == "skipped_unsupported_asset")
                    .count(),
                errors: records.iter().filter(|r| r.status == "error").count(),
                skipped_links,
                unsupported_containers: records
                    .iter()
                    .filter(|r| r.status == "unsupported_container")
                    .count(),
                unsupported_executables: records
                    .iter()
                    .filter(|r| r.status == "unsupported_executable")
                    .count(),
                other_files,
                identity_conflicts,
                records,
            };
            use std::io::Write;
            if let Some(path) = report {
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                {
                    let mut writer = io::BufWriter::new(&mut file);
                    serde_json::to_writer_pretty(&mut writer, &inventory)?;
                    writer.flush()?;
                }
                file.as_file().sync_all()?;
                // Publish only a complete report and never replace an existing target.
                file.persist_noclobber(path)?;
            }
            let mut out = io::BufWriter::new(io::stdout().lock());
            serde_json::to_writer_pretty(&mut out, &inventory)?;
            writeln!(out)?;
            out.flush()?;
            Ok(inventory.errors == 0
                && (!strict
                    || (inventory.with_diagnostics == 0
                        && inventory.identity_conflicts.is_empty())))
        }
        Action::Dump { path } => {
            let bytes = read_bounded(&path)?;
            let source = text(&bytes).ok_or("Input is binary or unsupported text encoding; only UTF-8 text metadata is supported")?;
            let parsed = native_dat::parse_report(source)?;
            println!("{}", serde_json::to_string_pretty(&parsed)?);
            Ok(parsed.diagnostics.is_empty())
        }
        #[cfg(feature = "import-bundles")]
        Action::ImportTutorial {
            installation,
            scratch,
            output,
            source_version,
        } => {
            let installation = fs::canonicalize(installation)?;
            let scratch = fs::canonicalize(scratch)?;
            let output_parent = output
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let output_parent = fs::canonicalize(output_parent)?;
            if scratch.starts_with(&installation) || output_parent.starts_with(&installation) {
                return Err("Scratch and cache must be outside the original installation".into());
            }
            if output.exists() {
                return Err("Cache already exists; choose a new output file".into());
            }
            let scene =
                native_assets::preview::import_tutorial(&installation, &scratch, &source_version)?;
            scene.save_new(&output)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "cache":output, "map":scene.map,"schema":scene.schema,
                    "terrain_dimensions":scene.terrain.dimensions,"spawn":scene.spawn,
                    "instances":scene.instances.len(),"vertices":scene.vertices.len(),
                    "textures":scene.textures.len(),"box_colliders":scene.box_colliders.len(),
                    "triangle_colliders":scene.triangle_colliders.len(),"ladders":scene.ladders.len(),"sources":scene.sources.len(),
                    "diagnostics":scene.diagnostics,
                }))?
            );
            Ok(true)
        }
    }
}

#[cfg(feature = "import-bundles")]
fn read_native(path: &Path, limit: u64) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err("Native input exceeds byte budget".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err("Native input grew beyond byte budget".into());
    }
    Ok(bytes)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("native-assets: {e}");
            ExitCode::FAILURE
        }
    }
}
