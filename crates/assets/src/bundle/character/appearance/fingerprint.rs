use super::*;
use identity::{ObjectEvidence, ReferenceEvidence};
use source::{AppearanceMaterial, Canonical, RendererMaterialSlots};
fn n(h: &mut Sha256, x: u64) {
    h.update(x.to_le_bytes());
}
fn text(h: &mut Sha256, s: &str) {
    n(h, s.len() as u64);
    h.update(s.as_bytes());
}
fn id(h: &mut Sha256, i: &CharacterIdentity) {
    text(h, &i.serialized_file);
    text(h, &i.path_id);
    h.update(i.class_id.to_le_bytes());
    n(h, i.object_bytes);
    text(h, &i.object_sha256);
}
fn optional(h: &mut Sha256, s: Option<&str>) {
    h.update([u8::from(s.is_some())]);
    if let Some(s) = s {
        text(h, s);
    }
}
fn object(h: &mut Sha256, o: &ObjectEvidence) {
    id(h, o.identity());
    let c = o.context();
    text(h, &c.unity_version);
    h.update(c.serialized_version.to_le_bytes());
    h.update([c.endianness]);
    h.update(c.target_platform.to_le_bytes());
    h.update(c.class_id.to_le_bytes());
    h.update(c.serialized_type_class_id.to_le_bytes());
    optional(h, c.old_type_hash.as_deref());
    h.update([u8::from(c.is_stripped_type)]);
    h.update(c.script_type_index.to_le_bytes());
    optional(h, c.script_id.as_deref());
    h.update([u8::from(c.type_tree_enabled), u8::from(c.type_tree_present)]);
    n(h, c.object_byte_start);
    n(h, c.object_bytes);
}
fn reference(h: &mut Sha256, r: &ReferenceEvidence) {
    h.update(r.raw.file_id.to_le_bytes());
    h.update(r.raw.path_id.to_le_bytes());
    text(h, &format!("{:?}", r.status));
    h.update([u8::from(r.target.is_some())]);
    if let Some(t) = &r.target {
        object(h, t);
    }
    h.update([u8::from(r.observed_class.is_some())]);
    if let Some(x) = r.observed_class {
        h.update(x.to_le_bytes());
    }
    h.update([u8::from(r.observed_bytes.is_some())]);
    if let Some(x) = r.observed_bytes {
        n(h, x);
    }
    optional(h, r.diagnostic.as_deref());
}
pub(super) fn appearance(
    graph: &str,
    pair_generation: &str,
    bindings: &[RendererMaterialSlots],
    materials: &[AppearanceMaterial],
    textures: &[ObjectEvidence],
    shaders: &[ObjectEvidence],
) -> String {
    let mut h = Sha256::new();
    h.update(b"unturned-authored-character-appearance-v1\0");
    text(&mut h, "AuthoredPrefabDefaultBeforeHumanClothes");
    text(&mut h, "RuntimeHumanClothesOverridePending");
    text(&mut h, graph);
    text(&mut h, pair_generation);
    n(&mut h, bindings.len() as u64);
    for b in bindings {
        id(&mut h, b.renderer());
        id(&mut h, b.mesh());
        text(&mut h, b.graph_fingerprint());
        text(&mut h, b.geometry_payload_fingerprint());
        n(&mut h, b.submesh_ordinal() as u64);
        n(&mut h, b.slot_ordinal() as u64);
        h.update(b.batching().first_sub_mesh.to_le_bytes());
        h.update(b.batching().sub_mesh_count.to_le_bytes());
        h.update(b.batching().root.file_id.to_le_bytes());
        h.update(b.batching().root.path_id.to_le_bytes());
        reference(&mut h, b.reference());
        h.update([u8::from(b.material_index().is_some())]);
        if let Some(i) = b.material_index() {
            n(&mut h, i as u64);
        }
    }
    n(&mut h, materials.len() as u64);
    for m in materials {
        object(&mut h, m.evidence());
        text(&mut h, m.payload().fingerprint());
        reference(&mut h, m.shader());
        n(&mut h, m.texture_references().len() as u64);
        for r in m.texture_references() {
            reference(&mut h, r);
        }
    }
    for objects in [textures, shaders] {
        n(&mut h, objects.len() as u64);
        for o in objects {
            object(&mut h, o);
        }
    }
    text(
        &mut h,
        "TextureObjectIdentityOnly;encodedPayload/pixels/sampler/colorSpaceNotAdmitted;DoubleSidedGiNotRead",
    );
    format!("{:x}", h.finalize())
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
                    "Appearance metadata cap INCLUDING newline before publication",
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
pub(super) fn canonical(v: &impl Serialize, cap: u64) -> AppearanceResult<Canonical> {
    let mut s = Sink {
        bytes: 0,
        cap,
        hash: Sha256::new(),
    };
    serde_json::to_writer_pretty(&mut s, v).map_err(|e| AppearanceError::Budget(e.to_string()))?;
    s.write_all(b"\n")
        .map_err(|e| AppearanceError::Budget(e.to_string()))?;
    Ok(Canonical {
        bytes: s.bytes,
        sha256: format!("{:x}", s.hash.finalize()),
    })
}
