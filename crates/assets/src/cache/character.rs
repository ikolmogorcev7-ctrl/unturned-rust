//! Bounded, immutable position-only character cache in authored source space.
//!
//! Admission establishes internal consistency and retention limits, not source
//! authenticity, a runtime-selected pose, a bind/default match or native safety.
//! Numeric source bit patterns remain untouched. No engine or decoder is used.

mod codec;
pub use codec::{from_bytes, write_to};
#[cfg(test)]
mod capacity_tests;

use crate::rig_source::ObjectIdentity;
use std::mem::size_of;

pub type Result<T> = std::result::Result<T, String>;

pub const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_NUMERIC_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OWNED_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_STRING_BYTES: usize = 64 * 1024;
pub const MAX_STRING: usize = 1024;

pub(super) const MAX_SOURCES: usize = 16;
pub(super) const MAX_NODES: usize = 256;
pub(super) const MAX_SKINS: usize = 2;
pub(super) const MAX_PALETTE: usize = 256;
pub(super) const MAX_VERTICES: usize = 50_000;
pub(super) const MAX_TOTAL_VERTICES: usize = 100_000;
pub(super) const MAX_INDICES: usize = 150_000;
pub(super) const MAX_TOTAL_INDICES: usize = 300_000;
pub(super) const MAX_SUBMESHES: usize = 8;
pub(super) const MAX_SOURCE_BYTES: u64 = 128 * 1024 * 1024;
pub(super) const MAX_TOTAL_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
pub(super) const MAX_OBJECT_BYTES: u64 = 4 * 1024 * 1024;

/// Caller-owned input. Cloning this DTO explicitly copies its owned payload.
#[derive(Clone, PartialEq, Eq)]
pub struct CacheInput {
    pub provenance: DeclaredProvenance,
    pub sources: Vec<ManifestInput>,
    pub nodes: Vec<NodeInput>,
    pub skins: Vec<SkinInput>,
}

