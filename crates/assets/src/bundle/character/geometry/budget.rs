use super::*;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct RetainLimits {
    pub meshes: u64,
    pub raw_bytes: u64,
    pub vertices: u64,
    pub indices: u64,
    pub sub_meshes: u64,
    pub bind_references: u64,
    pub numeric_bytes: u64,
    pub influence_pairs: u64,
    pub string_bytes: u64,
}
impl Default for RetainLimits {
    fn default() -> Self {
        Self {
            meshes: 2,
            raw_bytes: 8 * 1024 * 1024,
            vertices: 100_000,
            indices: 300_000,
            sub_meshes: 64,
            bind_references: 512,
            numeric_bytes: 16 * 1024 * 1024,
            influence_pairs: 400_000,
            string_bytes: 64 * 1024,
        }
    }
}
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Plan {
    pub vertices: u64,
    pub indices: u64,
    pub sub_meshes: u64,
    pub binds: u64,
    pub pairs: u64,
    pub attributes: u64,
    pub retained: u64,
    pub decoded: u64,
    pub skin: u64,
    pub uv0_copy: u64,
    pub resident: u64,
    pub source_indices: u64,
}
pub(super) fn mul(a: u64, b: u64) -> GeometryResult<u64> {
    a.checked_mul(b).ok_or_else(|| {
        GeometryError::Budget("Geometry checked product overflow before allocation".into())
    })
}
pub(super) fn add(a: u64, b: u64) -> GeometryResult<u64> {
    a.checked_add(b).ok_or_else(|| {
        GeometryError::Budget("Geometry checked sum overflow before allocation".into())
    })
}
/// Plan the only admitted resident source shape before the new decoder callback.
/// This consumes evidence already bound to the exact same immutable Mesh identity.
pub(super) fn plan_raw(raw: &raw_mesh::RawMeshEvidence) -> GeometryResult<Plan> {
    let v = u64::from(raw.vertex_count);
    if v == 0
        || v > 50_000
        || raw.index_count > 150_000
        || raw.sub_meshes.is_empty()
        || raw.sub_meshes.len() > 32
        || raw.bind_pose_count == 0
        || raw.bind_pose_count > 256
        || raw.channels.len() > 16
        || raw.object_bytes > 4 * 1024 * 1024
        || raw.resident_vertex_bytes > 4 * 1024 * 1024
    {
        return Err(GeometryError::Budget(
            "Geometry per-Mesh counts/bytes before decoder".into(),
        ));
    }
    if raw.mesh_compression != 0
        || raw
            .packed
            .iter()
            .any(|p| p.item_count != 0 || p.data_bytes != 0)
        || raw.stream_size != 0
        || raw.stream_offset != 0
        || !raw.stream_path.is_empty()
        || raw.variable_bone_weight_count != 0
        || raw.skin.legacy_skin_serialized
        || raw.blend_shapes.vertices != 0
        || raw.blend_shapes.frames != 0
        || raw.blend_shapes.channels != 0
        || raw.blend_shapes.full_weights != 0
        || raw.index_format != 0
        || raw
            .sub_meshes
            .iter()
            .any(|s| s.topology != 0 || s.base_vertex != 0)
    {
        return Err(GeometryError::Unsupported("Geometry requires resident uncompressed triangles/index16/baseVertex0/no blend shapes or alternate skin routes".into()));
    }
    let n = raw.skin.weight_components.unwrap_or(0);
    if ![2, 4].contains(&n)
        || raw.skin.index_components != Some(n)
        || !raw.skin.weights_present
        || !raw.skin.indices_present
    {
        return Err(GeometryError::Unsupported(
            "Geometry requires authored paired N2/N4 weight/index channels".into(),
        ));
    }
    let mut attributes = 0;
    for (ordinal, ch) in raw.channels.iter().enumerate() {
        if ch.ordinal != ordinal || ch.dimension_raw != ch.dimension {
            return Err(GeometryError::Unsupported(
                "Unknown channel ordinal/dimension high bits before decoder".into(),
            ));
        }
        if ch.dimension == 0 {
            continue;
        }
        let (format, dimension, stream, offset, bytes) = match ordinal {
            0 => (0, 3, 0, 0, 12),
            1 => (0, 3, 0, 12, 12),
            2 => (0, 4, 0, 24, 16),
            3 => (2, 4, 1, 0, 16),
            4 => (0, 2, 1, 4, 8),
            12 => (0, n, 2, 0, 0),
            13 => (10, n, 2, n * 4, 0),
            _ => {
                return Err(GeometryError::Unsupported(
                    "Unknown present geometry channel before decoder".into(),
                ));
            }
        };
        if (ch.format, ch.dimension, ch.stream, ch.offset) != (format, dimension, stream, offset) {
            return Err(GeometryError::Unsupported(
                "Unverified geometry channel format/dimension/stream/offset before decoder".into(),
            ));
        }
        attributes = add(attributes, mul(v, bytes)?)?;
    }
    if raw.channels.first().is_none_or(|c| c.dimension != 3)
        || raw.channels.get(12).is_none_or(|c| c.dimension != n)
        || raw.channels.get(13).is_none_or(|c| c.dimension != n)
    {
        return Err(GeometryError::Unsupported(
            "Missing source position or authored skin channels".into(),
        ));
    }
    let pairs = mul(v, u64::from(n))?;
    let mut output_indices = 0u64;
    for sub in &raw.sub_meshes {
        output_indices = add(output_indices, u64::from(sub.index_count))?;
    }
    if output_indices > 150_000 {
        return Err(GeometryError::Budget(
            "Expanded ordered submesh indices exceed per-Mesh cap before decoder".into(),
        ));
    }
    if raw.skin.weight_value_count != pairs || raw.skin.index_value_count != pairs {
        return Err(GeometryError::Invalid(
            "Raw influence scalar counts differ from V*N".into(),
        ));
    }
    // Validate expected packed stream offsets/strides instead of inventing a raw reader.
    let expected_strides = [40, 12, u64::from(n) * 8];
    // Optional attributes are accepted for synthetic presence checks with their actual
    // packed stride; original pins fix all three resident strides below at admission.
    if raw
        .streams
        .iter()
        .any(|s| s.ordinal > 2 || s.stride > expected_strides[s.ordinal])
    {
        return Err(GeometryError::Unsupported(
            "Unverified resident stream stride".into(),
        ));
    }
    let skin = mul(v, 32)?;
    let uv0_copy = if raw.channels.get(4).is_some_and(|c| c.dimension != 0) {
        mul(v, 8)?
    } else {
        0
    };
    let retained = add(
        add(attributes, mul(output_indices, 4)?)?,
        add(mul(pairs, 8)?, mul(raw.bind_pose_count, 8)?)?,
    )?;
    let decoded = add(
        add(attributes, mul(output_indices, 4)?)?,
        add(
            add(skin, uv0_copy)?,
            add(mul(raw.bind_pose_count, 64)?, mul(raw.bone_hash_count, 4)?)?,
        )?,
    )?;
    let source_indices = mul(raw.index_count, 4)?;
    if add(decoded, source_indices)? > 8 * 1024 * 1024 || retained > 8 * 1024 * 1024 {
        return Err(GeometryError::Budget(
            "Geometry decoded/retained numeric cap before decoder".into(),
        ));
    }
    Ok(Plan {
        vertices: v,
        indices: output_indices,
        sub_meshes: raw.sub_meshes.len() as u64,
        binds: raw.bind_pose_count,
        pairs,
        attributes,
        retained,
        decoded,
        skin,
        uv0_copy,
        resident: raw.resident_vertex_bytes,
        source_indices,
    })
}
pub(super) struct Budget {
    pub limits: RetainLimits,
    meshes: u64,
    pub counters: GeometryCounters,
}
impl Budget {
    pub fn new(limits: RetainLimits) -> GeometryResult<Self> {
        let max = RetainLimits::default();
        if limits.meshes > max.meshes
            || limits.raw_bytes > max.raw_bytes
            || limits.vertices > max.vertices
            || limits.indices > max.indices
            || limits.sub_meshes > max.sub_meshes
            || limits.bind_references > max.bind_references
            || limits.numeric_bytes > max.numeric_bytes
            || limits.influence_pairs > max.influence_pairs
            || limits.string_bytes > max.string_bytes
        {
            return Err(GeometryError::Budget(
                "Geometry aggregate limits cannot widen assigned caps".into(),
            ));
        }
        Ok(Self {
            limits,
            meshes: 0,
            counters: GeometryCounters::default(),
        })
    }
    pub fn charge(&mut self, raw_bytes: u64, strings: u64, p: Plan) -> GeometryResult<()> {
        fn cap(old: u64, n: u64, limit: u64) -> GeometryResult<u64> {
            add(old, n)?.le(&limit).then_some(old + n).ok_or_else(|| {
                GeometryError::Budget("Geometry aggregate cap before read/decoder/retention".into())
            })
        }
        let c = &self.counters;
        // All prospective totals checked before changing state or invoking callback.
        let meshes = cap(self.meshes, 1, self.limits.meshes)?;
        let raw = cap(c.raw_capture_bytes, raw_bytes, self.limits.raw_bytes)?;
        let vertices = cap(c.retained_vertices, p.vertices, self.limits.vertices)?;
        let indices = cap(c.retained_indices, p.indices, self.limits.indices)?;
        let sub = cap(c.retained_sub_meshes, p.sub_meshes, self.limits.sub_meshes)?;
        let binds = cap(
            c.retained_bind_references,
            p.binds,
            self.limits.bind_references,
        )?;
        let numeric = cap(
            c.retained_numeric_bytes,
            p.retained,
            self.limits.numeric_bytes,
        )?;
        let pairs = cap(
            c.retained_influence_pairs,
            p.pairs,
            self.limits.influence_pairs,
        )?;
        let strings = cap(
            c.retained_identity_string_bytes,
            strings,
            self.limits.string_bytes,
        )?;
        let decoded = add(c.decoded_numeric_bytes, p.decoded)?;
        let skin = add(c.decoded_fixed4_skin_bytes, p.skin)?;
        let uv0_copy = add(c.legacy_uv0_duplicate_bytes, p.uv0_copy)?;
        let influence_copy = add(c.authored_influence_copy_bytes, mul(p.pairs, 8)?)?;
        let transferred = add(
            c.transferred_attribute_index_bytes,
            add(p.attributes, mul(p.indices, 4)?)?,
        )?;
        let resident = add(c.resident_vertex_source_bytes, p.resident)?;
        let source_indices = add(c.decoded_source_index_buffer_bytes, p.source_indices)?;
        self.meshes = meshes;
        self.counters.raw_capture_bytes = raw;
        self.counters.retained_vertices = vertices;
        self.counters.retained_indices = indices;
        self.counters.retained_sub_meshes = sub;
        self.counters.retained_bind_references = binds;
        self.counters.retained_numeric_bytes = numeric;
        self.counters.retained_influence_pairs = pairs;
        self.counters.retained_identity_string_bytes = strings;
        self.counters.decoded_numeric_bytes = decoded;
        self.counters.decoded_fixed4_skin_bytes = skin;
        self.counters.legacy_uv0_duplicate_bytes = uv0_copy;
        self.counters.authored_influence_copy_bytes = influence_copy;
        self.counters.transferred_attribute_index_bytes = transferred;
        self.counters.resident_vertex_source_bytes = resident;
        self.counters.decoded_source_index_buffer_bytes = source_indices;
        Ok(())
    }
}
