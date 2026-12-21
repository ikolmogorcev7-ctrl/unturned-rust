//! Borrowed payload checks. No target array is allocated or source value repaired.
use crate::{
    bundle::character::{
        geometry::{
            attributes::{
                AttributeMetadata, AttributePresence, DecodedRepresentation, RetainedAttribute,
                RetainedAttributes, SourceDescriptor,
            },
            influences::{AuthoredInfluences, InfluenceMetadata},
        },
        raw_mesh::{RawChannel, RawMeshEvidence, RawStream},
    },
    cache::character::Result,
};

pub(super) struct ExtraView<'a> {
    pub(super) dimension: usize,
    pub(super) values: &'a [f32],
    pub(super) source: &'a SourceDescriptor,
    pub(super) representation: DecodedRepresentation,
}
impl<'a> ExtraView<'a> {
    fn from_live(value: &'a RetainedAttribute) -> Self {
        Self {
            dimension: value.dimension(),
            values: value.values(),
            source: value.source(),
            representation: value.representation(),
        }
    }
}

pub(super) struct AttributeView<'a> {
    pub(super) positions: &'a [[f32; 3]],
    pub(super) normals: Option<&'a [[f32; 3]]>,
    /// Channels2..11: tangent, color, then UV0..7, in source order.
    pub(super) extras: [Option<ExtraView<'a>>; 10],
    pub(super) metadata: &'a [AttributeMetadata; 12],
    pub(super) normalization_applied: bool,
    pub(super) numeric_bytes: u64,
}
impl<'a> AttributeView<'a> {
    pub(super) fn from_live(value: &'a RetainedAttributes) -> Self {
        Self {
            positions: value.positions(),
            normals: value.normals(),
            extras: std::array::from_fn(|index| {
                match index {
                    0 => value.tangents(),
                    1 => value.colors(),
                    _ => value.uv(index - 2),
                }
                .map(ExtraView::from_live)
            }),
            metadata: value.metadata(),
            normalization_applied: value.diagnostics().normalization_applied,
            numeric_bytes: value.numeric_bytes(),
        }
    }
}

pub(super) struct InfluenceView<'a> {
    pub(super) vertex_count: usize,
    pub(super) dimension: usize,
    pub(super) weights: &'a [u32],
    pub(super) slots: &'a [u32],
    pub(super) metadata: &'a InfluenceMetadata,
}
impl<'a> InfluenceView<'a> {
    pub(super) fn from_live(value: &'a AuthoredInfluences) -> Self {
        Self {
            vertex_count: value.vertex_count(),
            dimension: value.dimension(),
            weights: value.weight_bits(),
            slots: value.indices(),
            metadata: value.metadata(),
        }
    }
}

pub(super) fn validate(
    attributes: &AttributeView<'_>,
    influences: &InfluenceView<'_>,
    raw: &RawMeshEvidence,
    palette_len: usize,
) -> Result<()> {
    let vertices = attributes.positions.len();
    // Bounds precede products, traversals, metadata access and value scans.
    if !(3..=50_000).contains(&vertices)
        || u64::from(raw.vertex_count) != vertices as u64
        || influences.vertex_count != vertices
        || !(1..=256).contains(&palette_len)
        || raw.bind_pose_count != palette_len as u64
        || raw.channels.len() > 16
        || raw.streams.len() > 16
        || raw.packed.len() > 10
        || !matches!(influences.dimension, 2 | 4)
    {
        return Err("Position exporter payload shape/count admission failed".into());
    }
    if raw.mesh_compression != 0
        || raw.skin.legacy_skin_serialized
        || raw.variable_bone_weight_count != 0
        || raw.stream_size != 0
        || raw.stream_offset != 0
        || !raw.stream_path.is_empty()
        || raw.uv_info != 0
        || raw
            .packed
            .iter()
            .any(|p| p.item_count != 0 || p.data_bytes != 0)
        || raw.blend_shapes.vertices != 0
        || raw.blend_shapes.frames != 0
        || raw.blend_shapes.channels != 0
        || raw.blend_shapes.full_weights != 0
        || attributes.normalization_applied
        || !(1..=4 * 1024 * 1024).contains(&raw.resident_vertex_bytes)
    {
        return Err("Position exporter requires unchanged resident uncompressed channels".into());
    }
    for (ordinal, channel) in raw.channels.iter().enumerate() {
        if channel.ordinal != ordinal
            || channel.dimension != channel.dimension_raw
            || channel.dimension > 4
            || (ordinal >= 14 && channel.dimension != 0)
        {
            return Err("Position exporter raw channel ordinal/dimension disagreement".into());
        }
    }
    validate_streams(raw)?;
    validate_attributes(attributes, raw, vertices)?;
    validate_influences(influences, raw, vertices, palette_len)
}

