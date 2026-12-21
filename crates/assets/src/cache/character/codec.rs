//! Canonical fixed-width wire codec. Allocation follows checked wire counts.

use super::{
    CacheInput, DeclaredProvenance, MAX_FILE_BYTES, MAX_INDICES, MAX_NODES, MAX_NUMERIC_BYTES,
    MAX_OWNED_BYTES, MAX_PALETTE, MAX_SKINS, MAX_SOURCES, MAX_STRING, MAX_STRING_BYTES,
    MAX_SUBMESHES, MAX_TOTAL_INDICES, MAX_TOTAL_VERTICES, MAX_VERTICES, ManifestInput, NodeInput,
    PositionOnlyCharacterCache, Result, SkinInput, SubmeshInput,
};
use crate::rig_source::ObjectIdentity;
use sha2::{Digest, Sha256};
use std::{io::Write, mem::size_of};

const MAGIC: &[u8; 8] = b"UPOSCHR1";
const VERSION: u32 = 1;
const HEADER_BYTES: usize = 48;
const DOMAIN: &[u8] = b"unturned.position-only-character-cache/v1\0";

/// Verify the entire envelope and content key before allocating owned payloads.
pub fn from_bytes(
    bytes: &[u8],
    expected_generation: Option<[u8; 32]>,
) -> Result<PositionOnlyCharacterCache> {
    #[cfg(test)]
    RESERVATIONS.with(|stats| stats.set([0; COLLECTION_COUNT]));

    if bytes.len() > MAX_FILE_BYTES || bytes.len() < HEADER_BYTES {
        return Err("Character cache file length outside bounds".into());
    }
    let mut header = Reader::new(bytes);
    if header.take(8)? != MAGIC || header.u32()? != VERSION {
        return Err("Unknown character cache magic or version".into());
    }
    let payload_bytes = header.u32()? as usize;
    if payload_bytes.checked_add(HEADER_BYTES) != Some(bytes.len()) {
        return Err("Character cache payload length mismatch".into());
    }
    let generation = header.array::<32>()?;
    if expected_generation.is_some_and(|expected| expected != generation) {
        return Err("Character cache expected generation mismatch".into());
    }
    let payload = &bytes[HEADER_BYTES..];
    let mut hasher = new_hasher();
    hasher.update(payload);
    let actual: [u8; 32] = hasher.finalize().into();
    if actual != generation {
        return Err("Character cache checksum mismatch".into());
    }

    let mut reader = Reader::new(payload);
    if reader.array::<4>()? != [1; 4] {
        return Err("Unknown character cache source-space tags".into());
    }
    let provenance = DeclaredProvenance {
        rig_content: reader.array()?,
        graph: reader.array()?,
        geometry: reader.array()?,
    };

    // Minimum encoded item sizes include string framing and a nonempty name.
    let mut sources = reader.vector(1, MAX_SOURCES, 45, 0, Collection::Sources)?;
    for _ in 0..sources.capacity_count {
        sources.values.push(ManifestInput {
            path: reader.string()?,
            bytes: reader.u64()?,
            sha256: reader.array()?,
        });
    }
    let mut nodes = reader.vector(1, MAX_NODES, 158, 44, Collection::Nodes)?;
    for _ in 0..nodes.capacity_count {
        let transform = reader.identity()?;
        let owner = reader.identity()?;
        let parent = reader.u32()?;
        nodes.values.push(NodeInput {
            transform,
            owner,
            parent: (parent != u32::MAX).then_some(parent),
            translation_bits: reader.words()?,
            rotation_bits: reader.words()?,
            scale_bits: reader.words()?,
        });
    }
    // A smallest valid skin has two one-byte names, one palette/bind, three
    // vertices, N2 influences, one triangle and one submesh: 355 wire bytes.
    let mut skins = reader.vector(1, MAX_SKINS, 355, 0, Collection::Skins)?;
    for _ in 0..skins.capacity_count {
        skins.values.push(reader.skin()?);
    }
    if reader.remaining() != 0 {
        return Err("Character cache has trailing payload bytes".into());
    }
    // Move the one owned graph into admission; no decoded arrays are cloned.
    let cache = PositionOnlyCharacterCache::try_new(CacheInput {
        provenance,
        sources: sources.values,
        nodes: nodes.values,
        skins: skins.values,
    })?;
    if cache.generation() != &generation {
        return Err("Character cache is not canonically encoded".into());
    }
    Ok(cache)
}

