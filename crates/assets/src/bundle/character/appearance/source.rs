use super::*;
use identity::{IdentityReader, ObjectEvidence, ReferenceEvidence, ReferenceStatus};
use serde::ser::{SerializeSeq, SerializeStruct};
use unity_rs_core::renderer::read_skinned_mesh_renderer;

pub struct RendererMaterialSlots {
    renderer: CharacterIdentity,
    mesh: CharacterIdentity,
    graph: String,
    geometry_payload: String,
    submesh_ordinal: usize,
    slot_ordinal: usize,
    reference: ReferenceEvidence,
    material: Option<usize>,
    prefix_bytes: u64,
    trailing_bytes: u64,
    batching: AuthoredBatching,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct AuthoredBatching {
    pub first_sub_mesh: u16,
    pub sub_mesh_count: u16,
    pub root: identity::RawPPtr,
}
impl RendererMaterialSlots {
    pub fn renderer(&self) -> &CharacterIdentity {
        &self.renderer
    }
    pub fn mesh(&self) -> &CharacterIdentity {
        &self.mesh
    }
    pub fn graph_fingerprint(&self) -> &str {
        &self.graph
    }
    pub fn geometry_payload_fingerprint(&self) -> &str {
        &self.geometry_payload
    }
    pub fn submesh_ordinal(&self) -> usize {
        self.submesh_ordinal
    }
    pub fn slot_ordinal(&self) -> usize {
        self.slot_ordinal
    }
    pub fn reference(&self) -> &ReferenceEvidence {
        &self.reference
    }
    pub fn material_index(&self) -> Option<usize> {
        self.material
    }
    pub fn batching(&self) -> &AuthoredBatching {
        &self.batching
    }
}
pub struct AppearanceMaterial {
    evidence: ObjectEvidence,
    payload: material::SourceMaterial,
    shader: ReferenceEvidence,
    textures: Vec<ReferenceEvidence>,
}
impl AppearanceMaterial {
    pub fn evidence(&self) -> &ObjectEvidence {
        &self.evidence
    }
    pub fn payload(&self) -> &material::SourceMaterial {
        &self.payload
    }
    pub fn shader(&self) -> &ReferenceEvidence {
        &self.shader
    }
    pub fn texture_references(&self) -> &[ReferenceEvidence] {
        &self.textures
    }
}
#[derive(Debug, Default, Serialize)]
pub struct AppearanceCounters {
    pub renderer_reader_calls: u64,
    pub owner_reader_calls: u64,
    pub material_reader_calls: u64,
    pub texture_reader_calls: u64,
    pub texture_decoder_calls: u64,
    pub resource_open_calls: u64,
    pub material_slot_occurrences: u64,
    pub texture_environment_occurrences: u64,
    pub retained_reference_metadata_bytes: u64,
    pub retained_reference_string_bytes: u64,
    pub old_geometry_numeric_bytes: u64,
}
pub(in crate::bundle::character) struct Capture {
    bindings: Vec<RendererMaterialSlots>,
    materials: Vec<AppearanceMaterial>,
    textures: Vec<ObjectEvidence>,
    shaders: Vec<ObjectEvidence>,
    identity: identity::IdentityCounters,
    retained: material::RetainBudget,
    counters: AppearanceCounters,
}
pub struct SourceCharacterAppearance {
    geometry: geometry::CharacterGeometryImport,
    capture: Capture,
    generation: String,
    c012: Canonical,
}
impl SourceCharacterAppearance {
    pub fn geometry(&self) -> &geometry::CharacterGeometryImport {
        &self.geometry
    }
    pub fn bindings(&self) -> &[RendererMaterialSlots] {
        &self.capture.bindings
    }
    pub fn materials(&self) -> &[AppearanceMaterial] {
        &self.capture.materials
    }
    pub fn textures(&self) -> &[ObjectEvidence] {
        &self.capture.textures
    }
    pub fn shaders(&self) -> &[ObjectEvidence] {
        &self.capture.shaders
    }
    pub fn counters(&self) -> &AppearanceCounters {
        &self.capture.counters
    }
    pub fn fingerprint(&self) -> &str {
        &self.generation
    }
    pub fn report(&self) -> AppearanceReport<'_> {
        AppearanceReport(self)
    }
}
#[derive(Debug, Serialize)]
pub(super) struct Canonical {
    pub bytes: u64,
    pub sha256: String,
}

