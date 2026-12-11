use super::*;

fn u64v(h: &mut Sha256, n: u64) {
    h.update(n.to_le_bytes());
}
fn text(h: &mut Sha256, s: &str) {
    u64v(h, s.len() as u64);
    h.update(s.as_bytes());
}
fn id(h: &mut Sha256, i: &CharacterIdentity) {
    text(h, &i.serialized_file);
    text(h, &i.path_id);
    h.update(i.class_id.to_le_bytes());
    u64v(h, i.object_bytes);
    text(h, &i.object_sha256);
}
fn values(h: &mut Sha256, values: impl ExactSizeIterator<Item = f32>) {
    u64v(h, values.len() as u64);
    for x in values {
        h.update(x.to_bits().to_le_bytes());
    }
}
/// Versioned, length-framed little-endian bit protocol; no platform memory layout.
pub(super) fn mesh(m: &SourceSkinnedMesh) -> String {
    let mut h = Sha256::new();
    h.update(b"unturned-source-skinned-mesh-v1\0");
    id(&mut h, &m.renderer);
    id(&mut h, &m.mesh);
    text(&mut h, &m.graph);
    let raw = &m.raw.raw;
    let l = &raw.layout;
    text(&mut h, l.unity_version);
    h.update(l.serialized_version.to_le_bytes());
    h.update([l.endianness]);
    h.update(l.target_platform.to_le_bytes());
    h.update(l.class_id.to_le_bytes());
    text(&mut h, l.old_type_hash_hex);
    u64v(&mut h, l.object_byte_start);
    h.update([u8::from(l.is_stripped_type), u8::from(l.type_tree_enabled)]);
    h.update(l.script_type_index.to_le_bytes());
    h.update(raw.vertex_count.to_le_bytes());
    h.update(raw.index_format.to_le_bytes());
    h.update([raw.mesh_compression]);
    h.update(raw.readability_raw);
    u64v(&mut h, raw.channels.len() as u64);
    for c in &raw.channels {
        u64v(&mut h, c.ordinal as u64);
        h.update([c.stream, c.offset, c.format, c.dimension_raw, c.dimension]);
    }
    u64v(&mut h, raw.streams.len() as u64);
    for s in &raw.streams {
        u64v(&mut h, s.ordinal as u64);
        u64v(&mut h, s.offset);
        u64v(&mut h, s.stride);
    }
    u64v(&mut h, m.palette.len() as u64);
    for &p in &m.palette {
        u64v(&mut h, p as u64);
    }
    let a = &m.attributes;
    u64v(&mut h, a.positions().len() as u64);
    for v in a.positions() {
        for &x in v {
            h.update(x.to_bits().to_le_bytes());
        }
    }
    h.update([u8::from(a.normals().is_some())]);
    if let Some(v) = a.normals() {
        u64v(&mut h, v.len() as u64);
        for v in v {
            for &x in v {
                h.update(x.to_bits().to_le_bytes());
            }
        }
    }
    for attribute in [a.tangents(), a.colors()]
        .into_iter()
        .chain((0..8).map(|i| a.uv(i)))
    {
        h.update([u8::from(attribute.is_some())]);
        if let Some(a) = attribute {
            u64v(&mut h, a.dimension() as u64);
            values(&mut h, a.values().iter().copied());
        }
    }
    u64v(&mut h, m.sub_meshes.len() as u64);
    for s in &m.sub_meshes {
        u64v(&mut h, s.ordinal as u64);
        let r = &s.raw;
        for n in [
            r.first_byte,
            r.index_count,
            r.base_vertex,
            r.first_vertex,
            r.vertex_count,
        ] {
            h.update(n.to_le_bytes());
        }
        h.update(r.topology.to_le_bytes());
        u64v(&mut h, s.indices.len() as u64);
        for &i in &s.indices {
            h.update(i.to_le_bytes());
        }
    }
    h.update([
        u8::from(raw.skin.weights_present),
        u8::from(raw.skin.indices_present),
    ]);
    u64v(&mut h, m.influences.dimension() as u64);
    for a in [m.influences.weight_bits(), m.influences.indices()] {
        u64v(&mut h, a.len() as u64);
        for &v in a {
            h.update(v.to_le_bytes());
        }
    }
    format!("{:x}", h.finalize())
}
pub(super) fn generation(graph: &str, meshes: &[SourceSkinnedMesh]) -> String {
    let mut h = Sha256::new();
    h.update(b"unturned-source-skinned-pair-v1\0");
    text(&mut h, graph);
    u64v(&mut h, meshes.len() as u64);
    for m in meshes {
        id(&mut h, &m.renderer);
        id(&mut h, &m.mesh);
        text(&mut h, &m.payload);
    }
    format!("{:x}", h.finalize())
}
pub(super) fn canonical(value: &impl Serialize, cap: u64) -> GeometryResult<CanonicalFingerprint> {
    let mut s = Sink {
        bytes: 0,
        cap,
        hash: Sha256::new(),
    };
    serde_json::to_writer_pretty(&mut s, value)
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    s.write_all(b"\n")
        .map_err(|e| GeometryError::Budget(e.to_string()))?;
    Ok(CanonicalFingerprint {
        bytes: s.bytes,
        sha256: format!("{:x}", s.hash.finalize()),
    })
}
struct Sink {
    bytes: u64,
    cap: u64,
    hash: Sha256,
}
impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let next = self
            .bytes
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.cap)
            .ok_or_else(|| {
                std::io::Error::other(
                    "C012 canonical metadata cap INCLUDING newline before publication",
                )
            })?;
        self.hash.update(bytes);
        self.bytes = next;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