/// Emit into a caller-owned stream. Errors leave that stream partially written.
pub fn write_to(cache: &PositionOnlyCharacterCache, writer: impl Write) -> Result<()> {
    let mut counter = BoundedWriter::new(std::io::sink(), MAX_FILE_BYTES - HEADER_BYTES);
    encode_payload(cache.data(), &mut counter)?;
    let payload_bytes =
        u32::try_from(counter.bytes).map_err(|_| "Character cache payload length overflow")?;
    let mut output = BoundedWriter::new(writer, MAX_FILE_BYTES);
    output.send(MAGIC)?;
    output.u32(VERSION)?;
    output.u32(payload_bytes)?;
    output.send(cache.generation())?;
    encode_payload(cache.data(), &mut output)
}

pub(super) fn payload_hash(input: &CacheInput) -> Result<[u8; 32]> {
    let mut output = BoundedWriter::new(HashSink(new_hasher()), MAX_FILE_BYTES - HEADER_BYTES);
    encode_payload(input, &mut output)?;
    Ok(output.inner.0.finalize().into())
}

fn new_hasher() -> Sha256 {
    let mut hasher = Sha256::new();
    hasher.update(DOMAIN);
    hasher.update(VERSION.to_le_bytes());
    hasher
}

/// The same serializer feeds the counting sink, hashing sink and caller writer.
fn encode_payload(input: &CacheInput, output: &mut BoundedWriter<impl Write>) -> Result<()> {
    output.send(&[1; 4])?;
    output.send(&input.provenance.rig_content)?;
    output.send(&input.provenance.graph)?;
    output.send(&input.provenance.geometry)?;
    output.count(input.sources.len())?;
    for source in &input.sources {
        output.string(&source.path)?;
        output.send(&source.bytes.to_le_bytes())?;
        output.send(&source.sha256)?;
    }
    output.count(input.nodes.len())?;
    for node in &input.nodes {
        output.identity(&node.transform)?;
        output.identity(&node.owner)?;
        output.u32(node.parent.unwrap_or(u32::MAX))?;
        output.words(&node.translation_bits)?;
        output.words(&node.rotation_bits)?;
        output.words(&node.scale_bits)?;
    }
    output.count(input.skins.len())?;
    for skin in &input.skins {
        output.identity(&skin.renderer)?;
        output.identity(&skin.mesh)?;
        output.u32(skin.renderer_node)?;
        output.u32(skin.root_bone_node)?;
        output.word_vector(&skin.palette_nodes)?;
        output.count(skin.bind_rows_bits.len())?;
        for row in &skin.bind_rows_bits {
            output.words(row)?;
        }
        output.count(skin.positions_bits.len())?;
        for position in &skin.positions_bits {
            output.words(position)?;
        }
        output.send(&[skin.influence_dimension])?;
        output.word_vector(&skin.weight_bits)?;
        output.word_vector(&skin.palette_slots)?;
        output.u32(skin.source_index_count)?;
        output.word_vector(&skin.triangle_indices)?;
        output.count(skin.submeshes.len())?;
        for submesh in &skin.submeshes {
            output.u32(submesh.ordinal)?;
            output.u32(submesh.output_start)?;
            output.u32(submesh.output_count)?;
            output.u32(submesh.first_byte)?;
            output.u32(submesh.index_count)?;
            output.send(&submesh.topology.to_le_bytes())?;
            output.u32(submesh.base_vertex)?;
            output.u32(submesh.first_vertex)?;
            output.u32(submesh.vertex_count)?;
        }
    }
    Ok(())
}

struct HashSink(Sha256);

impl Write for HashSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct BoundedWriter<W> {
    inner: W,
    bytes: usize,
    limit: usize,
}

impl<W: Write> BoundedWriter<W> {
    fn new(inner: W, limit: usize) -> Self {
        Self {
            inner,
            bytes: 0,
            limit,
        }
    }

    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        let end = self
            .bytes
            .checked_add(bytes.len())
            .filter(|&end| end <= self.limit)
            .ok_or("Character cache encoded byte budget exceeded")?;
        // write_all handles actual short writes, Interrupted and WriteZero.
        self.inner
            .write_all(bytes)
            .map_err(|error| format!("Character cache write failed: {error}"))?;
        self.bytes = end;
        Ok(())
    }

    fn u32(&mut self, value: u32) -> Result<()> {
        self.send(&value.to_le_bytes())
    }

    fn count(&mut self, count: usize) -> Result<()> {
        self.u32(u32::try_from(count).map_err(|_| "Character cache count overflow")?)
    }

    fn words(&mut self, words: &[u32]) -> Result<()> {
        for &word in words {
            self.u32(word)?;
        }
        Ok(())
    }

    fn word_vector(&mut self, words: &[u32]) -> Result<()> {
        self.count(words.len())?;
        self.words(words)
    }

    fn string(&mut self, text: &str) -> Result<()> {
        self.count(text.len())?;
        self.send(text.as_bytes())
    }

    fn identity(&mut self, identity: &ObjectIdentity) -> Result<()> {
        self.string(&identity.serialized_file)?;
        self.send(&identity.path_id.to_le_bytes())?;
        self.send(&identity.class_id.to_le_bytes())?;
        self.send(&identity.object_bytes.to_le_bytes())?;
        self.send(&identity.object_sha256)
    }
}

