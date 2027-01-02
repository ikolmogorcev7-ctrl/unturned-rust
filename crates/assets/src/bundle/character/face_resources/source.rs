//! Narrow public source adapter. No lazy whole-block/texture/resource reader.
use crate::{cache::SourceFile, source_io};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
};
use unity_rs_core::{
    bundle::{BundleParseLimits, CompressionType, UnityFsBundle},
    endian::{Endian, EndianReader},
    loader::{AssetCollection, AssetLoadLimits, LoadedSerializedFile},
    serialized::{SerializedFile, SerializedOpenOptions, SerializedParseLimits},
    serialized_file::SerializedFileHeader,
    source::{Region, Source},
};

const MAX_COMPRESSED: u64 = 128 * 1024 * 1024;
const MAX_EXPANDED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_FROZEN: u64 = 256 * 1024 * 1024;
const MAX_METADATA: u64 = 64 * 1024 * 1024;
const MAX_OBJECTS: usize = 200_000;
const MAX_NODES: usize = 500_000;
const MAX_TT_STRINGS: usize = 32 * 1024 * 1024;
const MAX_FILES: usize = 4;
const MAX_PATH: usize = 4096;
const MAX_INDEX: usize = 300_000;

pub(super) struct OpenedSource {
    pub(super) collection: AssetCollection,
    pub(super) stats: SourceStats,
}
#[derive(Debug, Serialize)]
pub(super) struct SourceCaps {
    compressed_bytes: u64,
    expanded_disk_bytes: u64,
    frozen_serialized_bytes: u64,
    serialized_files: usize,
    blocks: usize,
    entries: usize,
    path_bytes: usize,
    blocks_info_bytes: u64,
    lzma_memory_kib: u32,
    metadata_bytes: u64,
    objects: usize,
    regular_types_per_file: usize,
    reference_types_per_file: usize,
    type_tree_nodes: usize,
    joint_raw_and_resolved_tt_strings: usize,
    reference_index_entries: usize,
    resource_index_entries: usize,
    tt_string_partition: &'static str,
}
impl Default for SourceCaps {
    fn default() -> Self {
        Self {
            compressed_bytes: MAX_COMPRESSED,
            expanded_disk_bytes: MAX_EXPANDED,
            frozen_serialized_bytes: MAX_FROZEN,
            serialized_files: MAX_FILES,
            blocks: 4096,
            entries: 4096,
            path_bytes: MAX_PATH,
            blocks_info_bytes: 16 * 1024 * 1024,
            lzma_memory_kib: 64 * 1024,
            metadata_bytes: MAX_METADATA,
            objects: MAX_OBJECTS,
            regular_types_per_file: 2048,
            reference_types_per_file: 2048,
            type_tree_nodes: MAX_NODES,
            joint_raw_and_resolved_tt_strings: MAX_TT_STRINGS,
            reference_index_entries: MAX_INDEX,
            resource_index_entries: 0,
            tt_string_partition: "Before each parser: half remaining joint allowance for raw buffers, remainder for resolved strings; conservative refusal is possible",
        }
    }
}
#[derive(Debug, Default, Serialize)]
pub(super) struct SourceStats {
    caps: SourceCaps,
    compressed_bytes: u64,
    expanded_disk_bytes: u64,
    blocks: usize,
    entries: usize,
    serialized_files: usize,
    resource_entries_not_materialized: usize,
    frozen_serialized_bytes: u64,
    metadata_bytes: u64,
    objects: usize,
    regular_types: usize,
    reference_types: usize,
    type_tree_nodes: usize,
    raw_tt_string_bytes: usize,
    resolved_tt_string_bytes: usize,
    reference_index_entries: usize,
    resource_index_entries: usize,
    header_reader_calls: usize,
    serialized_parser_calls: usize,
    verified_entry_digests: usize,
    compressed_snapshot_dropped_before_parsing: bool,
    frozen_before_first_parser: bool,
    observations: Vec<ParseObservation>,
}
#[derive(Debug, Serialize)]
struct ParseObservation {
    path: String,
    metadata_bytes: u64,
    objects: usize,
    object_capacity: usize,
    regular_types: usize,
    regular_type_capacity: usize,
    reference_types: usize,
    reference_type_capacity: usize,
    type_tree_nodes: usize,
    type_tree_node_capacity: usize,
    raw_tt_string_bytes: usize,
    raw_tt_string_capacity: usize,
    resolved_tt_string_bytes: usize,
    resolved_tt_string_capacity: usize,
    raw_tt_string_allowance: usize,
    resolved_tt_string_allowance: usize,
}