fn validate_attributes(
    view: &AttributeView<'_>,
    raw: &RawMeshEvidence,
    vertices: usize,
) -> Result<()> {
    let mut numeric = 0u64;
    for channel in 0..12 {
        let descriptor = raw.channels.get(channel);
        let present = descriptor.is_some_and(|value| value.dimension != 0);
        let retained = match channel {
            0 => true,
            1 => view.normals.is_some(),
            _ => view.extras[channel - 2].is_some(),
        };
        let metadata = &view.metadata[channel];
        if metadata.channel != channel
            || metadata.source != descriptor.map(SourceDescriptor::from)
            || present != retained
        {
            return Err(
                "Position exporter raw/retained attribute identity or presence differs".into(),
            );
        }
        if !present {
            let expected = if descriptor.is_some() {
                AttributePresence::DeclaredAbsent
            } else {
                AttributePresence::MissingDescriptor
            };
            if metadata.presence != expected
                || metadata.decoded_dimension.is_some()
                || metadata.scalar_values != 0
                || metadata.decoded_representation.is_some()
            {
                return Err("Position exporter absent attribute metadata differs".into());
            }
            continue;
        }
        // These are the current C012 admitted profiles, not inferred defaults.
        let (stream, offset, format, dimension) = match channel {
            0 => (0, 0, 0, 3),
            1 => (0, 12, 0, 3),
            2 => (0, 24, 0, 4),
            3 => (1, 0, 2, 4),
            4 => (1, 4, 0, 2),
            _ => return Err("Position exporter unverified present UV1..7 channel".into()),
        };
        let source = descriptor.ok_or("Position exporter missing attribute descriptor")?;
        let representation = if channel == 3 {
            DecodedRepresentation::Unorm8DecodedF32NotSourceBytes
        } else {
            DecodedRepresentation::SourceFloat32
        };
        let scalars = vertices
            .checked_mul(dimension)
            .ok_or("Attribute scalar count overflow")?;
        if (
            source.stream,
            source.offset,
            source.format,
            usize::from(source.dimension),
        ) != (stream, offset, format, dimension)
            || metadata.presence != AttributePresence::Present
            || metadata.decoded_dimension != Some(dimension)
            || metadata.scalar_values != scalars as u64
            || metadata.decoded_representation != Some(representation)
        {
            return Err("Position exporter attribute profile/metadata differs".into());
        }
        numeric = numeric
            .checked_add(
                (scalars as u64)
                    .checked_mul(4)
                    .ok_or("Attribute byte overflow")?,
            )
            .ok_or("Attribute byte sum overflow")?;
        match channel {
            0 => {
                if view
                    .positions
                    .iter()
                    .flatten()
                    .any(|v| !v.is_finite() || v.abs() > 1e6)
                {
                    return Err("Position exporter position outside finite source bounds".into());
                }
            }
            1 => {
                let normals = view.normals.ok_or("Missing retained source normals")?;
                if normals.len() != vertices || normals.iter().flatten().any(|v| !v.is_finite()) {
                    return Err("Position exporter normal count/value invalid".into());
                }
                // Zero/nonunit directions are source evidence, never normalized here.
            }
            _ => {
                let retained = view.extras[channel - 2]
                    .as_ref()
                    .ok_or("Missing retained extra attribute")?;
                if retained.dimension != dimension
                    || retained.values.len() != scalars
                    || Some(*retained.source) != metadata.source
                    || retained.representation != representation
                    || retained.values.iter().any(|v| !v.is_finite())
                    || (channel == 3 && retained.values.iter().any(|v| !(0.0..=1.0).contains(v)))
                {
                    return Err("Position exporter retained extra attribute differs".into());
                }
            }
        }
    }
    if view.numeric_bytes != numeric || numeric > 8 * 1024 * 1024 {
        return Err("Position exporter retained attribute byte count differs".into());
    }
    Ok(())
}