pub(super) fn profile(slots: usize, submeshes: usize) -> AppearanceResult<()> {
    if slots != 1 || submeshes != 1 {
        return Err(AppearanceError::Unsupported("Authored material/submesh association requires exact1slot/1submesh; no material0/repeat-last mapping".into()));
    }
    Ok(())
}
pub(super) fn joins<'a>(
    g: &'a geometry::CharacterGeometryImport,
    m: &geometry::SourceSkinnedMesh,
) -> AppearanceResult<&'a super::super::import::SkinBinding> {
    let c = &g.legacy().legacy().original.character;
    let graph = root_bone::joins::graph_fingerprint(&c.nodes)
        .map_err(|e| AppearanceError::Invalid(e.to_string()))?;
    if m.graph_fingerprint() != graph || g.legacy().graph_fingerprint() != graph {
        return Err(AppearanceError::Invalid(
            "Appearance C012 source graph generation mismatch".into(),
        ));
    }
    super::joins::companion(
        c,
        &g.legacy().legacy().root_bones,
        super::joins::GeometryAssociation {
            renderer: m.renderer(),
            mesh: m.mesh(),
            palette: m.bone_palette(),
            graph: m.graph_fingerprint(),
        },
    )
}
pub(super) fn reference_allowed(r: &ReferenceEvidence) -> AppearanceResult<()> {
    if matches!(
        r.status,
        ReferenceStatus::WrongClass
            | ReferenceStatus::AmbiguousReference
            | ReferenceStatus::InvalidReference
            | ReferenceStatus::UnsupportedContext
    ) {
        return Err(AppearanceError::Unsupported(format!(
            "Rejected authored association {:?}:{}",
            r.status,
            r.diagnostic.as_deref().unwrap_or("no diagnostic")
        )));
    }
    Ok(())
}
fn object_strings(e: &ObjectEvidence) -> u64 {
    let i = e.identity();
    let c = e.context();
    [
        &i.serialized_file,
        &i.path_id,
        &i.object_sha256,
        &c.unity_version,
    ]
    .iter()
    .map(|s| s.len() as u64)
    .sum::<u64>()
        + c.old_type_hash.as_ref().map_or(0, |s| s.len() as u64)
        + c.script_id.as_ref().map_or(0, |s| s.len() as u64)
}
fn ref_strings(r: &ReferenceEvidence) -> u64 {
    r.target.as_ref().map_or(0, object_strings)
        + r.diagnostic.as_ref().map_or(0, |s| s.len() as u64)
}
fn charge_reference(c: &mut Capture, e: &impl Serialize, strings: u64) -> AppearanceResult<()> {
    let n = fingerprint::canonical(e, 2 * 1024 * 1024)?.bytes;
    c.retained.charge_metadata(n, strings)?;
    c.counters.retained_reference_metadata_bytes = c
        .counters
        .retained_reference_metadata_bytes
        .checked_add(n)
        .filter(|n| *n <= 2 * 1024 * 1024)
        .ok_or_else(|| {
            AppearanceError::Budget("Appearance reference metadata cap before retention".into())
        })?;
    c.counters.retained_reference_string_bytes = c
        .counters
        .retained_reference_string_bytes
        .checked_add(strings)
        .ok_or_else(|| AppearanceError::Budget("Reference strings overflow".into()))?;
    Ok(())
}
pub(in crate::bundle::character) fn capture(
    bundle: &BundleReader,
    g: &geometry::CharacterGeometryImport,
    root: &Path,
) -> AppearanceResult<Capture> {
    if g.meshes().len() != 2 {
        return Err(AppearanceError::Invalid(
            "Appearance requires two admitted C012 meshes".into(),
        ));
    }
    let mut r = IdentityReader::new(bundle)?;
    let mut c = Capture {
        bindings: Vec::new(),
        materials: Vec::new(),
        textures: Vec::new(),
        shaders: Vec::new(),
        identity: Default::default(),
        retained: material::RetainBudget::default(),
        counters: Default::default(),
    };
    c.bindings
        .try_reserve_exact(2)
        .map_err(|e| AppearanceError::Budget(e.to_string()))?;
    let mut mat_indices = BTreeMap::new();
    let mut unique_renderers = BTreeSet::new();
    for m in g.meshes() {
        if !unique_renderers.insert((
            m.renderer().serialized_file.clone(),
            m.renderer().path_id.clone(),
        )) {
            return Err(AppearanceError::Invalid(
                "Appearance duplicate renderer identity".into(),
            ));
        }
        let skin = joins(g, m)?;
        let bound = r.bind(m.renderer())?;
        let key = bound.key();
        let (_, prefix) = r.read(key, 137, Some(m.renderer()), |f, o| {
            read_skinned_mesh_renderer(
                f,
                o,
                RendererReadLimits {
                    maximum_object_bytes: 64 * 1024,
                    maximum_materials: 32,
                    maximum_bones: 256,
                    maximum_blend_shape_weights: 256,
                    maximum_reference_bytes: 16 * 1024,
                },
            )
            .map_err(|e| AppearanceError::Invalid(e.to_string()))
        })?;
        c.counters.renderer_reader_calls += 1;
        profile(prefix.renderer.materials.len(), m.sub_meshes().len())?;
        if m.sub_meshes()[0].ordinal() != 0
            || prefix.trailing_bytes != skin.renderer_trailing_bytes
            || prefix.bones.len() != m.bone_palette().len()
        {
            return Err(AppearanceError::Invalid(
                "Appearance prefix/trailing/palette/submesh counts changed".into(),
            ));
        }
        let nodes = &g.legacy().legacy().original.character.nodes;
        let palette: Vec<_> = m
            .bone_palette()
            .iter()
            .map(|&i| &nodes[i].transform)
            .collect();
        super::joins::validate_prefix(
            bundle,
            &mut r,
            &prefix,
            &bound,
            &nodes[skin.node].game_object,
            m.mesh(),
            &palette,
        )?;
        c.counters.owner_reader_calls += 1;
        let reference = r.resolve(key.0, prefix.renderer.materials[0], 21)?;
        reference_allowed(&reference)?;
        let material = if let Some(mat_key) = reference.key() {
            if let Some(&index) = mat_indices.get(&mat_key) {
                Some(index)
            } else {
                let expected = reference.identity().ok_or_else(|| {
                    AppearanceError::Invalid("Resolved material missing identity".into())
                })?;
                let (evidence, decoded) = r.read(mat_key, 21, Some(expected), |f, o| {
                    unity_rs_core::material::read_material(f, o, material::reader_limits())
                        .map_err(|e| AppearanceError::Invalid(e.to_string()))
                })?;
                c.counters.material_reader_calls += 1;
                // POST-reader admission precedes any shader/texture target resolution/hash.
                let payload = material::retain_material(decoded, &mut c.retained)?;
                if payload.path_id().to_string() != evidence.identity().path_id {
                    return Err(AppearanceError::Invalid(
                        "Material public reader pathID changed".into(),
                    ));
                }
                let shader = r.resolve(mat_key.0, payload.shader(), 48)?;
                reference_allowed(&shader)?;
                if let Some(target) = &shader.target
                    && !c.shaders.iter().any(|e| e.identity() == target.identity())
                {
                    charge_reference(&mut c, target, object_strings(target))?;
                    c.shaders.push(target.clone());
                }
                let mut textures = Vec::new();
                textures
                    .try_reserve_exact(payload.texture_environments().len())
                    .map_err(|e| AppearanceError::Budget(e.to_string()))?;
                for env in payload.texture_environments() {
                    let tr = r.resolve(mat_key.0, env.value().texture(), 28)?;
                    reference_allowed(&tr)?;
                    charge_reference(&mut c, &tr, ref_strings(&tr))?;
                    if let Some(target) = &tr.target
                        && !c.textures.iter().any(|e| e.identity() == target.identity())
                    {
                        charge_reference(&mut c, target, object_strings(target))?;
                        c.textures.push(target.clone());
                    }
                    textures.push(tr);
                    c.counters.texture_environment_occurrences += 1;
                }
                let index = c.materials.len();
                charge_reference(&mut c, &evidence, object_strings(&evidence))?;
                charge_reference(&mut c, &shader, ref_strings(&shader))?;
                c.materials.push(AppearanceMaterial {
                    evidence,
                    payload,
                    shader,
                    textures,
                });
                mat_indices.insert(mat_key, index);
                Some(index)
            }
        } else {
            None
        };
        charge_reference(&mut c, &reference, ref_strings(&reference))?;
        let strings = [m.renderer(), m.mesh()]
            .iter()
            .map(|i| (i.serialized_file.len() + i.path_id.len() + i.object_sha256.len()) as u64)
            .sum::<u64>()
            + (m.graph_fingerprint().len() + m.payload_fingerprint().len()) as u64;
        c.retained.charge_metadata(512 + strings, strings)?;
        c.counters.retained_reference_string_bytes += strings;
        c.bindings.push(RendererMaterialSlots {
            renderer: m.renderer().clone(),
            mesh: m.mesh().clone(),
            graph: m.graph_fingerprint().into(),
            geometry_payload: m.payload_fingerprint().into(),
            submesh_ordinal: 0,
            slot_ordinal: 0,
            reference,
            material,
            prefix_bytes: m.renderer().object_bytes - prefix.trailing_bytes,
            trailing_bytes: prefix.trailing_bytes,
            batching: AuthoredBatching {
                first_sub_mesh: prefix.renderer.static_batch_info.first_sub_mesh,
                sub_mesh_count: prefix.renderer.static_batch_info.sub_mesh_count,
                root: identity::RawPPtr {
                    file_id: prefix.renderer.static_batch_root.file_id,
                    path_id: prefix.renderer.static_batch_root.path_id,
                },
            },
        });
        c.counters.material_slot_occurrences += 1;
    }
    c.identity = r.counters();
    c.counters.old_geometry_numeric_bytes = g.counters().retained_numeric_bytes;
    verify_sources(g, root)?;
    Ok(c)
}
fn verify_sources(g: &geometry::CharacterGeometryImport, root: &Path) -> AppearanceResult<()> {
    let old = g.legacy().legacy();
    let mut sources: Vec<_> = old.original.character.sources.iter().collect();
    sources.push(
        &old.root_bones
            .layout
            .as_ref()
            .ok_or_else(|| {
                AppearanceError::Unsupported("Missing live source reference proof".into())
            })?
            .source,
    );
    for expected in sources {
        let after = crate::source_io::fingerprint(root, &expected.path, 128 * 1024 * 1024)
            .map_err(AppearanceError::Invalid)?;
        if after.bytes != expected.bytes || after.sha256 != expected.sha256 {
            return Err(AppearanceError::Invalid(
                "Appearance source changed before publication".into(),
            ));
        }
    }
    Ok(())
}
pub(in crate::bundle::character) fn finish(
    geometry: geometry::CharacterGeometryImport,
    capture: Capture,
) -> AppearanceResult<SourceCharacterAppearance> {
    let generation = fingerprint::appearance(
        geometry.legacy().graph_fingerprint(),
        geometry.payload_generation(),
        &capture.bindings,
        &capture.materials,
        &capture.textures,
        &capture.shaders,
    );
    let c012 = fingerprint::canonical(&geometry.report(), 2 * 1024 * 1024)?;
    let result = SourceCharacterAppearance {
        geometry,
        capture,
        generation,
        c012,
    };
    fingerprint::canonical(&result.report(), 2 * 1024 * 1024)?;
    Ok(result)
}