/// Same portable basename admission used before production reference indexing.
pub(super) fn admit_names(names: &[&str]) -> Result<(), String> {
    if names.is_empty() || names.len() > MAX_FILES {
        return Err("Face source requires1..4 serialized names".into());
    }
    let mut basenames: Vec<&str> = Vec::new();
    for name in names {
        if name.is_empty()
            || name.len() > MAX_PATH
            || name.contains(['\0', ':'])
            || name
                .split(['/', '\\'])
                .any(|s| s.is_empty() || s == "." || s == ".." || s.ends_with(['.', ' ']))
        {
            return Err("Invalid portable serialized entry path".into());
        }
        let basename = name
            .rsplit(['/', '\\'])
            .next()
            .ok_or("Missing serialized basename")?;
        if !basename.is_ascii() {
            return Err(
                "Non-ASCII serialized basename is outside portable ASCII-fold profile".into(),
            );
        }
        if basenames
            .iter()
            .any(|old| old.eq_ignore_ascii_case(basename))
        {
            return Err(format!(
                "Duplicate portable ASCII-fold serialized basename: {basename}"
            ));
        }
        basenames.push(basename);
    }
    Ok(())
}
struct EntryPlan {
    path: String,
    offset: u64,
    size: u64,
}
struct FrozenEntry {
    path: String,
    region: Region,
}
struct Frozen(Vec<u8>);
impl Source for Frozen {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(io::Error::other)?;
        let end = start
            .checked_add(output.len())
            .ok_or_else(|| io::Error::other("Frozen entry offset overflow"))?;
        let input = self
            .0
            .get(start..end)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Frozen entry range"))?;
        output.copy_from_slice(input);
        Ok(())
    }
}
fn immutable(bytes: Vec<u8>) -> Result<Region, String> {
    let size = bytes.len() as u64;
    Region::new(Arc::new(Frozen(bytes)), 0, size).map_err(error)
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn checked_add(a: u64, b: u64, cap: u64, what: &str) -> Result<u64, String> {
    a.checked_add(b).filter(|n| *n <= cap).ok_or_else(|| {
        format!("Face source {what}: requested={a}+{b}, cap={cap} before next operation")
    })
}
fn before_copies<T>(sizes: &[u64], copy: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if sizes.is_empty() || sizes.len() > MAX_FILES {
        return Err("Face serialized-entry count must be1..4".into());
    }
    let mut total = 0;
    for (ordinal, &size) in sizes.iter().enumerate() {
        if size > MAX_FROZEN {
            return Err(format!(
                "Face serialized entry#{ordinal}: requested={size} bytes, cap={MAX_FROZEN} before copy"
            ));
        }
        total = checked_add(total, size, MAX_FROZEN, "aggregate frozen serialized bytes")?;
    }
    copy()
}
fn before_index<T>(
    files: Vec<LoadedSerializedFile>,
    index: impl FnOnce(Vec<LoadedSerializedFile>) -> Result<T, String>,
) -> Result<T, String> {
    admit_names(&files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>())?;
    index(files)
}

/// Hash admitted serialized ranges while writing bytes derived from the verified
/// compressed snapshot. Mutable disk content alone never authenticates an entry.
struct Spool<'a, W> {
    output: W,
    plans: &'a [EntryPlan],
    hashes: Vec<Sha256>,
    written: u64,
}
impl<W: Write> Write for Spool<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= MAX_EXPANDED)
            .ok_or_else(|| io::Error::other("Face expanded disk cap before write"))?;
        let count = self.output.write(bytes)?;
        let end = self.written + count as u64;
        for (plan, hash) in self.plans.iter().zip(&mut self.hashes) {
            let begin = self.written.max(plan.offset);
            let finish = end.min(plan.offset + plan.size); // Plans were range-checked.
            if begin < finish {
                hash.update(
                    &bytes[(begin - self.written) as usize..(finish - self.written) as usize],
                );
            }
        }
        self.written = end;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

