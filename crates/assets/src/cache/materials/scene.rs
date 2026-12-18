//! Validated, bounded material inputs alongside the legacy baked preview cache.
//! This is an offline contract, not a claim that a shader is executable/parity-tested.

use super::codec::BudgetWriter;
use super::resources::{
    DecodedTexture, LightingInput, MAX_DECODED_TEXTURE_BYTES, TextureInput, TextureUse, text,
};
use super::semantics::{MaterialInput, Resolution};
use super::vertices::{MaterialPrimitive, PrimitiveInput};
use super::{MaterialError, MaterialResult, SourceObjectId, TextureRef, lowercase_hex, require};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: &str = "native-material-scene";
pub const SCHEMA: u32 = 1;
pub const MAX_JSON_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_RECORDS: usize = 4096;
pub const MAX_TEXTURE_USES: usize = 65536;
pub const MAX_TOTAL_VERTICES: usize = 220000;
pub const MAX_TOTAL_INDICES: usize = 660000;
pub const MAX_GEOMETRY_BYTES: usize = 64 * 1024 * 1024;

/// Version and rights statements are supplied by the importer, not verified here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub sdk_revision: String,
    pub source_version: String,
    pub rights_status: String,
}

/// Untrusted construction/parser inputs. Only MaterialScene::new validates links.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneInput {
    pub provenance: Provenance,
    #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_RECORDS>")]
    pub shaders: Vec<SourceObjectId>,
    #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_RECORDS>")]
    pub textures: Vec<TextureInput>,
    #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_RECORDS>")]
    pub materials: Vec<MaterialInput>,
    #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_TEXTURE_USES>")]
    pub texture_uses: Vec<TextureUse>,
    #[serde(deserialize_with = "super::codec::bounded::<_, _, MAX_RECORDS>")]
    pub primitives: Vec<PrimitiveInput>,
    pub lighting: LightingInput,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct SceneData {
    provenance: Provenance,
    shaders: Vec<SourceObjectId>,
    textures: Vec<TextureInput>,
    materials: Vec<MaterialInput>,
    texture_uses: Vec<TextureUse>,
    primitives: Vec<MaterialPrimitive>,
    lighting: LightingInput,
}

/// Immutable after validation. No Deserialize implementation bypasses new().
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MaterialScene {
    format: &'static str,
    schema: u32,
    scene: SceneData,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneWire {
    format: String,
    schema: u32,
    scene: SceneInput,
}

/// No automatic conversion from a baked RGB preview into authored shading data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputFormat {
    LegacyBakedPreviewNeedsReimport,
    MaterialScene,
}

pub fn inspect_format(bytes: &[u8]) -> MaterialResult<InputFormat> {
    require(
        bytes.len() <= MAX_JSON_BYTES,
        "material scene JSON exceeds 64 MiB",
    )?;
    #[derive(Deserialize)]
    struct Probe {
        schema: u32,
        format: Option<String>,
    }
    let probe: Probe = serde_json::from_slice(bytes)?;
    match (probe.format.as_deref(), probe.schema) {
        (None, 2) => Ok(InputFormat::LegacyBakedPreviewNeedsReimport),
        (Some(FORMAT), SCHEMA) => Ok(InputFormat::MaterialScene),
        _ => Err(MaterialError(
            "unsupported material scene format/version".into(),
        )),
    }
}