pub struct AppearanceReport<'a>(pub(super) &'a SourceCharacterAppearance);
impl Serialize for AppearanceReport<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let v = self.0;
        let c = &v.capture;
        let old = v.geometry.legacy().legacy();
        let mut s = serializer.serialize_struct("CharacterAppearanceReport", 20)?;
        s.serialize_field("schema", &1u32)?;
        s.serialize_field("context", "AuthoredPrefabDefaultBeforeHumanClothes")?;
        s.serialize_field("runtime_status", "RuntimeHumanClothesOverridePending")?;
        s.serialize_field("sources", &old.original.character.sources)?;
        s.serialize_field("reference", &old.root_bones.layout)?;
        s.serialize_field("sources_verified_unchanged", &true)?;
        s.serialize_field("graph_fingerprint", v.geometry.legacy().graph_fingerprint())?;
        s.serialize_field("c012_payload_generation", v.geometry.payload_generation())?;
        s.serialize_field("fingerprint", &v.generation)?;
        s.serialize_field("bindings", &BindingsView(&c.bindings))?;
        s.serialize_field("materials", &MaterialsView(&c.materials))?;
        s.serialize_field("texture_object_identities", &c.textures)?;
        s.serialize_field("shader_object_identities", &c.shaders)?;
        s.serialize_field("identity_counters", &c.identity)?;
        s.serialize_field("appearance_counters", &c.counters)?;
        s.serialize_field("reader_provenance",&ReaderProvenance{crate_version:"unity-rs-core=0.6.3",vcs:"bc6e2a78f60d93d6e21b9445171fb431dff18c30",renderer_rs_sha256:"b8a42af4cb783c3988842d7c8be72ef3080e2aa4f4b864a97c8a1a690aa7ce7d",material_rs_sha256:"ef493d70bc5d41ab0ab13dc09106dd5c875bebf3180c4d7a133871a06db66bac",texture_rs_sha256:"3d68a6d4a8e71fb04c86521dd7df2ec5150ca4c5b9e9948ebcf82d14504410ab",material_public_aggregate_array_cap:512,post_reader_texture_environment_cap:32,post_reader_shared_texture_reference_cap:64})?;
        s.serialize_field("retention_limits", &material::RetainLimits::default())?;
        s.serialize_field("retention", &c.retained.usage())?;
        s.serialize_field("c012_canonical", &v.c012)?;
        s.serialize_field("limitations",&[
            "AuthoredSlotsResolved/null/unresolved source facts do not authorize effective runtime appearance; HumanClothes replaces sharedMaterial",
            "SavedPrefixOnly public reader subset; trailing build-texture-stack bytes unparsed; m_DoubleSidedGI skipped internally and NotAdmitted",
            "TextureObjectIdentityOnly; encoded external payload/pixels/sampler/color-space NotRead/NotAdmitted; texture readers/decoders/resource opens0",
            "No defaults/property winner/white fallback/gamma/UV conversion/shader program/pass selection or original render parity",
            "New reader/material semantic/transient budgets separate from old C012 coexistence; logical sizes not allocator/RSS",
        ])?;
        s.end()
    }
}
#[derive(Serialize)]
struct ReaderProvenance {
    crate_version: &'static str,
    vcs: &'static str,
    renderer_rs_sha256: &'static str,
    material_rs_sha256: &'static str,
    texture_rs_sha256: &'static str,
    material_public_aggregate_array_cap: u64,
    post_reader_texture_environment_cap: u64,
    post_reader_shared_texture_reference_cap: u64,
}
struct BindingsView<'a>(&'a [RendererMaterialSlots]);
impl Serialize for BindingsView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            renderer: &'a CharacterIdentity,
            mesh: &'a CharacterIdentity,
            graph: &'a str,
            c012_mesh_payload: &'a str,
            submesh_ordinal: usize,
            slot_ordinal: usize,
            raw_reference: &'a ReferenceEvidence,
            material_index: Option<usize>,
            status: &'static str,
            prefix_bytes: u64,
            trailing_bytes: u64,
            batching: &'a AuthoredBatching,
        }
        let mut s = serializer.serialize_seq(Some(self.0.len()))?;
        for b in self.0 {
            s.serialize_element(&View {
                renderer: &b.renderer,
                mesh: &b.mesh,
                graph: &b.graph,
                c012_mesh_payload: &b.geometry_payload,
                submesh_ordinal: b.submesh_ordinal,
                slot_ordinal: b.slot_ordinal,
                raw_reference: &b.reference,
                material_index: b.material,
                status: if b.material.is_some() {
                    "AuthoredSlotsResolved"
                } else if b.reference.status == ReferenceStatus::AuthoredNull {
                    "AuthoredNull"
                } else {
                    "UnresolvedReference"
                },
                prefix_bytes: b.prefix_bytes,
                trailing_bytes: b.trailing_bytes,
                batching: &b.batching,
            })?;
        }
        s.end()
    }
}
struct MaterialsView<'a>(&'a [AppearanceMaterial]);
impl Serialize for MaterialsView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            object: &'a ObjectEvidence,
            name: &'a str,
            status: &'static str,
            prefix_fingerprint: &'a str,
            properties: PropertyNames<'a>,
            shader: &'a ReferenceEvidence,
            textures: &'a [ReferenceEvidence],
            trailing_bytes: u64,
            double_sided_gi: &'static str,
            summary: &'a material::MaterialPlan,
            legacy_keywords: &'a [String],
            valid_keywords: &'a [String],
            invalid_keywords: &'a [String],
            lightmap_flags: Option<u32>,
            enable_instancing_variants: Option<bool>,
            custom_render_queue: Option<i32>,
            tags: &'a [(String, String)],
            disabled_passes: &'a [String],
        }
        let mut s = serializer.serialize_seq(Some(self.0.len()))?;
        for m in self.0 {
            let p = &m.payload;
            s.serialize_element(&View {
                object: &m.evidence,
                name: p.name(),
                status: "SavedPrefixOnly",
                prefix_fingerprint: p.fingerprint(),
                properties: PropertyNames(p),
                shader: &m.shader,
                textures: &m.textures,
                trailing_bytes: p.trailing_bytes(),
                double_sided_gi: "NotAdmitted_public_reader_skips_alignment_byte",
                summary: p.plan(),
                legacy_keywords: p.legacy_shader_keywords(),
                valid_keywords: p.valid_keywords(),
                invalid_keywords: p.invalid_keywords(),
                lightmap_flags: p.lightmap_flags(),
                enable_instancing_variants: p.enable_instancing_variants(),
                custom_render_queue: p.custom_render_queue(),
                tags: p.string_tags(),
                disabled_passes: p.disabled_shader_passes(),
            })?;
        }
        s.end()
    }
}
struct PropertyNames<'a>(&'a material::SourceMaterial);
impl Serialize for PropertyNames<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Name<'a> {
            kind: &'static str,
            ordinal: usize,
            name: &'a str,
        }
        let m = self.0;
        let count = m.texture_environments().len()
            + m.integers().len()
            + m.floats().len()
            + m.colors().len();
        let mut s = serializer.serialize_seq(Some(count))?;
        for (i, p) in m.texture_environments().iter().enumerate() {
            s.serialize_element(&Name {
                kind: "texture_environment",
                ordinal: i,
                name: p.name(),
            })?;
        }
        for (i, p) in m.integers().iter().enumerate() {
            s.serialize_element(&Name {
                kind: "integer",
                ordinal: i,
                name: p.name(),
            })?;
        }
        for (i, p) in m.floats().iter().enumerate() {
            s.serialize_element(&Name {
                kind: "float32",
                ordinal: i,
                name: p.name(),
            })?;
        }
        for (i, p) in m.colors().iter().enumerate() {
            s.serialize_element(&Name {
                kind: "color4_float32",
                ordinal: i,
                name: p.name(),
            })?;
        }
        s.end()
    }
}
#[cfg(test)]
mod tests;