pub(super) fn open(root: &Path, scratch: &Path, core: &SourceFile) -> Result<OpenedSource, String> {
    if core.bytes > MAX_COMPRESSED {
        return Err(format!(
            "Face compressed path={}: requested={} bytes, cap={MAX_COMPRESSED} before source read",
            core.path, core.bytes
        ));
    }
    if core.path != "Bundles/core.masterbundle"
        || core.sha256.len() != 64
        || !core
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(
            "Face core fingerprint path/size/hash outside explicit profile before source read"
                .into(),
        );
    }
    let root = source_io::plain_directory(root)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Face scratch must be outside installation".into());
    }
    let path = source_io::checked_input(&root, &core.path)?;
    if !fs::metadata(&path).map_err(error)?.is_file() {
        return Err("Face core must be a regular file".into());
    }
    let input = super::super::frozen_source::freeze(&path, core, &mut 0)?;
    let bundle = UnityFsBundle::open_with_limits(
        &input,
        BundleParseLimits {
            max_blocks_info_size: 16 * 1024 * 1024,
            max_blocks: 4096,
            max_entries: 4096,
            max_path_length: MAX_PATH,
            max_entry_read_size: MAX_FROZEN,
            max_compressed_block_size: MAX_COMPRESSED,
            max_uncompressed_block_size: MAX_EXPANDED,
            max_lzma_memory_kib: 64 * 1024,
            ..Default::default()
        },
    )
    .map_err(error)?;
    if bundle.header.common.unity_revision.full_version != "2022.3.62f3" {
        return Err("Face bundle requires Unity2022.3.62f3".into());
    }
    let mut expanded_bytes = 0;
    for block in &bundle.blocks {
        if !matches!(
            block.compression,
            CompressionType::None | CompressionType::Lzma
        ) {
            return Err("Face source supports only stored/LZMA disk spooling".into());
        }
        if block.uncompressed_offset != expanded_bytes {
            return Err("Face block logical offset mismatch".into());
        }
        expanded_bytes = checked_add(
            expanded_bytes,
            u64::from(block.uncompressed_size),
            MAX_EXPANDED,
            "expanded disk bytes",
        )?;
    }
    let mut plans = Vec::new();
    for entry in &bundle.entries {
        entry
            .offset
            .checked_add(entry.size)
            .filter(|end| *end <= expanded_bytes)
            .ok_or("Face entry range exceeds expanded stream")?;
        if entry.flags & 4 != 0 {
            if plans.len() == MAX_FILES {
                return Err("Face serialized-entry count exceeds4 before first copy".into());
            }
            plans.push(EntryPlan {
                path: entry.path.clone(),
                offset: entry.offset,
                size: entry.size,
            });
        }
    }
    admit_names(&plans.iter().map(|p| p.path.as_str()).collect::<Vec<_>>())?;
    let sizes: Vec<_> = plans.iter().map(|p| p.size).collect();
    before_copies(&sizes, || Ok(())).map_err(|e| {
        format!(
            "{e}; entries={:?}",
            plans.iter().map(|p| (&p.path, p.size)).collect::<Vec<_>>()
        )
    })?;
    let mut stats = SourceStats {
        compressed_bytes: core.bytes,
        expanded_disk_bytes: expanded_bytes,
        blocks: bundle.blocks.len(),
        entries: bundle.entries.len(),
        serialized_files: plans.len(),
        resource_entries_not_materialized: bundle.entries.len() - plans.len(),
        frozen_serialized_bytes: sizes.iter().sum(),
        ..Default::default()
    };
    let mut disk = tempfile::NamedTempFile::new_in(&scratch).map_err(error)?;
    let hashes = {
        let mut output = Spool {
            output: &mut disk,
            plans: &plans,
            hashes: (0..plans.len()).map(|_| Sha256::new()).collect(),
            written: 0,
        };
        for block in &bundle.blocks {
            let compressed = input
                .subregion(block.compressed_offset, u64::from(block.compressed_size))
                .map_err(error)?;
            match block.compression {
                CompressionType::None => {
                    if block.compressed_size != block.uncompressed_size {
                        return Err("Stored face block size mismatch".into());
                    }
                    let copied = io::copy(&mut compressed.cursor(), &mut output).map_err(error)?;
                    if copied != u64::from(block.uncompressed_size) {
                        return Err("Stored face block truncated".into());
                    }
                }
                CompressionType::Lzma => crate::bundle::spool_lzma(
                    compressed.cursor(),
                    u64::from(block.uncompressed_size),
                    &mut output,
                )?,
                _ => return Err("Unsupported face block codec".into()),
            }
        }
        output.flush().map_err(error)?;
        if output.written != expanded_bytes {
            return Err("Expanded face stream length mismatch".into());
        }
        output
            .hashes
            .into_iter()
            .map(|h| <[u8; 32]>::from(h.finalize()))
            .collect::<Vec<_>>()
    };
    if disk.as_file().metadata().map_err(error)?.len() != expanded_bytes {
        return Err("Face spool disk length mismatch".into());
    }
    let expanded = Region::from_file(disk.path()).map_err(error)?;
    let frozen = before_copies(&sizes, || {
        let mut frozen = Vec::new();
        for (plan, expected) in plans.into_iter().zip(hashes) {
            let length = usize::try_from(plan.size).map_err(error)?;
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(length).map_err(error)?;
            bytes.resize(length, 0);
            expanded
                .subregion(plan.offset, plan.size)
                .map_err(error)?
                .cursor()
                .read_exact(&mut bytes)
                .map_err(error)?;
            if <[u8; 32]>::from(Sha256::digest(&bytes)) != expected {
                return Err(
                    "Frozen serialized entry differs from snapshot-derived spool digest".into(),
                );
            }
            frozen.push(FrozenEntry {
                path: plan.path,
                region: immutable(bytes)?,
            });
            stats.verified_entry_digests += 1;
        }
        Ok(frozen)
    })?;
    // Both owners retain the compressed snapshot. Neither survives parsing.
    drop(bundle);
    drop(input);
    drop(expanded);
    drop(disk);
    stats.compressed_snapshot_dropped_before_parsing = true;
    stats.frozen_before_first_parser = true;
    let files = parse_frozen(frozen, &mut stats, |region, options| {
        SerializedFile::open_with_options(region, options).map_err(error)
    })?;
    let collection = before_index(files, |files| {
        let mut collection = AssetCollection::from_loaded_parts(files, Vec::new());
        collection
            .rebuild_reference_index(AssetLoadLimits {
                maximum_reference_index_entries: MAX_INDEX,
                maximum_resource_index_entries: 0,
                ..Default::default()
            })
            .map_err(error)?;
        Ok(collection)
    })?;
    stats.reference_index_entries = stats
        .objects
        .checked_add(stats.serialized_files)
        .ok_or("Face index count overflow")?;
    Ok(OpenedSource { collection, stats })
}

