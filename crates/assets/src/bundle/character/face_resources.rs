//! CONTENT-015: two offline source lookups, never runtime/texture admission.
use super::CharacterIdentity;
use crate::{cache::SourceFile, source_io};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    mem::size_of,
    path::Path,
};
use unity_rs_core::{
    loader::AssetCollection,
    scene::resolve_object_reference,
    serialized::{AssetBundleContainerEntry, ContainerMetadataReadLimits, ObjectReference},
};

mod config;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod io_tests;
mod source;
#[cfg(test)]
mod tests;
pub mod texture0;

const SDK_PIN: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
const REQUEST_KEYS: [&str; 2] = ["Items/Faces/0/Texture.png", "Items/Faces/0/Emission.png"];
const MAX_CONFIG: u64 = 64 * 1024;
const MAX_CORE: u64 = 128 * 1024 * 1024;
const MAX_METADATA_OBJECT: u64 = 16 * 1024 * 1024;
const MAX_METADATA_TOTAL: u64 = 32 * 1024 * 1024;
const MAX_TRANSIENT: usize = 64 * 1024 * 1024;
const MAX_SELECTED: usize = 128 * 1024;
const MAX_REPORT: usize = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Outcome {
    MissingContainer,
    NullReference,
    InvalidNegativeFileId,
    UnresolvedLocal,
    UnresolvedExternal,
    WrongClass,
    InvalidPreloadRange,
    Duplicate,
    UniqueTexture2D,
}

#[derive(Debug, Serialize)]
pub struct Occurrence {
    class142: CharacterIdentity,
    ordinal: usize,
    raw_key: String,
    raw_file_id: i32,
    raw_path_id: i64,
    preload_index: usize,
    preload_size: usize,
    outcome: Outcome,
}
impl Occurrence {
    pub fn raw_key(&self) -> &str {
        &self.raw_key
    }
    pub fn class142(&self) -> &CharacterIdentity {
        &self.class142
    }
    pub const fn ordinal(&self) -> usize {
        self.ordinal
    }
    pub const fn outcome(&self) -> Outcome {
        self.outcome
    }
    pub const fn reference(&self) -> (i32, i64) {
        (self.raw_file_id, self.raw_path_id)
    }
    pub const fn preload_range(&self) -> (usize, usize) {
        (self.preload_index, self.preload_size)
    }
}
#[derive(Debug, Serialize)]
pub struct FaceRequest {
    requested_key: String,
    formatted_key: String,
    occurrences: Vec<Occurrence>,
    outcome: Outcome,
    target: Option<CharacterIdentity>,
}
impl FaceRequest {
    pub fn requested_key(&self) -> &str {
        &self.requested_key
    }
    pub fn formatted_key(&self) -> &str {
        &self.formatted_key
    }
    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }
    pub const fn outcome(&self) -> Outcome {
        self.outcome
    }
    pub fn target(&self) -> Option<&CharacterIdentity> {
        self.target.as_ref()
    }
}
#[derive(Debug, Default, Serialize)]
struct MetadataStats {
    class142_objects: usize,
    class142_bytes: u64,
    public_reader_calls: usize,
    transient_envelope_bytes_per_call: usize,
    metadata_hashed_bytes: u64,
    target_hashed_bytes: u64,
    unique_target_objects: usize,
    selected_metadata_bytes: usize,
    observations: Vec<ReadObservation>,
    requested_preload_slots_per_call: usize,
    requested_container_slots_per_call: usize,
    requested_dependency_slots_per_call: usize,
    requested_class_version_slots_per_call: usize,
    requested_string_bytes: usize,
    requested_total_string_bytes_per_call: usize,
}
#[derive(Debug, Serialize)]
struct ReadObservation {
    preload_count: usize,
    preload_capacity: usize,
    container_count: usize,
    container_capacity: usize,
    dependencies_count: usize,
    dependencies_capacity: usize,
    string_bytes: usize,
    string_capacity_bytes: usize,
}
struct Inspection {
    requests: [FaceRequest; 2],
    stats: MetadataStats,
}