/// Declared evidence keys; the cache cannot authenticate the original files.
#[derive(Clone, PartialEq, Eq)]
pub struct DeclaredProvenance {
    pub rig_content: [u8; 32],
    pub graph: [u8; 32],
    pub geometry: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub struct ManifestInput {
    pub path: String,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub struct NodeInput {
    pub transform: ObjectIdentity,
    pub owner: ObjectIdentity,
    pub parent: Option<u32>,
    pub translation_bits: [u32; 3],
    pub rotation_bits: [u32; 4],
    pub scale_bits: [u32; 3],
}

#[derive(Clone, PartialEq, Eq)]
pub struct SkinInput {
    pub renderer: ObjectIdentity,
    pub mesh: ObjectIdentity,
    pub renderer_node: u32,
    /// Provenance metadata only; this does not select the skinning frame.
    pub root_bone_node: u32,
    pub palette_nodes: Vec<u32>,
    pub bind_rows_bits: Vec<[u32; 16]>,
    pub positions_bits: Vec<[u32; 3]>,
    pub influence_dimension: u8,
    pub weight_bits: Vec<u32>,
    pub palette_slots: Vec<u32>,
    pub source_index_count: u32,
    pub triangle_indices: Vec<u32>,
    pub submeshes: Vec<SubmeshInput>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SubmeshInput {
    pub ordinal: u32,
    pub output_start: u32,
    pub output_count: u32,
    pub first_byte: u32,
    pub index_count: u32,
    pub topology: i32,
    pub base_vertex: u32,
    pub first_vertex: u32,
    pub vertex_count: u32,
}

/// A checked content key and immutable data, without source import capability.
pub struct PositionOnlyCharacterCache {
    input: CacheInput,
    generation: [u8; 32],
}

impl PositionOnlyCharacterCache {
    pub fn try_new(input: CacheInput) -> Result<Self> {
        validate(&input)?;
        let generation = codec::payload_hash(&input)?;
        Ok(Self { input, generation })
    }

    pub fn data(&self) -> &CacheInput {
        &self.input
    }

    pub fn generation(&self) -> &[u8; 32] {
        &self.generation
    }
}

pub(super) fn validate(input: &CacheInput) -> Result<()> {
    validate_shapes(input)?;
    if numeric_bytes(input)? > MAX_NUMERIC_BYTES {
        return Err("Character cache numeric budget exceeded".into());
    }
    if owned_bytes(input)? > MAX_OWNED_BYTES {
        return Err("Character cache retained capacity budget exceeded".into());
    }
    for source in &input.sources {
        check_string(&source.path)?;
    }
    for identity in identities(input) {
        check_string(&identity.serialized_file)?;
    }
    validate_sources(input)?;
    validate_identities(input)?;
    validate_graph(input)?;
    for (ordinal, skin) in input.skins.iter().enumerate() {
        if input.skins[..ordinal]
            .iter()
            .any(|other| other.renderer_node == skin.renderer_node)
        {
            return Err("Character skins share a renderer node".into());
        }
        validate_skin(skin, input.nodes.len())?;
    }
    Ok(())
}

/// Check local shapes before any arithmetic, indexing or traversal of elements.
fn validate_shapes(input: &CacheInput) -> Result<()> {
    if !(1..=MAX_SOURCES).contains(&input.sources.len())
        || !(1..=MAX_NODES).contains(&input.nodes.len())
        || !(1..=MAX_SKINS).contains(&input.skins.len())
    {
        return Err("Invalid character cache top-level counts".into());
    }
    let mut vertices = 0;
    let mut indices = 0;
    for skin in &input.skins {
        if !(1..=MAX_PALETTE).contains(&skin.palette_nodes.len())
            || skin.bind_rows_bits.len() != skin.palette_nodes.len()
            || !(3..=MAX_VERTICES).contains(&skin.positions_bits.len())
            || !(3..=MAX_INDICES).contains(&skin.triangle_indices.len())
            || !skin.triangle_indices.len().is_multiple_of(3)
            || !(1..=MAX_SUBMESHES).contains(&skin.submeshes.len())
            || !matches!(skin.influence_dimension, 2 | 4)
        {
            return Err("Invalid character skin shape".into());
        }
        let pairs = skin
            .positions_bits
            .len()
            .checked_mul(usize::from(skin.influence_dimension))
            .ok_or("Character influence count overflow")?;
        if skin.weight_bits.len() != pairs || skin.palette_slots.len() != pairs {
            return Err("Character influence array length mismatch".into());
        }
        add(&mut vertices, skin.positions_bits.len())?;
        add(&mut indices, skin.triangle_indices.len())?;
    }
    if vertices > MAX_TOTAL_VERTICES || indices > MAX_TOTAL_INDICES {
        return Err("Character aggregate geometry count exceeded".into());
    }
    Ok(())
}

fn check_string(value: &str) -> Result<()> {
    if value.is_empty() || value.len() > MAX_STRING {
        return Err("Invalid character cache string length".into());
    }
    Ok(())
}

fn plain_filename(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':'))
}

fn validate_sources(input: &CacheInput) -> Result<()> {
    let mut total_bytes = 0u64;
    for (ordinal, source) in input.sources.iter().enumerate() {
        if !source.path.split('/').all(plain_filename)
            || !(1..=MAX_SOURCE_BYTES).contains(&source.bytes)
        {
            return Err("Invalid character source declaration".into());
        }
        if input.sources[..ordinal]
            .iter()
            .any(|other| other.path == source.path)
        {
            return Err("Duplicate character source path".into());
        }
        total_bytes = total_bytes
            .checked_add(source.bytes)
            .ok_or("Character source byte count overflow")?;
    }
    if total_bytes > MAX_TOTAL_SOURCE_BYTES {
        return Err("Character source byte budget exceeded".into());
    }
    Ok(())
}

fn identities(input: &CacheInput) -> impl Iterator<Item = &ObjectIdentity> {
    input
        .nodes
        .iter()
        .flat_map(|node| [&node.transform, &node.owner])
        .chain(
            input
                .skins
                .iter()
                .flat_map(|skin| [&skin.renderer, &skin.mesh]),
        )
}

fn same_object(left: &ObjectIdentity, right: &ObjectIdentity) -> bool {
    left.serialized_file == right.serialized_file && left.path_id == right.path_id
}

fn validate_identity(input: &CacheInput, identity: &ObjectIdentity, class: i32) -> Result<()> {
    if !plain_filename(&identity.serialized_file)
        || identity.path_id == 0
        || identity.class_id != class
        || !(1..=MAX_OBJECT_BYTES).contains(&identity.object_bytes)
        || input
            .sources
            .iter()
            .filter(|source| {
                source.path.rsplit('/').next() == Some(identity.serialized_file.as_str())
            })
            .count()
            != 1
    {
        return Err("Invalid character object identity or source reference".into());
    }
    Ok(())
}

fn validate_identities(input: &CacheInput) -> Result<()> {
    for (ordinal, node) in input.nodes.iter().enumerate() {
        validate_identity(input, &node.transform, 4)?;
        validate_identity(input, &node.owner, 1)?;
        if input.nodes[..ordinal].iter().any(|other| {
            same_object(&node.transform, &other.transform) || same_object(&node.owner, &other.owner)
        }) {
            return Err("Duplicate character graph role identity".into());
        }
    }
    for (ordinal, skin) in input.skins.iter().enumerate() {
        validate_identity(input, &skin.renderer, 137)?;
        validate_identity(input, &skin.mesh, 43)?;
        if input.skins[..ordinal].iter().any(|other| {
            same_object(&skin.renderer, &other.renderer) || same_object(&skin.mesh, &other.mesh)
        }) {
            return Err("Duplicate character skin role identity".into());
        }
    }
    // At most 516 identities. Bounded scans need no auxiliary owned container.
    for (ordinal, identity) in identities(input).enumerate() {
        if identities(input)
            .take(ordinal)
            .any(|other| same_object(identity, other) && identity != other)
        {
            return Err("Conflicting character object identities".into());
        }
    }
    Ok(())
}

fn bounded_xyz(bits: &[u32; 3]) -> bool {
    bits.iter().all(|&bits| {
        let value = f32::from_bits(bits);
        value.is_finite() && value.abs() <= 1_000_000.0
    })
}

fn validate_graph(input: &CacheInput) -> Result<()> {
    for node in &input.nodes {
        if node
            .parent
            .is_some_and(|parent| parent as usize >= input.nodes.len())
            || !bounded_xyz(&node.translation_bits)
            || !bounded_xyz(&node.scale_bits)
        {
            return Err("Invalid character graph reference or transform".into());
        }
        let mut norm = 0.0f64;
        for &bits in &node.rotation_bits {
            let value = f32::from_bits(bits);
            if !value.is_finite() {
                return Err("Invalid character quaternion".into());
            }
            norm += f64::from(value) * f64::from(value);
        }
        if (norm - 1.0).abs() > 1e-4 {
            return Err("Character quaternion norm outside tolerance".into());
        }
    }
    // Parent order is unrestricted, and each walk is bounded by the node cap.
    for start in 0..input.nodes.len() {
        let mut cursor = Some(start);
        for _ in 0..input.nodes.len() {
            let Some(index) = cursor else { break };
            cursor = input.nodes[index].parent.map(|parent| parent as usize);
        }
        if cursor.is_some() {
            return Err("Character graph contains a parent cycle".into());
        }
    }
    Ok(())
}

fn validate_skin(skin: &SkinInput, node_count: usize) -> Result<()> {
    if skin.renderer_node as usize >= node_count
        || skin.root_bone_node as usize >= node_count
        || skin
            .palette_nodes
            .iter()
            .any(|&node| node as usize >= node_count)
    {
        return Err("Character skin graph reference out of range".into());
    }
    for row in &skin.bind_rows_bits {
        if row.iter().any(|&bits| !f32::from_bits(bits).is_finite())
            || row[12..15].iter().any(|&bits| f32::from_bits(bits) != 0.0)
            || f32::from_bits(row[15]) != 1.0
        {
            return Err("Character bind is not finite affine authored rows".into());
        }
    }
    if skin.positions_bits.iter().any(|bits| !bounded_xyz(bits)) {
        return Err("Character position outside finite source bounds".into());
    }
    let dimension = usize::from(skin.influence_dimension);
    for (weights, slots) in skin
        .weight_bits
        .chunks_exact(dimension)
        .zip(skin.palette_slots.chunks_exact(dimension))
    {
        let mut sum = 0.0f64;
        for (&bits, &slot) in weights.iter().zip(slots) {
            let value = f32::from_bits(bits);
            if !value.is_finite()
                || !(0.0..=1.0).contains(&value)
                || slot as usize >= skin.palette_nodes.len()
            {
                return Err("Invalid character authored influence".into());
            }
            sum += f64::from(value);
        }
        if (sum - 1.0).abs() > 1e-4 {
            return Err("Character authored weights outside sum tolerance".into());
        }
    }
    if skin
        .triangle_indices
        .iter()
        .any(|&index| index as usize >= skin.positions_bits.len())
        || skin.source_index_count as usize > MAX_INDICES
    {
        return Err("Character triangle or source index out of range".into());
    }
    validate_submeshes(skin)
}

fn validate_submeshes(skin: &SkinInput) -> Result<()> {
    let mut output_start = 0usize;
    for (ordinal, submesh) in skin.submeshes.iter().enumerate() {
        if submesh.ordinal as usize != ordinal
            || submesh.output_start as usize != output_start
            || submesh.output_count != submesh.index_count
            || !submesh.output_count.is_multiple_of(3)
            || submesh.topology != 0
            || submesh.base_vertex != 0
            || !submesh.first_byte.is_multiple_of(2)
        {
            return Err("Invalid character submesh layout".into());
        }
        let source_end = (submesh.first_byte / 2)
            .checked_add(submesh.index_count)
            .ok_or("Character submesh source range overflow")?;
        let vertex_end = submesh
            .first_vertex
            .checked_add(submesh.vertex_count)
            .ok_or("Character submesh vertex range overflow")?;
        let output_end = output_start
            .checked_add(submesh.output_count as usize)
            .ok_or("Character submesh output range overflow")?;
        if source_end > skin.source_index_count
            || vertex_end as usize > skin.positions_bits.len()
            || output_end > skin.triangle_indices.len()
            || skin.triangle_indices[output_start..output_end]
                .iter()
                .any(|&index| index < submesh.first_vertex || index >= vertex_end)
        {
            return Err("Character submesh range out of bounds".into());
        }
        output_start = output_end;
    }
    if output_start != skin.triangle_indices.len() {
        return Err("Character submeshes do not cover triangle indices".into());
    }
    Ok(())
}

fn add(total: &mut usize, bytes: usize) -> Result<()> {
    *total = total
        .checked_add(bytes)
        .ok_or("Character cache byte count overflow")?;
    Ok(())
}

fn add_array(total: &mut usize, count: usize, element_bytes: usize) -> Result<()> {
    add(
        total,
        count
            .checked_mul(element_bytes)
            .ok_or("Character cache array byte count overflow")?,
    )
}

/// Logical numeric payload, distinct from retained allocator capacity.
pub(super) fn numeric_bytes(input: &CacheInput) -> Result<usize> {
    let mut bytes = 0;
    add_array(&mut bytes, input.nodes.len(), 40 + 4)?;
    for skin in &input.skins {
        add_array(&mut bytes, skin.palette_nodes.len(), 4)?;
        add_array(&mut bytes, skin.bind_rows_bits.len(), 64)?;
        add_array(&mut bytes, skin.positions_bits.len(), 12)?;
        add_array(&mut bytes, skin.weight_bits.len(), 4)?;
        add_array(&mut bytes, skin.palette_slots.len(), 4)?;
        add_array(&mut bytes, skin.triangle_indices.len(), 4)?;
        add_array(&mut bytes, skin.submeshes.len(), 36)?;
    }
    Ok(bytes)
}

/// All retained Vec allocations and nested String allocations, counted once.
pub(super) fn owned_bytes(input: &CacheInput) -> Result<usize> {
    let mut bytes = 0;
    add_array(
        &mut bytes,
        input.sources.capacity(),
        size_of::<ManifestInput>(),
    )?;
    add_array(&mut bytes, input.nodes.capacity(), size_of::<NodeInput>())?;
    add_array(&mut bytes, input.skins.capacity(), size_of::<SkinInput>())?;
    let mut string_capacity = 0;
    for source in &input.sources {
        check_owned_string(&source.path, &mut bytes, &mut string_capacity)?;
    }
    for identity in identities(input) {
        check_owned_string(&identity.serialized_file, &mut bytes, &mut string_capacity)?;
    }
    for skin in &input.skins {
        add_array(&mut bytes, skin.palette_nodes.capacity(), size_of::<u32>())?;
        add_array(
            &mut bytes,
            skin.bind_rows_bits.capacity(),
            size_of::<[u32; 16]>(),
        )?;
        add_array(
            &mut bytes,
            skin.positions_bits.capacity(),
            size_of::<[u32; 3]>(),
        )?;
        add_array(&mut bytes, skin.weight_bits.capacity(), size_of::<u32>())?;
        add_array(&mut bytes, skin.palette_slots.capacity(), size_of::<u32>())?;
        add_array(
            &mut bytes,
            skin.triangle_indices.capacity(),
            size_of::<u32>(),
        )?;
        add_array(
            &mut bytes,
            skin.submeshes.capacity(),
            size_of::<SubmeshInput>(),
        )?;
    }
    Ok(bytes)
}

fn check_owned_string(value: &String, bytes: &mut usize, strings: &mut usize) -> Result<()> {
    add(bytes, value.capacity())?;
    add(strings, value.capacity())?;
    if *strings > MAX_STRING_BYTES {
        return Err("Character cache string capacity budget exceeded".into());
    }
    Ok(())
}

#[cfg(test)]
mod model_tests;