impl MaterialScene {
    pub fn new(mut input: SceneInput) -> MaterialResult<Self> {
        require(
            lowercase_hex(&input.provenance.sdk_revision, 40),
            "invalid pinned SDK revision",
        )?;
        text(&input.provenance.source_version, 1024)?;
        text(&input.provenance.rights_status, 1024)?;
        for size in [
            input.shaders.len(),
            input.textures.len(),
            input.materials.len(),
            input.primitives.len(),
        ] {
            require(size <= MAX_RECORDS, "material scene record budget exceeded")?;
        }
        require(
            input.texture_uses.len() <= MAX_TEXTURE_USES,
            "texture use budget exceeded",
        )?;
        input.lighting.validate()?;
        input.lighting.normalize();
        input.shaders.sort_unstable();
        require(
            input.shaders.windows(2).all(|pair| pair[0] != pair[1]),
            "duplicate shader identity",
        )?;
        input
            .textures
            .sort_unstable_by(|a, b| a.source_texture.cmp(&b.source_texture));
        let mut texture_bytes = 0;
        for texture in &mut input.textures {
            texture.validate()?;
            texture.normalize();
            add(
                &mut texture_bytes,
                texture.retained_bytes(),
                MAX_DECODED_TEXTURE_BYTES,
                "aggregate decoded texture budget exceeded",
            )?;
        }
        let texture_registry: BTreeMap<_, _> = input
            .textures
            .iter()
            .map(|t| (&t.source_texture, t))
            .collect();
        require(
            texture_registry.len() == input.textures.len(),
            "duplicate texture identity",
        )?;
        let mut binding_count = 0;
        for material in &mut input.materials {
            material.validate()?;
            material.normalize();
            if let Some(shader) = material.shader.resolved_key() {
                require(
                    input.shaders.binary_search(shader).is_ok(),
                    "resolved shader absent from registry",
                )?;
            }
            add(
                &mut binding_count,
                material.bindings.len(),
                MAX_TEXTURE_USES,
                "aggregate texture binding budget exceeded",
            )?;
            for binding in &material.bindings {
                if let TextureRef::Resolved { key } = binding.texture() {
                    require(
                        texture_registry.contains_key(key),
                        "resolved texture absent from registry",
                    )?;
                }
            }
        }
        input
            .materials
            .sort_unstable_by(|a, b| a.source_material.cmp(&b.source_material));
        let material_registry: BTreeMap<_, _> = input
            .materials
            .iter()
            .map(|m| (&m.source_material, m))
            .collect();
        require(
            material_registry.len() == input.materials.len(),
            "duplicate material identity",
        )?;
        require(
            input.shaders.iter().all(|id| {
                !texture_registry.contains_key(id) && !material_registry.contains_key(id)
            }) && texture_registry
                .keys()
                .all(|id| !material_registry.contains_key(*id)),
            "one source object declared as multiple resource kinds",
        )?;
        require(
            binding_count == input.texture_uses.len(),
            "every authored texture slot needs an explicit interpretation or pending reason",
        )?;
        input.texture_uses.sort_unstable_by(|a, b| {
            (&a.material, a.source_slot).cmp(&(&b.material, b.source_slot))
        });
        let mut use_keys = BTreeSet::new();
        let mut uses_by_material: BTreeMap<&SourceObjectId, Vec<&TextureUse>> = BTreeMap::new();
        for texture_use in &mut input.texture_uses {
            if let Resolution::Resolved { value, .. } = &mut texture_use.interpretation {
                super::resources::zero(&mut value.sampler.mip_bias);
            }
            require(
                use_keys.insert((&texture_use.material, texture_use.source_slot)),
                "duplicate texture use ordinal",
            )?;
            let material = material_registry
                .get(&texture_use.material)
                .ok_or_else(|| MaterialError("texture use references missing material".into()))?;
            let binding = material
                .bindings
                .iter()
                .find(|b| b.source_slot() == texture_use.source_slot)
                .ok_or_else(|| {
                    MaterialError("texture use references missing authored slot".into())
                })?;
            texture_use
                .interpretation
                .validate_with(|value| value.validate())?;
            if let Resolution::Resolved { .. } = &texture_use.interpretation {
                require(
                    matches!(binding.texture(), TextureRef::Resolved { .. }),
                    "effective sampling requires a resolved authored texture; null/defaults remain pending",
                )?;
            }
            uses_by_material
                .entry(&texture_use.material)
                .or_default()
                .push(texture_use);
        }
        let mut primitive_ids = BTreeSet::new();
        let mut vertices = 0;
        let mut indices = 0;
        let mut geometry_bytes = 0;
        let mut primitives = Vec::with_capacity(input.primitives.len());
        for raw in input.primitives {
            let primitive = MaterialPrimitive::new(raw)?;
            require(
                primitive_ids.insert(primitive.primitive_id().to_owned()),
                "duplicate primitive ID",
            )?;
            require(
                material_registry.contains_key(primitive.material()),
                "primitive references missing material",
            )?;
            require(
                !material_registry.contains_key(primitive.mesh())
                    && !texture_registry.contains_key(primitive.mesh())
                    && input.shaders.binary_search(primitive.mesh()).is_err(),
                "mesh identity conflicts with another resource kind",
            )?;
            add(
                &mut vertices,
                primitive.vertex_count(),
                MAX_TOTAL_VERTICES,
                "aggregate vertex budget exceeded",
            )?;
            add(
                &mut indices,
                primitive.index_count(),
                MAX_TOTAL_INDICES,
                "aggregate index budget exceeded",
            )?;
            add(
                &mut geometry_bytes,
                primitive.retained_bytes()?,
                MAX_GEOMETRY_BYTES,
                "aggregate geometry capacity budget exceeded",
            )?;
            if let Some(uses) = uses_by_material.get(primitive.material()) {
                for use_ in uses {
                    if let Resolution::Resolved { value, .. } = &use_.interpretation {
                        require(
                            primitive
                                .input()
                                .vertices
                                .uv_channels
                                .iter()
                                .any(|uv| uv.channel == value.uv_channel && uv.dimension >= 2),
                            "effective 2D sampling references absent or narrow UV channel",
                        )?;
                    }
                }
            }
            primitives.push(primitive);
        }
        // Registries canonicalize; primitive/draw order is deliberately retained.
        let document = Self {
            format: FORMAT,
            schema: SCHEMA,
            scene: SceneData {
                provenance: input.provenance,
                shaders: input.shaders,
                textures: input.textures,
                materials: input.materials,
                texture_uses: input.texture_uses,
                primitives,
                lighting: input.lighting,
            },
        };
        // Enforce wire-size budget without allocating a second copy of geometry.
        serde_json::to_writer(
            BudgetWriter::new(std::io::sink(), MAX_JSON_BYTES),
            &document,
        )?;
        Ok(document)
    }
    pub fn from_json(bytes: &[u8]) -> MaterialResult<Self> {
        require(
            inspect_format(bytes)? == InputFormat::MaterialScene,
            "legacy schema2 is baked preview; reimport authored mesh/material inputs before lighting",
        )?;
        let wire: SceneWire = serde_json::from_slice(bytes)?;
        require(
            wire.format == FORMAT && wire.schema == SCHEMA,
            "unsupported material scene format/version",
        )?;
        Self::new(wire.scene)
    }
    /// Bounded persistence API. General Serialize has no output byte guarantee.
    pub fn to_canonical_json(&self) -> MaterialResult<Vec<u8>> {
        let mut output = BudgetWriter::new(Vec::new(), MAX_JSON_BYTES);
        serde_json::to_writer(&mut output, self)?;
        Ok(output.inner)
    }
    pub fn provenance(&self) -> &Provenance {
        &self.scene.provenance
    }
    pub fn shaders(&self) -> &[SourceObjectId] {
        &self.scene.shaders
    }
    pub fn textures(&self) -> &[TextureInput] {
        &self.scene.textures
    }
    pub fn materials(&self) -> &[MaterialInput] {
        &self.scene.materials
    }
    pub fn texture_uses(&self) -> &[TextureUse] {
        &self.scene.texture_uses
    }
    pub fn primitives(&self) -> &[MaterialPrimitive] {
        &self.scene.primitives
    }
    pub fn lighting(&self) -> &LightingInput {
        &self.scene.lighting
    }
    pub fn decoded_texture_count(&self) -> usize {
        self.scene
            .textures
            .iter()
            .filter(|t| matches!(t.decoded, DecodedTexture::Rgba8 { .. }))
            .count()
    }
}
fn add(total: &mut usize, amount: usize, limit: usize, message: &str) -> MaterialResult<()> {
    *total = total
        .checked_add(amount)
        .ok_or_else(|| MaterialError(message.into()))?;
    require(*total <= limit, message)
}

#[cfg(test)]
mod tests;
