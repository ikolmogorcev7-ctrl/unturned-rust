//! Validated local PCM bank. Source audio stays in a separate, local binary file.
//! No decoder, engine, GPU, device or Steam access belongs to this contract.
//!
//! Wire format: NATPCM01, u32-LE JSON length, compact JSON, contiguous f32-LE.
//! Metadata describes byte offsets; no JSON floating-point PCM arrays are used.
mod selection;
use super::SourceFile;
use crate::{import_map::is_link, source_io::plain_directory};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fmt, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    marker::PhantomData,
    path::{Path, PathBuf},
};

pub const SCHEMA: u32 = 1;
pub const MAX_CLIPS: usize = 512;
pub const MAX_PCM_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_CLIP_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_METADATA_BYTES: usize = 2 * 1024 * 1024;
const MAX_DEFINITIONS: usize = 128;
const MAX_SURFACES: usize = 128;
const MAX_SLOTS: usize = 128;
const MAGIC: &[u8; 8] = b"NATPCM01";
const HEADER_BYTES: u64 = 12;
type Result<T> = std::result::Result<T, String>;

/// These version/rights statements are caller assertions, not ownership checks.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BankMetadata {
    pub schema: u32,
    pub sdk_revision: String,
    pub source_version: String,
    pub rights_status: String,
    #[serde(deserialize_with = "bounded::<_, _, 256>")]
    pub sources: Vec<SourceFile>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_CLIPS>")]
    pub clips: Vec<ClipRecord>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_DEFINITIONS>")]
    pub definitions: Vec<DefinitionRecord>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_SURFACES>")]
    pub surfaces: Vec<SurfaceRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipRecord {
    pub id: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    /// Byte offset from the start of the f32-LE payload, in metadata clip order.
    pub pcm_offset: u64,
    /// Hash of native interleaved f32-LE samples, preserving signed zero bits.
    pub pcm_sha256: String,
    /// Hash of the decoder's original PCM representation (e.g. PCM16-LE).
    pub source_pcm_sha256: String,
    pub encoded_sha256: String,
    pub source_object_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefinitionRecord {
    pub id: String,
    pub volume: f32,
    pub min_pitch: f32,
    pub max_pitch: f32,
    /// Original slot order, including authored null slots and repeated clips.
    #[serde(deserialize_with = "bounded::<_, _, MAX_SLOTS>")]
    pub clips: Vec<Option<u16>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingStatus {
    Absent,
    DeclaredNull,
    Resolved,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub status: BindingStatus,
    pub definition: Option<u16>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceRecord {
    pub guid: String,
    #[serde(deserialize_with = "bounded::<_, _, 16>")]
    pub unity_names: Vec<String>,
    pub walk: Binding,
    pub run: Binding,
    pub land: Binding,
}

/// Immutable after validation; deserialization cannot bypass new/load checks.
#[derive(Debug)]
pub struct AudioBank {
    metadata: BankMetadata,
    samples: Box<[f32]>,
}

impl AudioBank {
    pub fn new(mut metadata: BankMetadata, samples: Vec<f32>) -> Result<Self> {
        let expected = validate_metadata(&metadata)?;
        if samples.len().checked_mul(4) != Some(expected) {
            return Err("PCM payload length disagrees with clip metadata".into());
        }
        validate_samples(&metadata, &samples)?;
        // Check wire budget without first allocating an unbounded JSON buffer.
        metadata_json(&metadata)?;
        compact_metadata(&mut metadata);
        Ok(Self {
            metadata,
            samples: samples.into_boxed_slice(),
        })
    }

    pub fn metadata(&self) -> &BankMetadata {
        &self.metadata
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn into_parts(self) -> (BankMetadata, Box<[f32]>) {
        (self.metadata, self.samples)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let (metadata, samples) = Self::load_parts(path, None)?;
        Ok(Self { metadata, samples })
    }

    /// Validate the complete file, then retain only the clips reachable through
    /// aliases used by a fixed scene. A silent scene may have zero clips, so
    /// this playback-only view cannot be saved as a standalone bank.
    pub fn load_for_surfaces(
        path: &Path,
        uses: impl Fn(&str) -> bool,
    ) -> Result<(BankMetadata, Box<[f32]>)> {
        Self::load_parts(path, Some(&uses))
    }

    fn load_parts(
        path: &Path,
        uses: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<(BankMetadata, Box<[f32]>)> {
        let input = checked_file_path(path, true)?;
        let mut file = fs::File::open(&input).map_err(text_error)?;
        let before = file.metadata().map_err(text_error)?;
        if !before.is_file()
            || before.len() > HEADER_BYTES + MAX_METADATA_BYTES as u64 + MAX_PCM_BYTES as u64
        {
            return Err("Audio bank exceeds regular-file/total byte budget".into());
        }
        let mut header = [0; HEADER_BYTES as usize];
        file.read_exact(&mut header).map_err(text_error)?;
        if &header[..8] != MAGIC {
            return Err("Unknown audio bank magic/version".into());
        }
        let metadata_len =
            u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        if metadata_len == 0 || metadata_len > MAX_METADATA_BYTES {
            return Err("Audio metadata exceeds 2MiB or is empty".into());
        }
        if HEADER_BYTES + metadata_len as u64 > before.len() {
            return Err("Audio bank has truncated metadata".into());
        }
        let mut json = Vec::new();
        json.try_reserve_exact(metadata_len).map_err(text_error)?;
        json.resize(metadata_len, 0);
        file.read_exact(&mut json).map_err(text_error)?;
        let mut metadata: BankMetadata = serde_json::from_slice(&json).map_err(text_error)?;
        drop(json);
        let pcm_bytes = validate_metadata(&metadata)?;
        let payload_start = HEADER_BYTES + metadata_len as u64;
        if before.len() != payload_start + pcm_bytes as u64 {
            return Err("Audio bank is truncated or has trailing payload bytes".into());
        }
        // The first pass checks every payload hash and sample using stack
        // buffers, before reserving any f32 PCM array from external metadata.
        validate_stream(&metadata, &mut file)?;
        metadata_json(&metadata)?;
        let ranges = if let Some(uses) = uses {
            selection::select(&mut metadata, uses)?
        } else {
            std::iter::once(0..pcm_bytes as u64).collect()
        };
        let sample_count = ranges
            .iter()
            .map(|r| ((r.end - r.start) / 4) as usize)
            .sum();
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(sample_count)
            .map_err(text_error)?;
        let mut bytes = [0; 65536];
        for range in ranges {
            file.seek(SeekFrom::Start(payload_start + range.start))
                .map_err(text_error)?;
            let mut remaining = (range.end - range.start) as usize;
            while remaining != 0 {
                let count = remaining.min(bytes.len());
                file.read_exact(&mut bytes[..count]).map_err(text_error)?;
                samples.extend(
                    bytes[..count]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|sample| f32::from_le_bytes(*sample)),
                );
                remaining -= count;
            }
        }
        if uses.is_some() {
            file.seek(SeekFrom::Start(before.len()))
                .map_err(text_error)?;
        }
        let mut tail = [0; 1];
        if file.read(&mut tail).map_err(text_error)? != 0 {
            return Err("Audio bank grew while loading".into());
        }
        let after = file.metadata().map_err(text_error)?;
        if after.len() != before.len() || after.modified().ok() != before.modified().ok() {
            return Err("Audio bank changed while loading".into());
        }
        checked_file_path(&input, true)?;
        // Rechecking hashes also catches same-length modification between the
        // streaming preflight and the retained-payload read.
        validate_samples(&metadata, &samples)?;
        compact_metadata(&mut metadata);
        Ok((metadata, samples.into_boxed_slice()))
    }

    /// Atomic create-new publication. The selected parent must already exist.
    /// A bank contains local game content and should not be committed to Git.
    pub fn save_new(&self, path: &Path) -> Result<()> {
        let output = checked_file_path(path, false)?;
        let json = metadata_json(&self.metadata)?;
        let parent = output.parent().ok_or("Audio output needs a parent")?;
        let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(text_error)?;
        temp.write_all(MAGIC).map_err(text_error)?;
        let length = u32::try_from(json.len()).map_err(text_error)?;
        temp.write_all(&length.to_le_bytes()).map_err(text_error)?;
        temp.write_all(&json).map_err(text_error)?;
        let mut bytes = [0; 65536];
        for chunk in self.samples.chunks(bytes.len() / 4) {
            for (sample, target) in chunk.iter().zip(bytes.as_chunks_mut::<4>().0) {
                target.copy_from_slice(&sample.to_le_bytes());
            }
            temp.write_all(&bytes[..chunk.len() * 4])
                .map_err(text_error)?;
        }
        temp.flush().map_err(text_error)?;
        temp.as_file().sync_all().map_err(text_error)?;
        // Revalidate the parent and filename after writing; persist_noclobber
        // additionally refuses an output created by another writer meanwhile.
        checked_file_path(&output, false)?;
        temp.persist_noclobber(output).map_err(text_error)?;
        Ok(())
    }
}

/// Exact native wire hash, convenient for offline importers without I/O.
pub fn pcm_sha256(samples: &[f32]) -> String {
    let mut hash = Sha256::new();
    let mut bytes = [0; 65536];
    for chunk in samples.chunks(bytes.len() / 4) {
        for (sample, target) in chunk.iter().zip(bytes.as_chunks_mut::<4>().0) {
            target.copy_from_slice(&sample.to_le_bytes());
        }
        hash.update(&bytes[..chunk.len() * 4]);
    }
    format!("{:x}", hash.finalize())
}

fn validate_metadata(meta: &BankMetadata) -> Result<usize> {
    if meta.schema != SCHEMA {
        return Err("Unsupported audio bank schema".into());
    }
    text(&meta.sdk_revision, 256)?;
    text(&meta.source_version, 256)?;
    text(&meta.rights_status, 256)?;
    if meta.sources.len() > 256
        || meta.clips.is_empty()
        || meta.clips.len() > MAX_CLIPS
        || meta.definitions.len() > MAX_DEFINITIONS
        || meta.surfaces.len() > MAX_SURFACES
    {
        return Err("Audio bank collection count exceeds its budget or has no clips".into());
    }
    let mut paths = BTreeSet::new();
    for source in &meta.sources {
        relative_source(&source.path)?;
        hex(&source.sha256, 64)?;
        if !paths.insert(source.path.to_ascii_lowercase()) {
            return Err("Duplicate source path in audio bank".into());
        }
    }
    let mut ids = BTreeSet::new();
    let mut offset = 0u64;
    for clip in &meta.clips {
        ascii_id(&clip.id)?;
        if !ids.insert(clip.id.to_ascii_lowercase()) {
            return Err("Duplicate audio clip identity".into());
        }
        for hash in [
            &clip.pcm_sha256,
            &clip.source_pcm_sha256,
            &clip.encoded_sha256,
            &clip.source_object_sha256,
        ] {
            hex(hash, 64)?;
        }
        if !(8000..=192000).contains(&clip.sample_rate)
            || !(1..=2).contains(&clip.channels)
            || clip.frames == 0
            || clip.frames > u64::from(clip.sample_rate) * 10
        {
            return Err("Audio clip rate/channels/duration is outside PCM scope".into());
        }
        if clip.pcm_offset != offset {
            return Err("PCM clip offsets must be contiguous, ordered and nonoverlapping".into());
        }
        let bytes = clip_bytes(clip)?;
        if bytes > MAX_CLIP_BYTES {
            return Err("PCM clip exceeds 16MiB".into());
        }
        offset = offset
            .checked_add(bytes as u64)
            .ok_or("PCM offset overflow")?;
        if offset > MAX_PCM_BYTES as u64 {
            return Err("PCM bank exceeds 32MiB".into());
        }
    }
    ids.clear();
    for definition in &meta.definitions {
        ascii_id(&definition.id)?;
        if !ids.insert(definition.id.to_ascii_lowercase()) {
            return Err("Duplicate audio definition identity".into());
        }
        if !definition.volume.is_finite()
            || !(0.0..=16.0).contains(&definition.volume)
            || !definition.min_pitch.is_finite()
            || !definition.max_pitch.is_finite()
            || !(0.25..=4.0).contains(&definition.min_pitch)
            || !(definition.min_pitch..=4.0).contains(&definition.max_pitch)
            || definition.clips.len() > MAX_SLOTS
        {
            return Err("Audio definition gain/pitch/slot count is unsupported".into());
        }
        if definition
            .clips
            .iter()
            .flatten()
            .any(|clip| usize::from(*clip) >= meta.clips.len())
        {
            return Err("Audio definition has a dangling clip index".into());
        }
    }
    let mut aliases = BTreeSet::new();
    let mut guids = BTreeSet::new();
    for surface in &meta.surfaces {
        hex(&surface.guid, 32)?;
        if surface.guid.bytes().all(|b| b == b'0') || !guids.insert(&surface.guid) {
            return Err("Audio surface GUID is null or duplicated".into());
        }
        if surface.unity_names.len() > 16 {
            return Err("Audio surface exceeds 16 aliases".into());
        }
        for name in &surface.unity_names {
            text(name, 256)?;
            if !name.is_ascii() || !aliases.insert(name.to_ascii_lowercase()) {
                return Err(
                    "Audio surface aliases must be unique ASCII names ignoring case".into(),
                );
            }
        }
        for binding in [&surface.walk, &surface.run, &surface.land] {
            match (binding.status, binding.definition) {
                (BindingStatus::Resolved, Some(index))
                    if usize::from(index) < meta.definitions.len() => {}
                (BindingStatus::Absent | BindingStatus::DeclaredNull, None) => {}
                _ => return Err("Audio surface binding state/index is inconsistent".into()),
            }
        }
    }
    usize::try_from(offset).map_err(text_error)
}

fn validate_samples(meta: &BankMetadata, samples: &[f32]) -> Result<()> {
    for clip in &meta.clips {
        let start = usize::try_from(clip.pcm_offset / 4).map_err(text_error)?;
        let end = start
            .checked_add(clip_bytes(clip)? / 4)
            .ok_or("PCM range overflow")?;
        let pcm = samples
            .get(start..end)
            .ok_or("PCM range is outside payload")?;
        if pcm
            .iter()
            .any(|sample| !sample.is_finite() || sample.abs() > 16.0)
        {
            return Err("PCM samples must be finite and in -16..16".into());
        }
        if pcm_sha256(pcm) != clip.pcm_sha256 {
            return Err(format!("PCM hash mismatch: {}", clip.id));
        }
    }
    Ok(())
}

fn validate_stream(meta: &BankMetadata, reader: &mut impl Read) -> Result<()> {
    let mut bytes = [0; 65536];
    for clip in &meta.clips {
        let mut remaining = clip_bytes(clip)?;
        let mut hash = Sha256::new();
        while remaining != 0 {
            let count = remaining.min(bytes.len());
            reader.read_exact(&mut bytes[..count]).map_err(text_error)?;
            for sample in bytes[..count].as_chunks::<4>().0 {
                let value = f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]);
                if !value.is_finite() || value.abs() > 16.0 {
                    return Err("PCM samples must be finite and in -16..16".into());
                }
            }
            hash.update(&bytes[..count]);
            remaining -= count;
        }
        if format!("{:x}", hash.finalize()) != clip.pcm_sha256 {
            return Err(format!("PCM hash mismatch: {}", clip.id));
        }
    }
    Ok(())
}

fn clip_bytes(clip: &ClipRecord) -> Result<usize> {
    clip.frames
        .checked_mul(u64::from(clip.channels))
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| "PCM clip byte count overflow".into())
}

fn text(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return Err("Audio metadata string is blank, oversized or contains controls".into());
    }
    Ok(())
}