#[derive(Clone, Copy)]
#[repr(usize)]
enum Collection {
    Sources,
    Nodes,
    Skins,
    Strings,
    Palette,
    Binds,
    Positions,
    Weights,
    Slots,
    Indices,
    Submeshes,
}

#[cfg(test)]
const COLLECTION_COUNT: usize = 11;

#[cfg(test)]
std::thread_local! {
    // Reservation events, rather than allocator-wide activity, are deterministic
    // per parsing thread and do not include test harness or error allocations.
    static RESERVATIONS: std::cell::Cell<[usize; COLLECTION_COUNT]> = const {
        std::cell::Cell::new([0; COLLECTION_COUNT])
    };
}

#[derive(Default)]
struct Ledger {
    numeric: usize,
    owned: usize,
    strings: usize,
    vertices: usize,
    indices: usize,
}

fn charge(total: &mut usize, bytes: usize, maximum: usize, error: &'static str) -> Result<()> {
    *total = total
        .checked_add(bytes)
        .filter(|&next| next <= maximum)
        .ok_or(error)?;
    Ok(())
}

fn product(count: usize, width: usize) -> Result<usize> {
    count
        .checked_mul(width)
        .ok_or_else(|| "Character cache count product overflow".into())
}

impl Ledger {
    fn vector<T>(
        &mut self,
        count: usize,
        numeric_width: usize,
        kind: Collection,
    ) -> Result<Vec<T>> {
        match kind {
            Collection::Positions => charge(
                &mut self.vertices,
                count,
                MAX_TOTAL_VERTICES,
                "Character cache aggregate vertex count exceeded",
            )?,
            Collection::Indices => charge(
                &mut self.indices,
                count,
                MAX_TOTAL_INDICES,
                "Character cache aggregate index count exceeded",
            )?,
            _ => {}
        }
        charge(
            &mut self.numeric,
            product(count, numeric_width)?,
            MAX_NUMERIC_BYTES,
            "Character cache numeric budget exceeded",
        )?;
        let requested = product(count, size_of::<T>())?;
        charge(
            &mut self.owned,
            requested,
            MAX_OWNED_BYTES,
            "Character cache retained capacity budget exceeded",
        )?;
        let mut values = Vec::new();
        record_reservation(kind);
        values
            .try_reserve_exact(count)
            .map_err(|_| "Character cache vector allocation failed")?;
        let actual = product(values.capacity(), size_of::<T>())?;
        let extra = actual
            .checked_sub(requested)
            .ok_or("Character cache vector reservation below requested count")?;
        charge(
            &mut self.owned,
            extra,
            MAX_OWNED_BYTES,
            "Character cache retained capacity budget exceeded",
        )?;
        Ok(values)
    }

    fn string(&mut self, text: &str) -> Result<String> {
        charge(
            &mut self.strings,
            text.len(),
            MAX_STRING_BYTES,
            "Character cache string capacity budget exceeded",
        )?;
        charge(
            &mut self.owned,
            text.len(),
            MAX_OWNED_BYTES,
            "Character cache retained capacity budget exceeded",
        )?;
        let mut value = String::new();
        record_reservation(Collection::Strings);
        value
            .try_reserve_exact(text.len())
            .map_err(|_| "Character cache string allocation failed")?;
        let extra = value
            .capacity()
            .checked_sub(text.len())
            .ok_or("Character cache string reservation below requested count")?;
        charge(
            &mut self.strings,
            extra,
            MAX_STRING_BYTES,
            "Character cache string capacity budget exceeded",
        )?;
        charge(
            &mut self.owned,
            extra,
            MAX_OWNED_BYTES,
            "Character cache retained capacity budget exceeded",
        )?;
        value.push_str(text);
        Ok(value)
    }
}

fn record_reservation(kind: Collection) {
    #[cfg(not(test))]
    let _ = kind;
    #[cfg(test)]
    RESERVATIONS.with(|stats| {
        let mut counts = stats.get();
        counts[kind as usize] += 1;
        stats.set(counts);
    });
}