fn parse_frozen(
    entries: Vec<FrozenEntry>,
    stats: &mut SourceStats,
    mut parse: impl FnMut(Region, SerializedOpenOptions) -> Result<SerializedFile, String>,
) -> Result<Vec<LoadedSerializedFile>, String> {
    admit_names(&entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>())?;
    let mut metadata = Vec::new();
    let mut total = 0;
    for entry in &entries {
        let mut reader = EndianReader::new(entry.region.cursor(), Endian::Big);
        let header = SerializedFileHeader::read(&mut reader).map_err(error)?;
        stats.header_reader_calls += 1;
        if header.version.0 != 22 || header.endianness != 0 {
            return Err(format!(
                "Face serialized layout path={}: format={}, endian={}; requires22/0 before metadata parser",
                entry.path, header.version.0, header.endianness
            ));
        }
        let range = header.metadata_range().map_err(error)?;
        let size = range
            .end
            .checked_sub(range.start)
            .ok_or("Face metadata range overflow")?;
        total = checked_add(total, size, MAX_METADATA, "aggregate metadata bytes")?;
        metadata.push(size);
    }
    let mut files = Vec::new();
    for (entry, metadata_bytes) in entries.into_iter().zip(metadata) {
        let tt_used = stats
            .raw_tt_string_bytes
            .checked_add(stats.resolved_tt_string_bytes)
            .ok_or("Face TT strings overflow")?;
        let remaining_tt = MAX_TT_STRINGS
            .checked_sub(tt_used)
            .ok_or("Face TT joint strings exceeded")?;
        let raw_allowance = remaining_tt / 2;
        let resolved_allowance = remaining_tt - raw_allowance;
        let nodes = MAX_NODES
            .checked_sub(stats.type_tree_nodes)
            .ok_or("Face TT node budget exceeded")?;
        let objects = MAX_OBJECTS
            .checked_sub(stats.objects)
            .ok_or("Face object budget exceeded")?;
        let options = SerializedOpenOptions {
            limits: SerializedParseLimits {
                maximum_metadata_bytes: MAX_METADATA
                    .checked_sub(stats.metadata_bytes)
                    .ok_or("Face metadata budget exceeded")?,
                maximum_types: 2048,
                maximum_reference_types: 2048,
                maximum_objects: objects,
                maximum_script_types: MAX_OBJECTS,
                maximum_externals: MAX_OBJECTS,
                maximum_type_tree_nodes: nodes,
                maximum_total_type_tree_nodes: nodes,
                maximum_type_tree_depth: 256,
                maximum_string_buffer_bytes: raw_allowance,
                maximum_total_string_buffer_bytes: raw_allowance,
                maximum_string_bytes: MAX_PATH,
                maximum_materialized_metadata_string_bytes: resolved_allowance,
                maximum_resolved_type_tree_string_bytes: resolved_allowance,
                maximum_type_dependencies: MAX_OBJECTS,
            },
            unity_version_override: None,
            bundle_version_hint: None,
            strict_unity_versions: true,
        };
        stats.serialized_parser_calls += 1;
        let file = parse(entry.region, options)?;
        if file.unity_version_string != "2022.3.62f3"
            || file.unity_version.full_version != "2022.3.62f3"
            || file.target_platform != 19
            || file.header.version.0 != 22
            || file.header.endianness != 0
        {
            return Err(
                "Face serialized source requires declared Unity2022.3.62f3 Windows19 format22 LE"
                    .into(),
            );
        }
        let mut observation = ParseObservation {
            path: entry.path.clone(),
            metadata_bytes,
            objects: file.objects.len(),
            object_capacity: file.objects.capacity(),
            regular_types: file.types.len(),
            regular_type_capacity: file.types.capacity(),
            reference_types: file.reference_types.len(),
            reference_type_capacity: file.reference_types.capacity(),
            type_tree_nodes: 0,
            type_tree_node_capacity: 0,
            raw_tt_string_bytes: 0,
            raw_tt_string_capacity: 0,
            resolved_tt_string_bytes: 0,
            resolved_tt_string_capacity: 0,
            raw_tt_string_allowance: raw_allowance,
            resolved_tt_string_allowance: resolved_allowance,
        };
        for tree in file
            .types
            .iter()
            .chain(&file.reference_types)
            .filter_map(|t| t.type_tree.as_ref())
        {
            observation.type_tree_nodes = observation
                .type_tree_nodes
                .checked_add(tree.nodes.len())
                .ok_or("Face node count overflow")?;
            observation.type_tree_node_capacity = observation
                .type_tree_node_capacity
                .checked_add(tree.nodes.capacity())
                .ok_or("Face node capacity overflow")?;
            observation.raw_tt_string_bytes = observation
                .raw_tt_string_bytes
                .checked_add(tree.string_buffer.len())
                .ok_or("Face raw TT string count overflow")?;
            observation.raw_tt_string_capacity = observation
                .raw_tt_string_capacity
                .checked_add(tree.string_buffer.capacity())
                .ok_or("Face raw TT capacity overflow")?;
            for node in &tree.nodes {
                for text in [&node.type_name, &node.field_name] {
                    observation.resolved_tt_string_bytes = observation
                        .resolved_tt_string_bytes
                        .checked_add(text.len())
                        .ok_or("Face resolved TT string overflow")?;
                    observation.resolved_tt_string_capacity = observation
                        .resolved_tt_string_capacity
                        .checked_add(text.capacity())
                        .ok_or("Face resolved TT capacity overflow")?;
                }
            }
        }
        stats.metadata_bytes = checked_add(
            stats.metadata_bytes,
            metadata_bytes,
            MAX_METADATA,
            "metadata bytes",
        )?;
        stats.objects = stats
            .objects
            .checked_add(observation.objects)
            .filter(|n| *n <= MAX_OBJECTS)
            .ok_or("Face object aggregate exceeded")?;
        stats.type_tree_nodes = stats
            .type_tree_nodes
            .checked_add(observation.type_tree_nodes)
            .filter(|n| *n <= MAX_NODES)
            .ok_or("Face node aggregate exceeded")?;
        stats.raw_tt_string_bytes = stats
            .raw_tt_string_bytes
            .checked_add(observation.raw_tt_string_bytes)
            .ok_or("Face raw TT aggregate overflow")?;
        stats.resolved_tt_string_bytes = stats
            .resolved_tt_string_bytes
            .checked_add(observation.resolved_tt_string_bytes)
            .ok_or("Face resolved TT aggregate overflow")?;
        stats
            .raw_tt_string_bytes
            .checked_add(stats.resolved_tt_string_bytes)
            .filter(|n| *n <= MAX_TT_STRINGS)
            .ok_or("Face TT joint strings exceeded")?;
        stats.regular_types += observation.regular_types;
        stats.reference_types += observation.reference_types;
        stats.observations.push(observation);
        files.push(LoadedSerializedFile {
            path: entry.path,
            file,
        });
    }
    Ok(files)
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