/// Private construction: this records only this source reader's observations.
pub struct Face0ResourceAudit {
    report: Face0Report,
}
impl Face0ResourceAudit {
    pub const fn report(&self) -> &Face0Report {
        &self.report
    }
    pub fn requests(&self) -> &[FaceRequest; 2] {
        &self.report.requests
    }
    pub const fn closure_complete(&self) -> bool {
        self.report.closure_complete
    }
}
#[derive(Serialize)]
pub struct Face0Report {
    schema: &'static str,
    sdk_pin: &'static str,
    domain: &'static str,
    matching_policy: &'static str,
    scope: &'static str,
    sources: [SourceFile; 2],
    generation: u32,
    asset_prefix: String,
    requests: [FaceRequest; 2],
    closure_complete: bool,
    source_stats: source::SourceStats,
    metadata_stats: MetadataStats,
}
impl Face0Report {
    pub fn sources(&self) -> &[SourceFile; 2] {
        &self.sources
    }
    pub fn requests(&self) -> &[FaceRequest; 2] {
        &self.requests
    }
    pub const fn closure_complete(&self) -> bool {
        self.closure_complete
    }
}

pub fn audit_original_face0_resources(
    installation: &Path,
    scratch: &Path,
) -> Result<Face0ResourceAudit, String> {
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Face scratch must be outside installation".into());
    }
    let fingerprints = [
        source_io::fingerprint(&root, "Bundles/MasterBundle.dat", MAX_CONFIG)?,
        source_io::fingerprint(&root, "Bundles/core.masterbundle", MAX_CORE)?,
    ];
    let bytes = verified_config(&root, &fingerprints[0])?;
    let config = config::parse(&bytes)?;
    // Both formatted requests and the retained prefix must fit before allocating
    // them. This is separate from the public reader's transient string budget.
    config
        .asset_prefix
        .len()
        .checked_mul(4)
        .and_then(|n| n.checked_add(8192))
        .filter(|n| *n <= MAX_SELECTED)
        .ok_or("Selected request/prefix cap before formatting")?;
    let formatted = [
        config.formatted(REQUEST_KEYS[0])?,
        config.formatted(REQUEST_KEYS[1])?,
    ];
    let opened = source::open(&root, &scratch, &fingerprints[1])?;
    let inspection = inspect(&opened.collection, &formatted)?;
    for (expected, limit) in fingerprints.iter().zip([MAX_CONFIG, MAX_CORE]) {
        let actual = source_io::fingerprint(&root, &expected.path, limit)?;
        if actual.bytes != expected.bytes || actual.sha256 != expected.sha256 {
            return Err(format!(
                "Face source changed during audit: {}",
                expected.path
            ));
        }
    }
    let report = Face0Report {
        schema: "FACE0_RESOURCE_IDENTITIES_V1",
        sdk_pin: SDK_PIN,
        domain: "Windows19/Unity2022.3.62f3/serialized22/little-endian; no game-build equivalence",
        matching_policy: "ASCII-fold exact full container path; raw spelling/duplicates retained; no fallback",
        scope: "Offline original object bytes/identities only; no Unity execution, pixels, runtime appearance, shader defaults or runtime/cache admission",
        closure_complete: inspection
            .requests
            .iter()
            .all(|r| r.outcome == Outcome::UniqueTexture2D),
        sources: fingerprints,
        generation: config.generation,
        asset_prefix: config.asset_prefix,
        requests: inspection.requests,
        source_stats: opened.stats,
        metadata_stats: inspection.stats,
    };
    check_report_size(&report)?;
    Ok(Face0ResourceAudit { report })
}