/// Preserve the declared count independently of the allocator's actual capacity.
struct Reserved<T> {
    values: Vec<T>,
    capacity_count: usize,
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
    ledger: Ledger,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            position: 0,
            ledger: Ledger::default(),
        }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .ok_or("Truncated character cache payload")?;
        let result = &self.bytes[self.position..end];
        self.position = end;
        Ok(result)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?
            .try_into()
            .map_err(|_| "Truncated character cache field".into())
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    fn words<const N: usize>(&mut self) -> Result<[u32; N]> {
        let mut words = [0; N];
        for word in &mut words {
            *word = self.u32()?;
        }
        Ok(words)
    }

    fn vector<T>(
        &mut self,
        min: usize,
        max: usize,
        min_wire: usize,
        numeric_width: usize,
        kind: Collection,
    ) -> Result<Reserved<T>> {
        let count = self.u32()? as usize;
        if !(min..=max).contains(&count) {
            return Err("Character cache vector count outside bounds".into());
        }
        if matches!(kind, Collection::Indices) && !count.is_multiple_of(3) {
            return Err("Character cache triangle count is not a multiple of three".into());
        }
        if product(count, min_wire)? > self.remaining() {
            return Err("Character cache vector exceeds remaining wire bytes".into());
        }
        let values = self.ledger.vector(count, numeric_width, kind)?;
        Ok(Reserved {
            values,
            capacity_count: count,
        })
    }

    fn word_vector(&mut self, min: usize, max: usize, kind: Collection) -> Result<Vec<u32>> {
        let mut reserved = self.vector(min, max, 4, 4, kind)?;
        for _ in 0..reserved.capacity_count {
            reserved.values.push(self.u32()?);
        }
        Ok(reserved.values)
    }

    fn string(&mut self) -> Result<String> {
        let count = self.u32()? as usize;
        if !(1..=MAX_STRING).contains(&count) {
            return Err("Character cache string length outside bounds".into());
        }
        let text = std::str::from_utf8(self.take(count)?)
            .map_err(|_| "Character cache string is not UTF-8")?;
        self.ledger.string(text)
    }

    fn identity(&mut self) -> Result<ObjectIdentity> {
        Ok(ObjectIdentity {
            serialized_file: self.string()?,
            path_id: i64::from_le_bytes(self.array()?),
            class_id: i32::from_le_bytes(self.array()?),
            object_bytes: self.u64()?,
            object_sha256: self.array()?,
        })
    }

    fn skin(&mut self) -> Result<SkinInput> {
        let renderer = self.identity()?;
        let mesh = self.identity()?;
        let renderer_node = self.u32()?;
        let root_bone_node = self.u32()?;
        let palette_nodes = self.word_vector(1, MAX_PALETTE, Collection::Palette)?;
        let count = palette_nodes.len();
        let mut binds = self.vector(count, count, 64, 64, Collection::Binds)?;
        for _ in 0..binds.capacity_count {
            binds.values.push(self.words()?);
        }
        let mut positions = self.vector(3, MAX_VERTICES, 12, 12, Collection::Positions)?;
        for _ in 0..positions.capacity_count {
            positions.values.push(self.words()?);
        }
        let dimension = self.array::<1>()?[0];
        if !matches!(dimension, 2 | 4) {
            return Err("Unknown character cache influence dimension".into());
        }
        let pairs = product(positions.capacity_count, usize::from(dimension))?;
        let weight_bits = self.word_vector(pairs, pairs, Collection::Weights)?;
        let palette_slots = self.word_vector(pairs, pairs, Collection::Slots)?;
        let source_index_count = self.u32()?;
        if source_index_count as usize > MAX_INDICES {
            return Err("Character cache source index count outside bounds".into());
        }
        let triangle_indices = self.word_vector(3, MAX_INDICES, Collection::Indices)?;
        let mut submeshes = self.vector(1, MAX_SUBMESHES, 36, 36, Collection::Submeshes)?;
        for _ in 0..submeshes.capacity_count {
            submeshes.values.push(SubmeshInput {
                ordinal: self.u32()?,
                output_start: self.u32()?,
                output_count: self.u32()?,
                first_byte: self.u32()?,
                index_count: self.u32()?,
                topology: i32::from_le_bytes(self.array()?),
                base_vertex: self.u32()?,
                first_vertex: self.u32()?,
                vertex_count: self.u32()?,
            });
        }
        Ok(SkinInput {
            renderer,
            mesh,
            renderer_node,
            root_bone_node,
            palette_nodes,
            bind_rows_bits: binds.values,
            positions_bits: positions.values,
            influence_dimension: dimension,
            weight_bits,
            palette_slots,
            source_index_count,
            triangle_indices,
            submeshes: submeshes.values,
        })
    }
}

#[cfg(test)]
#[path = "codec_tests.rs"]
mod tests;