fn ascii_id(value: &str) -> Result<()> {
    text(value, 1024)?;
    if !value.is_ascii() {
        return Err("Audio identity requires an explicit ASCII identifier".into());
    }
    Ok(())
}

fn hex(value: &str, length: usize) -> Result<()> {
    if value.len() != length
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Audio metadata hash/GUID must be canonical lowercase hex".into());
    }
    Ok(())
}

fn relative_source(value: &str) -> Result<()> {
    text(value, 1024)?;
    if value.contains([':', '\\'])
        || value
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']))
    {
        return Err("Audio provenance requires a safe relative source path".into());
    }
    Ok(())
}

fn checked_file_path(path: &Path, existing: bool) -> Result<PathBuf> {
    // Windows absolute-path normalization can remove trailing dots/spaces.
    // Reject the caller spelling before normalization can hide the ambiguity.
    for component in path.components() {
        if let std::path::Component::Normal(name) = component {
            let name = name.to_str().ok_or("Audio path must be UTF8")?;
            if name.ends_with(['.', ' ']) || name.contains(':') {
                return Err("Audio path contains an ambiguous component".into());
            }
        }
    }
    let absolute = std::path::absolute(path).map_err(text_error)?;
    let parent = plain_directory(absolute.parent().ok_or("Audio path needs a parent")?)?;
    let name = absolute.file_name().ok_or("Audio path needs a filename")?;
    let value = name.to_str().ok_or("Audio filename must be UTF8")?;
    text(value, 256)?;
    if value.contains([':', '/', '\\']) || value.ends_with(['.', ' ']) {
        return Err("Audio filename has an ambiguous path/stream suffix".into());
    }
    let path = parent.join(name);
    match fs::symlink_metadata(&path) {
        Ok(meta) if existing && meta.is_file() && !is_link(&meta) => Ok(path),
        Ok(_) => Err("Audio path is linked, nonregular or already exists".into()),
        Err(e) if !existing && e.kind() == io::ErrorKind::NotFound => Ok(path),
        Err(e) => Err(e.to_string()),
    }
}