pub fn write_original_face0_resources(
    installation: &Path,
    scratch: &Path,
    output: &Path,
) -> Result<Face0ResourceAudit, String> {
    let root = source_io::plain_directory(installation)?;
    let output = source_io::checked_output(&root, output)?;
    let audit = audit_original_face0_resources(&root, scratch)?;
    publish(&root, &output, &audit.report)?;
    Ok(audit)
}
fn publish(root: &Path, output: &Path, report: &impl Serialize) -> Result<(), String> {
    source_io::save_json_new(report, root, output, MAX_REPORT)
}
fn verified_config(root: &Path, expected: &SourceFile) -> Result<Vec<u8>, String> {
    if expected.bytes > MAX_CONFIG {
        return Err("Config byte cap before read".into());
    }
    let mut input = fs::File::open(source_io::checked_input(root, &expected.path)?).map_err(err)?;
    if input.metadata().map_err(err)?.len() != expected.bytes {
        return Err("Config source length changed".into());
    }
    let length = usize::try_from(expected.bytes).map_err(err)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).map_err(err)?;
    bytes.resize(length, 0);
    input.read_exact(&mut bytes).map_err(err)?;
    let mut extra = [0];
    if input.read(&mut extra).map_err(err)? != 0
        || format!("{:x}", Sha256::digest(&bytes)) != expected.sha256
    {
        return Err("Config source fingerprint changed".into());
    }
    Ok(bytes)
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn metadata_limits() -> ContainerMetadataReadLimits {
    ContainerMetadataReadLimits {
        maximum_preload_references: 1_000_000,
        maximum_container_entries: 100_000,
        maximum_dependencies: 4096,
        maximum_class_version_entries: 4096,
        maximum_string_bytes: 4096,
        maximum_total_string_bytes: 8 * 1024 * 1024,
    }
}
fn transient_envelope(l: ContainerMetadataReadLimits) -> Result<usize, String> {
    let terms = [
        (l.maximum_preload_references, size_of::<ObjectReference>()),
        (
            l.maximum_container_entries,
            size_of::<AssetBundleContainerEntry>(),
        ),
        (l.maximum_dependencies, size_of::<String>()),
    ];
    let mut size = l
        .maximum_total_string_bytes
        .checked_add(8 * 1024 * 1024)
        .ok_or("Transient sum overflow")?;
    for (n, width) in terms {
        size = size
            .checked_add(n.checked_mul(width).ok_or("Transient product overflow")?)
            .ok_or("Transient sum overflow")?;
    }
    if size > MAX_TRANSIENT {
        return Err("Public class142 transient envelope exceeds64MiB before reader".into());
    }
    Ok(size)
}
fn preload_valid(index: usize, size: usize, total: usize) -> bool {
    index.checked_add(size).is_some_and(|end| end <= total)
}
fn inspect(collection: &AssetCollection, formatted: &[String; 2]) -> Result<Inspection, String> {
    inspect_with(collection, formatted, || {})
}
fn inspect_with(
    collection: &AssetCollection,
    formatted: &[String; 2],
    mut before_reader: impl FnMut(),
) -> Result<Inspection, String> {
    source::admit_names(
        &collection
            .serialized_files()
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
    )?;
    let l = metadata_limits();
    let selected_base = formatted
        .iter()
        .try_fold(0usize, |n, k| {
            n.checked_add(k.len())
                .ok_or("Selected request sum overflow")
        })?
        .checked_mul(2)
        .and_then(|n| n.checked_add(4096))
        .filter(|n| *n <= MAX_SELECTED)
        .ok_or("Selected request cap before retain")?;
    let mut stats = MetadataStats {
        transient_envelope_bytes_per_call: transient_envelope(l)?,
        requested_preload_slots_per_call: l.maximum_preload_references,
        requested_container_slots_per_call: l.maximum_container_entries,
        requested_dependency_slots_per_call: l.maximum_dependencies,
        requested_class_version_slots_per_call: l.maximum_class_version_entries,
        requested_string_bytes: l.maximum_string_bytes,
        requested_total_string_bytes_per_call: l.maximum_total_string_bytes,
        selected_metadata_bytes: selected_base,
        ..Default::default()
    };
    // Enumerate and admit ALL class142 objects before the first public metadata call.
    let mut objects = Vec::new();
    for (fi, f) in collection.serialized_files().iter().enumerate() {
        if f.file.unity_version.full_version != "2022.3.62f3"
            || f.file.header.version.0 != 22
            || f.file.header.endianness != 0
            || f.file.target_platform != 19
        {
            return Err("Unsupported face serialized source layout".into());
        }
        for (oi, o) in f
            .file
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.class_id == 142)
        {
            stats.class142_bytes = stats
                .class142_bytes
                .checked_add(o.byte_size)
                .ok_or("class142 byte sum overflow")?;
            if objects.len() >= 4
                || o.byte_size > MAX_METADATA_OBJECT
                || stats.class142_bytes > MAX_METADATA_TOTAL
            {
                return Err(format!(
                    "class142 preflight budget before first reader: {} objects, {}B object, {}B total",
                    objects.len() + 1,
                    o.byte_size,
                    stats.class142_bytes
                ));
            }
            objects.push((fi, oi));
        }
    }
    stats.class142_objects = objects.len();
    let mut requests = std::array::from_fn(|i| FaceRequest {
        requested_key: REQUEST_KEYS[i].into(),
        formatted_key: formatted[i].clone(),
        occurrences: Vec::new(),
        outcome: Outcome::MissingContainer,
        target: None,
    });
    let mut targets: [Vec<Option<(usize, usize)>>; 2] = [Vec::new(), Vec::new()];
    for (fi, oi) in objects {
        let loaded = &collection.serialized_files()[fi];
        before_reader();
        stats.public_reader_calls += 1;
        let metadata = loaded
            .file
            .read_asset_bundle_metadata(oi, metadata_limits())
            .map_err(err)?;
        if metadata.is_streamed_scene_asset_bundle {
            return Err("Unsupported streamed scene class142".into());
        }
        let strings = std::iter::once(&metadata.name)
            .chain(std::iter::once(&metadata.object_name))
            .chain(metadata.asset_bundle_name.iter())
            .chain(metadata.dependencies.iter())
            .chain(metadata.container.iter().map(|e| &e.key));
        let (mut lengths, mut capacities) = (0usize, 0usize);
        for s in strings {
            lengths = lengths
                .checked_add(s.len())
                .ok_or("Observed strings overflow")?;
            capacities = capacities
                .checked_add(s.capacity())
                .ok_or("Observed capacities overflow")?;
        }
        stats.observations.push(ReadObservation {
            preload_count: metadata.preload_table.len(),
            preload_capacity: metadata.preload_table.capacity(),
            container_count: metadata.container.len(),
            container_capacity: metadata.container.capacity(),
            dependencies_count: metadata.dependencies.len(),
            dependencies_capacity: metadata.dependencies.capacity(),
            string_bytes: lengths,
            string_capacity_bytes: capacities,
        });
        let mut physical = None;
        for (ordinal, entry) in metadata.container.iter().enumerate() {
            let Some(ri) = formatted
                .iter()
                .position(|k| entry.key.eq_ignore_ascii_case(k))
            else {
                continue;
            };
            if requests[ri].occurrences.len() >= 8 || entry.key.len() > 1024 {
                return Err("Selected face match/key cap before retain".into());
            }
            let add = entry
                .key
                .len()
                .checked_add(loaded.path.len())
                .and_then(|n| n.checked_add(512 + size_of::<Occurrence>()))
                .ok_or("Selected metadata size overflow")?;
            stats.selected_metadata_bytes = stats
                .selected_metadata_bytes
                .checked_add(add)
                .filter(|v| *v <= MAX_SELECTED)
                .ok_or("Selected metadata128KiB cap before retain")?;
            if physical.is_none() {
                physical = Some(identity(
                    collection,
                    fi,
                    oi,
                    &mut stats.metadata_hashed_bytes,
                    MAX_METADATA_OBJECT,
                    MAX_METADATA_TOTAL,
                )?);
            }
            let (outcome, target) =
                resolve_entry(collection, fi, entry, metadata.preload_table.len());
            requests[ri].occurrences.push(Occurrence {
                class142: physical
                    .as_ref()
                    .ok_or("Missing physical identity")?
                    .clone(),
                ordinal,
                raw_key: entry.key.clone(),
                raw_file_id: entry.asset.file_id,
                raw_path_id: entry.asset.path_id,
                preload_index: entry.preload_index,
                preload_size: entry.preload_size,
                outcome,
            });
            targets[ri].push(target);
        }
        // metadata and all transient Vec/String allocations are dropped here.
    }
    let mut unique = BTreeMap::new();
    for (ri, request) in requests.iter_mut().enumerate() {
        request.outcome = match request.occurrences.as_slice() {
            [] => Outcome::MissingContainer,
            [only] => only.outcome,
            _ => Outcome::Duplicate,
        };
        if request.outcome == Outcome::UniqueTexture2D {
            let key = targets[ri][0].ok_or("Unique target key missing")?;
            let add = collection.serialized_files()[key.0]
                .path
                .len()
                .checked_add(256)
                .ok_or("Selected target metadata overflow")?;
            stats.selected_metadata_bytes = stats
                .selected_metadata_bytes
                .checked_add(add)
                .filter(|n| *n <= MAX_SELECTED)
                .ok_or("Selected target cap before hash/retain")?;
            if let std::collections::btree_map::Entry::Vacant(slot) = unique.entry(key) {
                slot.insert(identity(
                    collection,
                    key.0,
                    key.1,
                    &mut stats.target_hashed_bytes,
                    MAX_METADATA_OBJECT,
                    MAX_METADATA_TOTAL,
                )?);
            }
            request.target = unique.get(&key).cloned();
        }
    }
    stats.unique_target_objects = unique.len();
    Ok(Inspection { requests, stats })
}
fn resolve_entry(
    collection: &AssetCollection,
    fi: usize,
    entry: &AssetBundleContainerEntry,
    preloads: usize,
) -> (Outcome, Option<(usize, usize)>) {
    if !preload_valid(entry.preload_index, entry.preload_size, preloads) {
        return (Outcome::InvalidPreloadRange, None);
    }
    if entry.asset.file_id < 0 {
        return (Outcome::InvalidNegativeFileId, None);
    }
    if entry.asset.path_id == 0 {
        return (Outcome::NullReference, None);
    }
    match resolve_object_reference(collection, fi, entry.asset) {
        Ok(Some(target)) if target.object.class_id == 28 => (
            Outcome::UniqueTexture2D,
            Some((target.file_index, target.object_index)),
        ),
        Ok(Some(_)) => (Outcome::WrongClass, None),
        _ => (
            if entry.asset.file_id == 0 {
                Outcome::UnresolvedLocal
            } else {
                Outcome::UnresolvedExternal
            },
            None,
        ),
    }
}
fn identity(
    collection: &AssetCollection,
    fi: usize,
    oi: usize,
    used: &mut u64,
    single: u64,
    total: u64,
) -> Result<CharacterIdentity, String> {
    let loaded = &collection.serialized_files()[fi];
    let object = &loaded.file.objects[oi];
    let next = used
        .checked_add(object.byte_size)
        .filter(|v| object.byte_size <= single && *v <= total)
        .ok_or("Identity hash budget before object read")?;
    *used = next;
    let mut input = loaded.file.object_region(oi).map_err(err)?.cursor();
    let mut hash = Sha256::new();
    let mut remaining = object.byte_size;
    let mut buffer = [0; 65536];
    while remaining > 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        input.read_exact(&mut buffer[..count]).map_err(err)?;
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    Ok(CharacterIdentity {
        serialized_file: loaded.path.clone(),
        path_id: object.path_id.to_string(),
        class_id: object.class_id,
        object_bytes: object.byte_size,
        object_sha256: format!("{:x}", hash.finalize()),
    })
}
struct CountReport(usize);
impl Write for CountReport {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n < MAX_REPORT)
            .ok_or_else(|| std::io::Error::other("Face report128KiB cap"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn check_report_size(report: &impl Serialize) -> Result<(), String> {
    serde_json::to_writer_pretty(CountReport(0), report).map_err(err)
}
