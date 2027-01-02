//! CONTENT-013 immutable public-reader saved-prefix evidence, never effective
//! state. The caller must gate identity/context/SHA before read_material. Its
//! aggregate512 transient array cap is distinct from POST-READER32 texture-env
//! and shared64 occurrence admission below. No resource resolver is called here.
//! Pinned MIT unity-rs-core0.6.3 material.rs39..78/82..161/300..377.
use super::{AppearanceError, AppearanceResult};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::mem::size_of;
use unity_rs_core::{
    material::{Material, MaterialReadLimits},
    serialized::ObjectReference,
};

const DOMAIN: &[u8] = b"unturned-content013-public-material-saved-prefix-v1\0unity-rs-core=0.6.3\0";
const SCOPE: &str = "saved_prefix_only";
const GI_STATUS: &str = "not_exposed_by_public_reader_not_admitted";

pub fn reader_limits() -> MaterialReadLimits {
    MaterialReadLimits {
        maximum_object_bytes: 256 * 1024,
        maximum_string_bytes: 1024,
        maximum_total_string_bytes: 64 * 1024,
        maximum_array_elements: 512,
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct RetainLimits {
    pub maximum_materials: u64,
    pub maximum_properties: u64,
    pub maximum_texture_references: u64,
    pub maximum_string_bytes: u64,
    pub maximum_numeric_bytes: u64,
    pub maximum_metadata_bytes: u64,
}
impl Default for RetainLimits {
    fn default() -> Self {
        Self {
            maximum_materials: 8,
            maximum_properties: 4096,
            maximum_texture_references: 64,
            maximum_string_bytes: 256 * 1024,
            maximum_numeric_bytes: 1024 * 1024,
            maximum_metadata_bytes: 2 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RetainUsage {
    pub materials: u64,
    pub properties: u64,
    pub texture_references: u64,
    pub string_bytes: u64,
    pub numeric_bytes: u64,
    pub metadata_bytes: u64,
}
#[derive(Debug, Default)]
pub struct RetainBudget {
    limits: RetainLimits,
    usage: RetainUsage,
}
impl RetainBudget {
    pub fn new(limits: RetainLimits) -> AppearanceResult<Self> {
        let hard = RetainLimits::default();
        for (limit, cap) in [
            (limits.maximum_materials, hard.maximum_materials),
            (limits.maximum_properties, hard.maximum_properties),
            (
                limits.maximum_texture_references,
                hard.maximum_texture_references,
            ),
            (limits.maximum_string_bytes, hard.maximum_string_bytes),
            (limits.maximum_numeric_bytes, hard.maximum_numeric_bytes),
            (limits.maximum_metadata_bytes, hard.maximum_metadata_bytes),
        ] {
            if limit == 0 || limit > cap {
                return Err(budget("Invalid/excessive saved-material retention limits"));
            }
        }
        Ok(Self {
            limits,
            usage: RetainUsage::default(),
        })
    }
    pub fn usage(&self) -> RetainUsage {
        self.usage
    }
    /// Additional owned resolver/report metadata. `bytes` includes its string
    /// storage; strings also have their own shared cap. No numeric payload copy.
    pub fn charge_metadata(&mut self, bytes: u64, strings: u64) -> AppearanceResult<()> {
        self.charge(RetainUsage {
            metadata_bytes: bytes,
            string_bytes: strings,
            ..RetainUsage::default()
        })
    }
    fn charge(&mut self, delta: RetainUsage) -> AppearanceResult<()> {
        let next = RetainUsage {
            materials: capped(
                self.usage.materials,
                delta.materials,
                self.limits.maximum_materials,
                "materials",
            )?,
            properties: capped(
                self.usage.properties,
                delta.properties,
                self.limits.maximum_properties,
                "properties",
            )?,
            texture_references: capped(
                self.usage.texture_references,
                delta.texture_references,
                self.limits.maximum_texture_references,
                "texture references",
            )?,
            string_bytes: capped(
                self.usage.string_bytes,
                delta.string_bytes,
                self.limits.maximum_string_bytes,
                "strings",
            )?,
            numeric_bytes: capped(
                self.usage.numeric_bytes,
                delta.numeric_bytes,
                self.limits.maximum_numeric_bytes,
                "numeric representation",
            )?,
            metadata_bytes: capped(
                self.usage.metadata_bytes,
                delta.metadata_bytes,
                self.limits.maximum_metadata_bytes,
                "logical metadata",
            )?,
        };
        self.usage = next;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MaterialCounts {
    pub texture_environments: u64,
    pub integers: u64,
    pub floats: u64,
    pub colors: u64,
    pub legacy_keywords: u64,
    pub valid_keywords: u64,
    pub invalid_keywords: u64,
    pub tags: u64,
    pub disabled_passes: u64,
    pub aggregate_array_elements: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MaterialPlan {
    pub counts: MaterialCounts,
    pub source_string_bytes: u64,
    pub usage: RetainUsage,
    pub scope: &'static str,
    pub double_sided_gi_status: &'static str,
}

/// No public constructor/mutable getter/Serialize/Deserialize/full Clone.
#[derive(PartialEq, Eq)]
pub struct SourceProperty<T> {
    name: String,
    value: T,
}
impl<T> SourceProperty<T> {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn value(&self) -> &T {
        &self.value
    }
}
#[derive(PartialEq, Eq)]
pub struct SourceTextureEnvironment {
    texture: ObjectReference,
    scale_bits: [u32; 2],
    offset_bits: [u32; 2],
}
impl SourceTextureEnvironment {
    pub fn texture(&self) -> ObjectReference {
        self.texture
    }
    pub fn scale_bits(&self) -> &[u32; 2] {
        &self.scale_bits
    }
    pub fn offset_bits(&self) -> &[u32; 2] {
        &self.offset_bits
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyKind {
    TextureEnvironment,
    Integer,
    Float,
    Color,
}
#[derive(Clone, Copy, Debug)]
pub struct PropertyNameRef<'a> {
    pub kind: PropertyKind,
    pub ordinal: usize,
    pub name: &'a str,
}

#[derive(PartialEq, Eq)]
pub struct SourceMaterial {
    path_id: i64,
    name: String,
    shader: ObjectReference,
    legacy_shader_keywords: Vec<String>,
    valid_keywords: Vec<String>,
    invalid_keywords: Vec<String>,
    lightmap_flags: Option<u32>,
    enable_instancing_variants: Option<bool>,
    custom_render_queue: Option<i32>,
    string_tags: Vec<(String, String)>,
    disabled_shader_passes: Vec<String>,
    texture_environments: Vec<SourceProperty<SourceTextureEnvironment>>,
    integers: Vec<SourceProperty<i32>>,
    floats: Vec<SourceProperty<u32>>,
    colors: Vec<SourceProperty<[u32; 4]>>,
    trailing_bytes: u64,
    fingerprint: String,
    plan: MaterialPlan,
}
impl SourceMaterial {
    pub fn path_id(&self) -> i64 {
        self.path_id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn shader(&self) -> ObjectReference {
        self.shader
    }
    pub fn legacy_shader_keywords(&self) -> &[String] {
        &self.legacy_shader_keywords
    }
    pub fn valid_keywords(&self) -> &[String] {
        &self.valid_keywords
    }
    pub fn invalid_keywords(&self) -> &[String] {
        &self.invalid_keywords
    }
    pub fn lightmap_flags(&self) -> Option<u32> {
        self.lightmap_flags
    }
    pub fn enable_instancing_variants(&self) -> Option<bool> {
        self.enable_instancing_variants
    }
    pub fn custom_render_queue(&self) -> Option<i32> {
        self.custom_render_queue
    }
    pub fn string_tags(&self) -> &[(String, String)] {
        &self.string_tags
    }
    pub fn disabled_shader_passes(&self) -> &[String] {
        &self.disabled_shader_passes
    }
    pub fn texture_environments(&self) -> &[SourceProperty<SourceTextureEnvironment>] {
        &self.texture_environments
    }
    pub fn integers(&self) -> &[SourceProperty<i32>] {
        &self.integers
    }
    pub fn floats(&self) -> &[SourceProperty<u32>] {
        &self.floats
    }
    pub fn colors(&self) -> &[SourceProperty<[u32; 4]>] {
        &self.colors
    }
    pub fn trailing_bytes(&self) -> u64 {
        self.trailing_bytes
    }
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
    pub fn plan(&self) -> &MaterialPlan {
        &self.plan
    }
    pub fn numeric_bytes(&self) -> u64 {
        self.plan.usage.numeric_bytes
    }
    pub fn scope(&self) -> &'static str {
        SCOPE
    }
    pub fn double_sided_gi_status(&self) -> &'static str {
        GI_STATUS
    }
    /// Each source list stays ordered and distinct. This iterator frames kinds
    /// in the reader's saved-sheet order, without inventing property precedence.
    pub fn property_names(&self) -> impl Iterator<Item = PropertyNameRef<'_>> {
        self.texture_environments
            .iter()
            .enumerate()
            .map(|(ordinal, p)| PropertyNameRef {
                kind: PropertyKind::TextureEnvironment,
                ordinal,
                name: p.name(),
            })
            .chain(
                self.integers
                    .iter()
                    .enumerate()
                    .map(|(ordinal, p)| PropertyNameRef {
                        kind: PropertyKind::Integer,
                        ordinal,
                        name: p.name(),
                    }),
            )
            .chain(
                self.floats
                    .iter()
                    .enumerate()
                    .map(|(ordinal, p)| PropertyNameRef {
                        kind: PropertyKind::Float,
                        ordinal,
                        name: p.name(),
                    }),
            )
            .chain(
                self.colors
                    .iter()
                    .enumerate()
                    .map(|(ordinal, p)| PropertyNameRef {
                        kind: PropertyKind::Color,
                        ordinal,
                        name: p.name(),
                    }),
            )
    }
}
impl std::fmt::Debug for SourceMaterial {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("SourceMaterial")
            .field("path_id", &self.path_id)
            .field("name", &self.name)
            .field("fingerprint", &self.fingerprint)
            .field("plan", &self.plan)
            .finish_non_exhaustive()
    }
}

pub fn validate_material(material: &Material) -> AppearanceResult<MaterialPlan> {
    let p = &material.saved_properties;
    let mut counts = MaterialCounts {
        texture_environments: p.texture_environments.len() as u64,
        integers: p.integers.len() as u64,
        floats: p.floats.len() as u64,
        colors: p.colors.len() as u64,
        legacy_keywords: material.legacy_shader_keywords.len() as u64,
        valid_keywords: material.valid_keywords.len() as u64,
        invalid_keywords: material.invalid_keywords.len() as u64,
        tags: material.string_tags.len() as u64,
        disabled_passes: material.disabled_shader_passes.len() as u64,
        aggregate_array_elements: 0,
    };
    // PUBLIC transient parse allows aggregate512. No invented64-per-kind cap:
    // the separate32 texture-env limit is checked only after that public read.
    for count in [
        counts.texture_environments,
        counts.integers,
        counts.floats,
        counts.colors,
        counts.legacy_keywords,
        counts.valid_keywords,
        counts.invalid_keywords,
        counts.tags,
        counts.disabled_passes,
    ] {
        counts.aggregate_array_elements = capped(
            counts.aggregate_array_elements,
            count,
            512,
            "post-reader aggregate array elements",
        )?;
    }
    if counts.texture_environments > 32 {
        return Err(budget(
            "Post-reader texture environment count exceeds32 before retention/reference work",
        ));
    }
    let mut strings = 0_u64;
    check_string(&material.name, &mut strings)?;
    for list in [
        &material.legacy_shader_keywords,
        &material.valid_keywords,
        &material.invalid_keywords,
        &material.disabled_shader_passes,
    ] {
        for value in list {
            check_string(value, &mut strings)?;
        }
    }
    for (name, value) in &material.string_tags {
        check_string(name, &mut strings)?;
        check_string(value, &mut strings)?;
    }
    for property in &p.texture_environments {
        check_string(&property.name, &mut strings)?;
        finite(&property.value.scale, "texture scale")?;
        finite(&property.value.offset, "texture offset")?;
    }
    for property in &p.integers {
        check_string(&property.name, &mut strings)?;
    }
    for property in &p.floats {
        check_string(&property.name, &mut strings)?;
        finite(&[property.value], "float property")?;
    }
    for property in &p.colors {
        check_string(&property.name, &mut strings)?;
        finite(&property.value, "color property")?;
    }
    let properties = add(
        add(counts.texture_environments, counts.integers)?,
        add(counts.floats, counts.colors)?,
    )?;
    // Logical fixed-width scalar representation (NOT allocator/RSS): pathID8,
    // shaderPPtr12,trailingCount8, three option-presence tags and their values;
    // each texture PPtr12+UV bits16, int/float4, color16. Framing/order indices
    // are implicit in the owned lists and have no extra per-record allocation.
    let mut numeric = 31_u64;
    numeric = add(
        numeric,
        if material.lightmap_flags.is_some() {
            4
        } else {
            0
        },
    )?;
    numeric = add(
        numeric,
        u64::from(material.enable_instancing_variants.is_some()),
    )?;
    numeric = add(
        numeric,
        if material.custom_render_queue.is_some() {
            4
        } else {
            0
        },
    )?;
    for (count, width) in [
        (counts.texture_environments, 28),
        (counts.integers, 4),
        (counts.floats, 4),
        (counts.colors, 16),
    ] {
        numeric = add(numeric, mul(count, width)?)?;
    }
    let retained_strings = add(strings, 64)?; // Owned saved-prefix fingerprint.
    // Conservative logical owned-record accounting, separate from scalar cap.
    // It includes slot padding/headers and strings, and overlaps embedded values;
    // do not add these counters to claim a process memory/RSS measurement.
    let mut metadata = add(size_of::<SourceMaterial>() as u64, retained_strings)?;
    for (count, width) in [
        (
            counts.texture_environments,
            size_of::<SourceProperty<SourceTextureEnvironment>>(),
        ),
        (counts.integers, size_of::<SourceProperty<i32>>()),
        (counts.floats, size_of::<SourceProperty<u32>>()),
        (counts.colors, size_of::<SourceProperty<[u32; 4]>>()),
        (counts.legacy_keywords, size_of::<String>()),
        (counts.valid_keywords, size_of::<String>()),
        (counts.invalid_keywords, size_of::<String>()),
        (counts.disabled_passes, size_of::<String>()),
        (counts.tags, size_of::<(String, String)>()),
    ] {
        metadata = add(metadata, mul(count, width as u64)?)?;
    }
    Ok(MaterialPlan {
        counts,
        source_string_bytes: strings,
        usage: RetainUsage {
            materials: 1,
            properties,
            texture_references: counts.texture_environments,
            string_bytes: retained_strings,
            numeric_bytes: numeric,
            metadata_bytes: metadata,
        },
        scope: SCOPE,
        double_sided_gi_status: GI_STATUS,
    })
}
pub fn retain_material(
    material: Material,
    budget: &mut RetainBudget,
) -> AppearanceResult<SourceMaterial> {
    retain_with(material, budget, transfer)
}
fn retain_with<T>(
    material: Material,
    budget: &mut RetainBudget,
    retain: impl FnOnce(Material, MaterialPlan) -> AppearanceResult<T>,
) -> AppearanceResult<T> {
    let plan = validate_material(&material)?;
    budget.charge(plan.usage)?; // All shared prospective totals before ownership/copy.
    retain(material, plan)
}
fn transfer(material: Material, plan: MaterialPlan) -> AppearanceResult<SourceMaterial> {
    let mut textures = reserve(material.saved_properties.texture_environments.len())?;
    let mut integers = reserve(material.saved_properties.integers.len())?;
    let mut floats = reserve(material.saved_properties.floats.len())?;
    let mut colors = reserve(material.saved_properties.colors.len())?;
    for p in material.saved_properties.texture_environments {
        textures.push(SourceProperty {
            name: p.name,
            value: SourceTextureEnvironment {
                texture: p.value.texture,
                scale_bits: p.value.scale.map(f32::to_bits),
                offset_bits: p.value.offset.map(f32::to_bits),
            },
        });
    }
    for p in material.saved_properties.integers {
        integers.push(SourceProperty {
            name: p.name,
            value: p.value,
        });
    }
    for p in material.saved_properties.floats {
        floats.push(SourceProperty {
            name: p.name,
            value: p.value.to_bits(),
        });
    }
    for p in material.saved_properties.colors {
        colors.push(SourceProperty {
            name: p.name,
            value: p.value.map(f32::to_bits),
        });
    }
    let mut retained = SourceMaterial {
        path_id: material.path_id,
        name: material.name,
        shader: material.shader,
        legacy_shader_keywords: material.legacy_shader_keywords,
        valid_keywords: material.valid_keywords,
        invalid_keywords: material.invalid_keywords,
        lightmap_flags: material.lightmap_flags,
        enable_instancing_variants: material.enable_instancing_variants,
        custom_render_queue: material.custom_render_queue,
        string_tags: material.string_tags,
        disabled_shader_passes: material.disabled_shader_passes,
        texture_environments: textures,
        integers,
        floats,
        colors,
        trailing_bytes: material.trailing_bytes,
        fingerprint: String::new(),
        plan,
    };
    retained.fingerprint = hex(&payload_digest(&retained));
    Ok(retained)
}
fn check_string(value: &str, total: &mut u64) -> AppearanceResult<()> {
    if value.len() > 1024 {
        return Err(budget("Post-reader decoded material string exceeds1KiB"));
    }
    if value.contains('\u{fffd}') {
        return Err(AppearanceError::Unsupported("Material public-reader string contains replacement U+FFFD; exact source-name admission unavailable".into()));
    }
    *total = capped(
        *total,
        value.len() as u64,
        64 * 1024,
        "post-reader per-material source strings",
    )?;
    Ok(())
}
fn finite(values: &[f32], field: &str) -> AppearanceResult<()> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(AppearanceError::Invalid(format!(
            "Nonfinite saved {field}; no clamp/default/serde-null substitution"
        )));
    }
    Ok(())
}
fn reserve<T>(count: usize) -> AppearanceResult<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(count)
        .map_err(|e| budget(&format!("Cannot reserve bounded saved-prefix records: {e}")))?;
    Ok(values)
}
fn add(a: u64, b: u64) -> AppearanceResult<u64> {
    a.checked_add(b)
        .ok_or_else(|| budget("Saved-prefix checked sum overflow"))
}
fn mul(a: u64, b: u64) -> AppearanceResult<u64> {
    a.checked_mul(b)
        .ok_or_else(|| budget("Saved-prefix checked product overflow"))
}
fn budget(message: &str) -> AppearanceError {
    AppearanceError::Budget(message.into())
}
fn capped(old: u64, delta: u64, cap: u64, field: &str) -> AppearanceResult<u64> {
    old.checked_add(delta).filter(|n| *n <= cap).ok_or_else(|| {
        budget(&format!(
            "Saved-material shared {field} cap/overflow before retention/reference work"
        ))
    })
}

fn text(hash: &mut Sha256, value: &str) {
    hash.update((value.len() as u64).to_le_bytes());
    hash.update(value.as_bytes());
}
fn pointer(hash: &mut Sha256, value: ObjectReference) {
    hash.update(value.file_id.to_le_bytes());
    hash.update(value.path_id.to_le_bytes());
}
fn strings(hash: &mut Sha256, values: &[String]) {
    hash.update((values.len() as u64).to_le_bytes());
    for (ordinal, value) in values.iter().enumerate() {
        hash.update((ordinal as u64).to_le_bytes());
        text(hash, value);
    }
}
fn group(hash: &mut Sha256, tag: u8, count: usize) {
    hash.update([tag]);
    hash.update((count as u64).to_le_bytes());
}
fn property(hash: &mut Sha256, ordinal: usize, name: &str) {
    hash.update((ordinal as u64).to_le_bytes());
    text(hash, name);
}
// V1 framing: domain,pathIDi64LE,name(u64byteLen+UTF8),shader(i32LE+i64LE);
// legacy/valid/invalid keyword lists(u64count,[u64ordinal+text]); each optional
// flags/instancing/queue uses u8presence then u32/u8/i32 value; tags(count,
// ordinal+text+text), disabled-pass string list; saved groups TEX1/INT2/FLOAT3/
// COLOR4 each u8kind+u64count,[u64ordinal+text+fixed-width known value]. TEX:
// PPtr then scale2/offset2 u32LE float bits; other values i32/u32/4xu32LE.
// Finally trailingCountu64LE+framed scope/GIstatus. Unknown skipped GI byte and
// tail CONTENT are intentionally absent; full object SHA is the caller's domain.
fn payload_digest(material: &SourceMaterial) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(material.path_id.to_le_bytes());
    text(&mut hash, &material.name);
    pointer(&mut hash, material.shader);
    strings(&mut hash, &material.legacy_shader_keywords);
    strings(&mut hash, &material.valid_keywords);
    strings(&mut hash, &material.invalid_keywords);
    hash.update([u8::from(material.lightmap_flags.is_some())]);
    if let Some(value) = material.lightmap_flags {
        hash.update(value.to_le_bytes());
    }
    hash.update([u8::from(material.enable_instancing_variants.is_some())]);
    if let Some(value) = material.enable_instancing_variants {
        hash.update([u8::from(value)]);
    }
    hash.update([u8::from(material.custom_render_queue.is_some())]);
    if let Some(value) = material.custom_render_queue {
        hash.update(value.to_le_bytes());
    }
    hash.update((material.string_tags.len() as u64).to_le_bytes());
    for (ordinal, (name, value)) in material.string_tags.iter().enumerate() {
        property(&mut hash, ordinal, name);
        text(&mut hash, value);
    }
    strings(&mut hash, &material.disabled_shader_passes);
    group(&mut hash, 1, material.texture_environments.len());
    for (ordinal, p) in material.texture_environments.iter().enumerate() {
        property(&mut hash, ordinal, &p.name);
        pointer(&mut hash, p.value.texture);
        for value in p.value.scale_bits.iter().chain(&p.value.offset_bits) {
            hash.update(value.to_le_bytes());
        }
    }
    group(&mut hash, 2, material.integers.len());
    for (ordinal, p) in material.integers.iter().enumerate() {
        property(&mut hash, ordinal, &p.name);
        hash.update(p.value.to_le_bytes());
    }
    group(&mut hash, 3, material.floats.len());
    for (ordinal, p) in material.floats.iter().enumerate() {
        property(&mut hash, ordinal, &p.name);
        hash.update(p.value.to_le_bytes());
    }
    group(&mut hash, 4, material.colors.len());
    for (ordinal, p) in material.colors.iter().enumerate() {
        property(&mut hash, ordinal, &p.name);
        for value in p.value {
            hash.update(value.to_le_bytes());
        }
    }
    hash.update(material.trailing_bytes.to_le_bytes());
    text(&mut hash, SCOPE);
    text(&mut hash, GI_STATUS);
    hash.finalize().into()
}
fn hex(digest: &[u8; 32]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut result = String::with_capacity(64);
    for byte in digest {
        result.push(char::from(DIGITS[usize::from(byte >> 4)]));
        result.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    result
}

#[cfg(test)]
pub(crate) mod tests;