fn validate_influences(
    view: &InfluenceView<'_>,
    raw: &RawMeshEvidence,
    vertices: usize,
    palette_len: usize,
) -> Result<()> {
    let dimension = view.dimension;
    let pairs = vertices
        .checked_mul(dimension)
        .ok_or("Influence scalar count overflow")?;
    let weights = raw
        .channels
        .get(12)
        .ok_or("Missing source weight channel")?;
    let indices = raw.channels.get(13).ok_or("Missing source index channel")?;
    let stream = raw
        .streams
        .get(2)
        .ok_or("Missing source influence stream")?;
    let metadata = view.metadata;
    if view.weights.len() != pairs
        || view.slots.len() != pairs
        || !raw.skin.weights_present
        || !raw.skin.indices_present
        || raw.skin.weight_value_count != pairs as u64
        || raw.skin.index_value_count != pairs as u64
        || raw.skin.weight_dimension_raw != Some(dimension as u8)
        || raw.skin.index_dimension_raw != Some(dimension as u8)
        || raw.skin.weight_components != Some(dimension as u8)
        || raw.skin.index_components != Some(dimension as u8)
        || weights.ordinal != 12
        || indices.ordinal != 13
        || weights.dimension != dimension as u8
        || indices.dimension != dimension as u8
        || weights.format != 0
        || indices.format != 10
        || weights.stream != 2
        || indices.stream != 2
        || weights.offset != 0
        || usize::from(indices.offset) != dimension * 4
        || stream.ordinal != 2
        || stream.stride != (dimension * 8) as u64
        || !same_channel(weights, &metadata.weight_channel)
        || !same_channel(indices, &metadata.index_channel)
        || !same_stream(stream, &metadata.skin_stream)
        || metadata.status != "authored_components_verified_source_only"
        || metadata.vertex_count != vertices
        || metadata.dimension != dimension
        || metadata.weight_scalar_count != pairs
        || metadata.index_scalar_count != pairs
        || metadata.numeric_bytes != pairs * 8
        || metadata.excluded_padding_weight_count != vertices * (4 - dimension)
        || metadata.excluded_padding_index_count != vertices * (4 - dimension)
        || metadata.decoded_fixed4_transient_bytes != vertices * 32
        || metadata.weight_sum_tolerance.to_bits() != 1e-4_f64.to_bits()
    {
        return Err("Position exporter authored influence profile/count/metadata differs".into());
    }
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    let mut maximum_error = 0.0_f64;
    let mut duplicate_vertices = 0;
    for (weights, slots) in view
        .weights
        .chunks_exact(dimension)
        .zip(view.slots.chunks_exact(dimension))
    {
        let mut sum = 0.0_f64;
        let mut duplicate = false;
        for (ordinal, (&bits, &slot)) in weights.iter().zip(slots).enumerate() {
            let weight = f32::from_bits(bits);
            if !weight.is_finite() || !(0.0..=1.0).contains(&weight) || slot as usize >= palette_len
            {
                return Err(
                    "Position exporter invalid authored weight or slot, including zero weight"
                        .into(),
                );
            }
            sum += f64::from(weight);
            duplicate |= slots[..ordinal].contains(&slot);
        }
        let error = (sum - 1.0).abs();
        if !sum.is_finite() || error > 1e-4 {
            return Err("Position exporter authored weight sum outside tolerance".into());
        }
        minimum = minimum.min(sum);
        maximum = maximum.max(sum);
        maximum_error = maximum_error.max(error);
        duplicate_vertices += usize::from(duplicate);
    }
    if metadata.minimum_weight_sum.to_bits() != minimum.to_bits()
        || metadata.maximum_weight_sum.to_bits() != maximum.to_bits()
        || metadata.maximum_sum_error.to_bits() != maximum_error.to_bits()
        || metadata.duplicate_palette_slot_vertices != duplicate_vertices
    {
        return Err("Position exporter influence statistics disagree with authored values".into());
    }
    Ok(())
}

fn validate_streams(raw: &RawMeshEvidence) -> Result<()> {
    let count = raw
        .channels
        .iter()
        .map(|channel| usize::from(channel.stream))
        .max()
        .unwrap_or(0)
        + 1;
    if count > 16 || raw.streams.len() != count {
        return Err("Position exporter raw stream inventory differs".into());
    }
    let mut offset = 0u64;
    for (ordinal, stream) in raw.streams.iter().enumerate() {
        let mut stride = 0u64;
        for channel in raw
            .channels
            .iter()
            .filter(|channel| usize::from(channel.stream) == ordinal && channel.dimension != 0)
        {
            let scalar_bytes = match channel.format {
                0 | 10 => 4,
                2 => 1,
                _ => return Err("Position exporter unverified resident channel format".into()),
            };
            if u64::from(channel.offset) != stride {
                return Err("Position exporter resident channel layout differs".into());
            }
            stride = stride
                .checked_add(u64::from(channel.dimension) * scalar_bytes)
                .ok_or("Source stream stride overflow")?;
        }
        let end = offset
            .checked_add(
                stride
                    .checked_mul(u64::from(raw.vertex_count))
                    .ok_or("Source stream size overflow")?,
            )
            .ok_or("Source stream endpoint overflow")?;
        if stream.ordinal != ordinal
            || stream.stride != stride
            || stream.offset != offset
            || end > raw.resident_vertex_bytes
        {
            return Err("Position exporter resident source stream span differs".into());
        }
        offset = end
            .checked_add(15)
            .map(|value| value & !15)
            .ok_or("Source stream alignment overflow")?;
    }
    Ok(())
}

fn same_channel(left: &RawChannel, right: &RawChannel) -> bool {
    SourceDescriptor::from(left) == SourceDescriptor::from(right)
}
fn same_stream(left: &RawStream, right: &RawStream) -> bool {
    left.ordinal == right.ordinal && left.offset == right.offset && left.stride == right.stride
}

#[cfg(test)]
mod tests;