fn metadata_json(metadata: &BankMetadata) -> Result<Vec<u8>> {
    struct BoundedJson(Vec<u8>);
    impl Write for BoundedJson {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > MAX_METADATA_BYTES.saturating_sub(self.0.len()) {
                return Err(io::Error::other("Audio metadata exceeds 2MiB"));
            }
            if self.0.len() + bytes.len() > self.0.capacity() {
                let extra = self
                    .0
                    .capacity()
                    .max(4096)
                    .min(MAX_METADATA_BYTES - self.0.len())
                    .max(bytes.len());
                self.0.try_reserve_exact(extra).map_err(io::Error::other)?;
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut output = BoundedJson(Vec::new());
    serde_json::to_writer(&mut output, metadata).map_err(text_error)?;
    Ok(output.0)
}

fn bounded<'de, D, T, const LIMIT: usize>(deserializer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Collection<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Collection<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "at most {LIMIT} audio records")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            if seq.size_hint().is_some_and(|size| size > LIMIT) {
                return Err(A::Error::custom("Audio collection exceeds count limit"));
            }
            let mut values = Vec::new();
            while values.len() < LIMIT {
                let Some(value) = seq.next_element()? else {
                    return Ok(values);
                };
                if values.len() == values.capacity() {
                    let extra = values.capacity().max(4).min(LIMIT - values.len());
                    values.try_reserve_exact(extra).map_err(A::Error::custom)?;
                }
                values.push(value);
            }
            if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(A::Error::custom("Audio collection exceeds count limit"));
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Collection::<T, LIMIT>(PhantomData))
}

fn compact_metadata(metadata: &mut BankMetadata) {
    metadata.sdk_revision.shrink_to_fit();
    metadata.source_version.shrink_to_fit();
    metadata.rights_status.shrink_to_fit();
    metadata.sources.shrink_to_fit();
    metadata.clips.shrink_to_fit();
    metadata.definitions.shrink_to_fit();
    metadata.surfaces.shrink_to_fit();
    for source in &mut metadata.sources {
        source.path.shrink_to_fit();
        source.sha256.shrink_to_fit();
    }
    for clip in &mut metadata.clips {
        for text in [
            &mut clip.id,
            &mut clip.pcm_sha256,
            &mut clip.source_pcm_sha256,
            &mut clip.encoded_sha256,
            &mut clip.source_object_sha256,
        ] {
            text.shrink_to_fit();
        }
    }
    for definition in &mut metadata.definitions {
        definition.id.shrink_to_fit();
        definition.clips.shrink_to_fit();
    }
    for surface in &mut metadata.surfaces {
        surface.guid.shrink_to_fit();
        surface.unity_names.shrink_to_fit();
        for name in &mut surface.unity_names {
            name.shrink_to_fit();
        }
    }
}

fn text_error(error: impl fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (BankMetadata, Vec<f32>) {
        let samples = vec![-1.0, -0.0, 0.25, 1.0];
        let null = Binding {
            status: BindingStatus::DeclaredNull,
            definition: None,
        };
        (
            BankMetadata {
                schema: SCHEMA,
                sdk_revision: "synthetic-sdk-v1".into(),
                source_version: "synthetic".into(),
                rights_status: "synthetic".into(),
                sources: vec![SourceFile {
                    path: "Bundles/test.bundle".into(),
                    sha256: "1".repeat(64),
                    bytes: 42,
                }],
                clips: vec![ClipRecord {
                    id: "CAB-test:-42".into(),
                    sample_rate: 48000,
                    channels: 2,
                    frames: 2,
                    pcm_offset: 0,
                    pcm_sha256: pcm_sha256(&samples),
                    source_pcm_sha256: "2".repeat(64),
                    encoded_sha256: "3".repeat(64),
                    source_object_sha256: "4".repeat(64),
                }],
                definitions: vec![DefinitionRecord {
                    id: "source/steps".into(),
                    volume: 1.0,
                    min_pitch: 0.95,
                    max_pitch: 1.05,
                    clips: vec![Some(0), None, Some(0)],
                }],
                surfaces: vec![SurfaceRecord {
                    guid: "1".repeat(32),
                    unity_names: vec!["Tile".into()],
                    walk: Binding {
                        status: BindingStatus::Resolved,
                        definition: Some(0),
                    },
                    run: null,
                    land: Binding {
                        status: BindingStatus::Absent,
                        definition: None,
                    },
                }],
            },
            samples,
        )
    }

    #[test]
    fn selected_audio_retains_aliases_repeats_and_nulls_but_rejects_bad_unused_pcm() {
        let (mut meta, mut samples) = fixture();
        for i in 1..5 {
            let mut c = meta.clips[0].clone();
            c.id = format!("clip{i}");
            let part = [i as f32, -0., 0., 1.];
            c.pcm_sha256 = pcm_sha256(&part);
            c.pcm_offset = samples.len() as u64 * 4;
            meta.clips.push(c);
            samples.extend(part);
        }
        meta.definitions[0].clips = vec![Some(4), None, Some(1), Some(2), Some(4)];
        meta.surfaces[0].unity_names.push("Floor".into());
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("bank.bin");
        AudioBank::new(meta, samples)
            .unwrap()
            .save_new(&path)
            .unwrap();
        let (meta, pcm) = AudioBank::load_for_surfaces(&path, |s| s == "Floor").unwrap();
        assert_eq!(
            meta.definitions[0].clips,
            [Some(2), None, Some(0), Some(1), Some(2)]
        );
        assert_eq!(meta.clips[2].pcm_offset, 32);
        assert_eq!(pcm.len(), 12);
        assert_eq!([pcm[0], pcm[4], pcm[8]], [1., 2., 4.]);
        assert_eq!(pcm[1].to_bits(), (-0f32).to_bits());
        let (empty, pcm) = AudioBank::load_for_surfaces(&path, |_| false).unwrap();
        assert!(empty.clips.is_empty() && empty.surfaces.is_empty() && pcm.is_empty());
        let mut bytes = fs::read(&path).unwrap();
        let first = bytes.len() - 80;
        bytes[first] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(
            AudioBank::load_for_surfaces(&path, |s| s == "Floor")
                .unwrap_err()
                .contains("hash")
        );
    }

    #[test]
    fn roundtrip_is_deterministic_preserves_bits_and_all_null_states() {
        let (metadata, mut samples) = fixture();
        samples.reserve(10000);
        let bank = AudioBank::new(metadata, samples).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.native-audio");
        let second = directory.path().join("second.native-audio");
        bank.save_new(&first).unwrap();
        let reloaded = AudioBank::load(&first).unwrap();
        assert_eq!(reloaded.samples()[1].to_bits(), (-0.0_f32).to_bits());
        assert_eq!(
            reloaded.metadata().definitions[0].clips,
            [Some(0), None, Some(0)]
        );
        assert_eq!(
            reloaded.metadata().surfaces[0].run.status,
            BindingStatus::DeclaredNull
        );
        assert_eq!(
            reloaded.metadata().surfaces[0].land.status,
            BindingStatus::Absent
        );
        reloaded.save_new(&second).unwrap();
        assert_eq!(fs::read(first).unwrap(), fs::read(second).unwrap());
        assert_eq!(reloaded.into_parts().1.len(), 4);
    }

    #[test]
    fn refuses_overlap_gaps_payload_mismatch_and_checked_frame_budgets() {
        let (meta, samples) = fixture();
        for offset in [1, 4, u64::MAX] {
            let mut changed = meta.clone();
            changed.clips[0].pcm_offset = offset;
            assert!(AudioBank::new(changed, samples.clone()).is_err());
        }
        for frames in [0, 480001, u64::MAX] {
            let mut changed = meta.clone();
            changed.clips[0].frames = frames;
            assert!(AudioBank::new(changed, samples.clone()).is_err());
        }
        let mut extra = samples.clone();
        extra.push(0.0);
        assert!(AudioBank::new(meta.clone(), extra).is_err());
        let mut changed = meta;
        changed.clips.push(changed.clips[0].clone());
        assert!(AudioBank::new(changed, samples).is_err());
    }

    #[test]
    fn rejects_hash_corruption_and_nonfinite_or_excessive_samples() {
        let (meta, samples) = fixture();
        let mut wrong = samples.clone();
        wrong[0] = 0.5;
        assert!(
            AudioBank::new(meta.clone(), wrong)
                .unwrap_err()
                .contains("hash")
        );
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 16.01, -16.01] {
            let mut wrong = samples.clone();
            wrong[0] = value;
            assert!(
                AudioBank::new(meta.clone(), wrong)
                    .unwrap_err()
                    .contains("finite")
            );
        }
    }

    #[test]
    fn rejects_duplicate_aliases_ids_and_inconsistent_or_dangling_links() {
        let (meta, samples) = fixture();
        let mut duplicate = meta.clone();
        duplicate.surfaces[0].unity_names.push("tile".into());
        assert!(AudioBank::new(duplicate, samples.clone()).is_err());
        let mut duplicate = meta.clone();
        duplicate.definitions.push(duplicate.definitions[0].clone());
        assert!(AudioBank::new(duplicate, samples.clone()).is_err());
        let mut dangling = meta.clone();
        dangling.definitions[0].clips.push(Some(1));
        assert!(AudioBank::new(dangling, samples.clone()).is_err());
        for binding in [
            Binding {
                status: BindingStatus::Resolved,
                definition: None,
            },
            Binding {
                status: BindingStatus::Resolved,
                definition: Some(1),
            },
            Binding {
                status: BindingStatus::Absent,
                definition: Some(0),
            },
        ] {
            let mut wrong = meta.clone();
            wrong.surfaces[0].walk = binding;
            assert!(AudioBank::new(wrong, samples.clone()).is_err());
        }
    }

    #[test]
    fn rejects_bad_provenance_schema_strings_gains_and_pitch() {
        let (meta, samples) = fixture();
        let mut changed = meta.clone();
        changed.schema += 1;
        assert!(AudioBank::new(changed, samples.clone()).is_err());
        for path in [
            "../escape",
            "a/../b",
            "C:/audio",
            "/absolute",
            "a\\b",
            "a./x",
        ] {
            let mut changed = meta.clone();
            changed.sources[0].path = path.into();
            assert!(AudioBank::new(changed, samples.clone()).is_err());
        }
        let mut changed = meta.clone();
        changed.clips[0].pcm_sha256 = "F".repeat(64);
        assert!(AudioBank::new(changed, samples.clone()).is_err());
        for pitch in [0.0, f32::NAN, 4.01] {
            let mut changed = meta.clone();
            changed.definitions[0].min_pitch = pitch;
            assert!(AudioBank::new(changed, samples.clone()).is_err());
        }
        let mut changed = meta.clone();
        changed.definitions[0].volume = 16.01;
        assert!(AudioBank::new(changed, samples).is_err());
    }

    #[test]
    fn maximum_clip_count_works_without_truncation_and_aggregate_pcm_is_bounded() {
        let (mut meta, _) = fixture();
        let sample = [0.0];
        let mut clip = meta.clips[0].clone();
        clip.channels = 1;
        clip.frames = 1;
        clip.pcm_sha256 = pcm_sha256(&sample);
        meta.clips = (0..MAX_CLIPS)
            .map(|i| {
                let mut c = clip.clone();
                c.id = format!("clip-{i}");
                c.pcm_offset = i as u64 * 4;
                c
            })
            .collect();
        assert!(AudioBank::new(meta.clone(), vec![0.0; MAX_CLIPS]).is_ok());
        let mut overflow = clip.clone();
        overflow.id = "overflow".into();
        overflow.pcm_offset = MAX_CLIPS as u64 * 4;
        meta.clips.push(overflow);
        assert!(AudioBank::new(meta, vec![0.0; MAX_CLIPS + 1]).is_err());
        let (mut meta, _) = fixture();
        meta.clips = (0..5)
            .map(|i| {
                let mut c = clip.clone();
                c.id = format!("large-{i}");
                c.sample_rate = 192000;
                c.frames = 1920000;
                c.pcm_offset = i * 7680000;
                c
            })
            .collect();
        assert!(validate_metadata(&meta).unwrap_err().contains("32MiB"));
    }

    #[test]
    fn loader_refuses_unknown_magic_truncation_trailing_and_payload_corruption() {
        let (meta, samples) = fixture();
        let bank = AudioBank::new(meta, samples).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bank");
        bank.save_new(&path).unwrap();
        let bytes = fs::read(&path).unwrap();
        for length in [0, 7, 11, bytes.len() - 1] {
            fs::write(&path, &bytes[..length]).unwrap();
            assert!(AudioBank::load(&path).is_err());
        }
        let mut bad = bytes.clone();
        bad[0] ^= 1;
        fs::write(&path, bad).unwrap();
        assert!(AudioBank::load(&path).is_err());
        let mut bad = bytes.clone();
        bad.extend([0; 4]);
        fs::write(&path, bad).unwrap();
        assert!(AudioBank::load(&path).is_err());
        let mut bad = bytes.clone();
        let last = bad.len() - 1;
        bad[last] ^= 1;
        fs::write(&path, bad).unwrap();
        assert!(AudioBank::load(&path).unwrap_err().contains("hash"));
        let mut bad = bytes;
        let end = bad.len();
        bad[end - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
        fs::write(&path, bad).unwrap();
        assert!(AudioBank::load(&path).unwrap_err().contains("finite"));
    }

    #[test]
    fn loader_checks_metadata_budget_unknown_fields_and_integer_precision() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bank");
        let mut bad = MAGIC.to_vec();
        bad.extend(((MAX_METADATA_BYTES + 1) as u32).to_le_bytes());
        fs::write(&path, bad).unwrap();
        assert!(AudioBank::load(&path).is_err());
        let (meta, _) = fixture();
        let mut json = serde_json::to_value(meta).unwrap();
        json["unexpected"] = true.into();
        assert!(serde_json::from_value::<BankMetadata>(json).is_err());
        let (meta, _) = fixture();
        let json = serde_json::to_string(&meta)
            .unwrap()
            .replace("\"frames\":2", "\"frames\":2.5");
        assert!(serde_json::from_str::<BankMetadata>(&json).is_err());
        let json = serde_json::to_string(&meta)
            .unwrap()
            .replace("\"pcm_offset\":0", "\"pcm_offset\":18446744073709551616");
        assert!(serde_json::from_str::<BankMetadata>(&json).is_err());
        let mut json = serde_json::to_value(meta).unwrap();
        json["definitions"][0]["clips"] = serde_json::json!(vec![Some(0); MAX_SLOTS + 1]);
        assert!(serde_json::from_value::<BankMetadata>(json).is_err());
    }

    #[test]
    fn publication_is_create_new_and_does_not_leave_partial_files() {
        let (meta, samples) = fixture();
        let bank = AudioBank::new(meta, samples).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bank");
        bank.save_new(&path).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(bank.save_new(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(
            bank.save_new(&directory.path().join("missing/bank"))
                .is_err()
        );
        assert!(bank.save_new(&directory.path().join("ambiguous.")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn loader_and_writer_refuse_symlink_files_and_ancestors() {
        use std::os::unix::fs::symlink;
        let (meta, samples) = fixture();
        let bank = AudioBank::new(meta, samples).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let actual = directory.path().join("actual");
        fs::create_dir(&actual).unwrap();
        let path = actual.join("bank");
        bank.save_new(&path).unwrap();
        symlink(&actual, directory.path().join("linked")).unwrap();
        assert!(AudioBank::load(&directory.path().join("linked/bank")).is_err());
        assert!(bank.save_new(&directory.path().join("linked/new")).is_err());
        symlink(&path, directory.path().join("file-link")).unwrap();
        assert!(AudioBank::load(&directory.path().join("file-link")).is_err());
    }
}
