//! Executable synthetic template, not an adapter for source shaders or baked RGB.
//! The shared MaterialScene remains the sole input DTO. These private structures
//! are a bounded GPU upload/draw plan, with borrowed decoded source bytes.
use super::{
    DeviceContext, Result, TextureEncoding, Textures,
    lighting::{LIGHT_BYTES, LightData, LightGpu, LightRecord},
    textures,
};
use ash::vk;
use native_assets::cache::materials::{
    TextureRef,
    resources::*,
    scene::MaterialScene,
    semantics::*,
    vertices::{DirectionNormalization, VertexSpace},
};
use std::{fmt, mem, ptr};

/// Successful explicit memory-allocation count and requested allocation bytes.
/// These are not logical payload, physical residency or driver overhead.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct AllocationUsage {
    pub allocations: u32,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AllocationAccountingError {
    AccountingInvariant,
    AllocationCountOverflow,
    AllocationBytesOverflow,
}
impl fmt::Display for AllocationAccountingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AccountingInvariant => {
                "GPU016 allocation accounting requires null/zero or live/positive bytes"
            }
            Self::AllocationCountOverflow => "GPU016 memory allocation count overflow",
            Self::AllocationBytesOverflow => "GPU016 memory allocation byte sum overflow",
        })
    }
}
impl std::error::Error for AllocationAccountingError {}

impl AllocationUsage {
    pub(crate) fn from_live_parts(
        is_live: bool,
        bytes: u64,
    ) -> std::result::Result<Self, AllocationAccountingError> {
        let usage = Self {
            allocations: u32::from(is_live),
            bytes,
        };
        usage.validate()?;
        Ok(usage)
    }
    fn validate(self) -> std::result::Result<(), AllocationAccountingError> {
        if (self.allocations == 0) != (self.bytes == 0) {
            return Err(AllocationAccountingError::AccountingInvariant);
        }
        Ok(())
    }
    pub(crate) fn checked_add(
        self,
        other: Self,
    ) -> std::result::Result<Self, AllocationAccountingError> {
        self.validate()?;
        other.validate()?;
        Ok(Self {
            allocations: self
                .allocations
                .checked_add(other.allocations)
                .ok_or(AllocationAccountingError::AllocationCountOverflow)?,
            bytes: self
                .bytes
                .checked_add(other.bytes)
                .ok_or(AllocationAccountingError::AllocationBytesOverflow)?,
        })
    }
}

/// Material owners only. Renderer main/depth/readback/legacy texture and
/// character allocations remain outside both resident and tracked categories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct MaterialAllocationSummary {
    pub geometry: AllocationUsage,
    pub texture_images: AllocationUsage,
    pub light_uniform: AllocationUsage,
    pub retained_staging: AllocationUsage,
    pub resident_material: AllocationUsage,
    pub tracked_material: AllocationUsage,
}
impl MaterialAllocationSummary {
    pub(crate) fn from_categories(
        geometry: AllocationUsage,
        texture_images: AllocationUsage,
        light_uniform: AllocationUsage,
        retained_staging: AllocationUsage,
    ) -> std::result::Result<Self, AllocationAccountingError> {
        let resident_material = geometry
            .checked_add(texture_images)?
            .checked_add(light_uniform)?;
        let tracked_material = resident_material.checked_add(retained_staging)?;
        Ok(Self {
            geometry,
            texture_images,
            light_uniform,
            retained_staging,
            resident_material,
            tracked_material,
        })
    }
}

#[cfg(test)]
#[path = "lambert_tests.rs"]
mod lambert_tests;
#[cfg(test)]
#[path = "material_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "material_v2_tests.rs"]
mod v2_tests;

pub const TEMPLATE_ID: &str = "native.synthetic.opaque-unlit-base-color";
pub const TEMPLATE_VERSION: &str = "1";
pub const TEMPLATE_VERSION_V2: &str = "2";
pub const LAMBERT_TEMPLATE_ID: &str = "native.synthetic.opaque-lambert";
pub const MAX_RESOURCES: usize = 64;
pub const MAX_TEXTURE_BYTES: usize = (MAX_DECODED_TEXTURE_BYTES * 4).div_ceil(3);
/// A rectangular 1xN chain may approach twice its base size. Every allocation
/// is charged using the exact mip sum; 4/3 is retained only for all-v1 scenes.
pub const MAX_TEXTURE_BYTES_V2: usize = MAX_DECODED_TEXTURE_BYTES * 2;

fn is_v1_sampler(sampler: &Sampler) -> bool {
    sampler.min == Filter::Nearest
        && sampler.mag == Filter::Nearest
        && sampler.mip == MipFilter::None
        && sampler.wrap_u == Wrap::ClampToEdge
        && sampler.wrap_v == Wrap::ClampToEdge
        && sampler.anisotropy == 1
        && sampler.mip_bias == 0.
}

/// Logical payload bytes include every generated mip and every encoding copy;
/// Vulkan allocation padding and driver memory are not included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct MaterialStats {
    pub geometry_uploads: u64,
    pub texture_uploads: u64,
    pub texture_resources: u32,
    pub texture_bytes: u64,
    pub vertex_bytes: u64,
    pub index_bytes: u64,
    pub draws: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct MaterialVertex {
    position: [f32; 3],
    uv: [f32; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct LitMaterialVertex {
    position: [f32; 3],
    uv: [f32; 2],
    normal: [f32; 3],
}
// Matches the separate Lambert pipeline's vertex binding exactly.
const _: [(); 32] = [(); mem::size_of::<LitMaterialVertex>()];
const _: [(); 12] = [(); mem::offset_of!(LitMaterialVertex, uv)];
const _: [(); 20] = [(); mem::offset_of!(LitMaterialVertex, normal)];
pub(super) struct Resource<'a> {
    pub width: u32,
    pub height: u32,
    pub encoding: TextureEncoding,
    pub sampler: Sampler,
    pub layers: Vec<&'a [u8]>,
}
#[derive(Clone, Copy)]
pub(super) struct Draw {
    resource: usize,
    layer: u32,
    scale_offset: [f32; 4],
    tint: [f32; 4],
    reflect_v: bool,
    first_index: u32,
    indices: u32,
    vertex_offset: i32,
}
pub(super) struct Plan<'a> {
    resources: Vec<Resource<'a>>,
    draws: Vec<Draw>,
    vertices: Vec<MaterialVertex>,
    lit_vertices: Vec<LitMaterialVertex>,
    lighting: Option<LightData>,
    indices: Vec<u32>,
    stats: MaterialStats,
}

fn prepare_lighting(input: &LightingInput) -> Result<LightData> {
    let LightingInput::LinearAmbientDirectional {
        ambient_linear_rgb,
        directionals,
        ..
    } = input
    else {
        return Err("GPU-007: Lambert requires explicit LinearAmbientDirectional lighting".into());
    };
    let bounded_rgb = |rgb: &[f32; 3]| rgb.iter().all(|v| (0. ..=16.).contains(v));
    require(
        bounded_rgb(ambient_linear_rgb)
            && directionals.len() <= 8
            && directionals
                .iter()
                .all(|light| bounded_rgb(&light.linear_rgb)),
        "Lambert ambient/light RGB must be in [0,16], with at most eight lights",
    )?;
    let mut lighting = LightData {
        ambient: [
            ambient_linear_rgb[0],
            ambient_linear_rgb[1],
            ambient_linear_rgb[2],
            0.,
        ],
        counts: [directionals.len() as u32, 0, 0, 0],
        directionals: [LightRecord {
            direction: [0.; 4],
            rgb: [0.; 4],
        }; 8],
    };
    for (out, light) in lighting.directionals.iter_mut().zip(directionals) {
        out.direction[..3].copy_from_slice(&light.direction);
        out.rgb[..3].copy_from_slice(&light.linear_rgb);
    }
    Ok(lighting)
}

fn require(valid: bool, message: &str) -> Result<()> {
    if !valid {
        return Err(format!("GPU-004: {message}").into());
    }
    Ok(())
}
fn resolved<'a, T>(state: &'a Resolution<T>, name: &str) -> Result<&'a T> {
    match state {
        Resolution::Resolved { value, .. } => Ok(value),
        Resolution::Pending { reason } => Err(format!("GPU-004: pending {name}: {reason}").into()),
    }
}
fn exact<T: PartialEq>(state: &Resolution<T>, expected: T, name: &str) -> Result<()> {
    require(
        *resolved(state, name)? == expected,
        &format!("unsupported effective {name}"),
    )
}
fn state(state: &EffectiveRenderState) -> Result<()> {
    exact(&state.cull, CullMode::Back, "cull")?;
    exact(&state.front_face, FrontFace::CounterClockwise, "front face")?;
    exact(
        &state.depth_compare,
        CompareOp::LessOrEqual,
        "depth compare",
    )?;
    exact(&state.depth_write, true, "depth write")?;
    exact(&state.depth_clip, true, "depth clip")?;
    exact(&state.alpha_to_coverage, false, "alpha to coverage")?;
    exact(&state.alpha_clip, AlphaClip::Disabled {}, "alpha clip")?;
    exact(
        &state.depth_bias,
        DepthBias {
            constant: 0.,
            slope: 0.,
            clamp: 0.,
        },
        "depth bias",
    )?;
    exact(&state.blend_constants, [0.; 4], "blend constants")?;
    let inert = StencilFace {
        compare: CompareOp::Always,
        pass: StencilOp::Keep,
        fail: StencilOp::Keep,
        depth_fail: StencilOp::Keep,
    };
    exact(
        &state.stencil,
        StencilState {
            enabled: false,
            front: inert,
            back: inert,
            reference: 0,
            read_mask: 0,
            write_mask: 0,
        },
        "stencil",
    )?;
    require(
        state.blend_targets.len() == 1,
        "unsupported blend target count",
    )?;
    let blend = &state.blend_targets[0];
    require(blend.target == 0, "unsupported blend target")?;
    exact(&blend.enabled, false, "blend enabled")?;
    exact(&blend.source_rgb, BlendFactor::One, "source RGB")?;
    exact(&blend.destination_rgb, BlendFactor::Zero, "destination RGB")?;
    exact(&blend.operation_rgb, BlendOp::Add, "RGB blend op")?;
    exact(&blend.source_alpha, BlendFactor::One, "source alpha")?;
    exact(
        &blend.destination_alpha,
        BlendFactor::Zero,
        "destination alpha",
    )?;
    exact(&blend.operation_alpha, BlendOp::Add, "alpha blend op")?;
    exact(&blend.color_mask, 15, "color write mask")
}

fn sampling_caps(
    sampler: &Sampler,
    flags: vk::FormatFeatureFlags,
    anisotropy_limit: f32,
    lod_bias_limit: f32,
) -> Result<()> {
    require(
        flags.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE),
        "device does not support requested texture sampling",
    )?;
    let linear = sampler.min == Filter::Linear
        || sampler.mag == Filter::Linear
        || sampler.mip == MipFilter::Linear
        || sampler.anisotropy > 1;
    require(
        !linear || flags.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR),
        "device does not support requested linear texture sampling",
    )?;
    require(
        sampler.mip_bias.abs() <= lod_bias_limit,
        "requested mip bias exceeds device limit; no fallback selected",
    )?;
    require(
        f32::from(sampler.anisotropy) <= anisotropy_limit,
        "requested anisotropy exceeds enabled device capability/limit; no fallback selected",
    )
}

/// Reject unsupported values before allocating packed geometry or GPU objects.
pub(super) fn prepare(scene: &MaterialScene) -> Result<Plan<'_>> {
    let lambert = scene.materials().iter().any(|material| {
        matches!(
            &material.template,
            TemplateSelection::Confirmed {
                workflow: Workflow::SyntheticLambert,
                ..
            }
        )
    });
    let lighting = if lambert {
        require(
            scene.materials().iter().all(|material| {
                matches!(
                    &material.template,
                    TemplateSelection::Confirmed {
                        workflow: Workflow::SyntheticLambert,
                        ..
                    }
                )
            }),
            "mixed Lambert/unlit materials are unsupported",
        )?;
        Some(prepare_lighting(scene.lighting())?)
    } else {
        require(
            matches!(scene.lighting(), LightingInput::SyntheticUnlit { .. }),
            "unsupported/pending lighting; SyntheticUnlit required",
        )?;
        None
    };
    require(!scene.primitives().is_empty(), "empty material geometry")?;
    let mut resources: Vec<Resource<'_>> = Vec::new();
    let mut keys = Vec::new();
    let mut materials = Vec::with_capacity(scene.materials().len());
    let mut base_bytes = 0usize;
    let mut has_v2 = false;
    for material in scene.materials() {
        let shader = material
            .shader
            .resolved_key()
            .ok_or("GPU-004: pending/null shader identity")?;
        let version = match &material.template {
            TemplateSelection::Confirmed {
                shader: key,
                template_id,
                version,
                workflow: Workflow::SyntheticLambert,
                ..
            } if lambert
                && key == shader
                && template_id == LAMBERT_TEMPLATE_ID
                && version == TEMPLATE_VERSION =>
            {
                version.as_str()
            }
            TemplateSelection::Confirmed {
                shader: key,
                template_id,
                version,
                workflow: Workflow::SyntheticOpaqueUnlit,
                ..
            } if key == shader
                && template_id == TEMPLATE_ID
                && matches!(version.as_str(), TEMPLATE_VERSION | TEMPLATE_VERSION_V2) =>
            {
                version.as_str()
            }
            _ => return Err("GPU-004: unsupported/pending template id/version/workflow".into()),
        };
        let v2 = lambert || version == TEMPLATE_VERSION_V2;
        has_v2 |= v2;
        require(
            material.render_queue == 2000
                && material.keywords.is_empty()
                && material.tags.is_empty()
                && material.disabled_passes.is_empty(),
            "unsupported queue/keywords/tags/disabled passes",
        )?;
        require(material.passes.len() == 1, "exactly one base pass required")?;
        let pass = &material.passes[0];
        require(
            pass.subshader == 0
                && pass.pass == 0
                && pass.variant == "base"
                && pass.name == "base"
                && pass.lod.is_none()
                && pass.light_mode.is_none()
                && pass.keywords.is_empty()
                && pass.raw_states.is_empty(),
            "unsupported pass/variant",
        )?;
        // This synthetic template has no source raw-state program. Only its
        // explicitly resolved effective state is executable; no raw Unity
        // val/property/unknown expression is interpreted as a default.
        state(&pass.effective)?;
        require(
            material.properties.len() == 1,
            "exactly one linear _BaseColor property required",
        )?;
        let property = &material.properties[0];
        let tint = match &property.value {
            PropertyValue::Color {
                rgba,
                encoding: ValueEncoding::Linear,
            } if property.source_slot == 0
                && property.property == "_BaseColor"
                && rgba.iter().all(|v| (0. ..=1.).contains(v)) =>
            {
                *rgba
            }
            _ => {
                return Err(
                    "GPU-004: unsupported tint; linear _BaseColor RGBA in [0,1] required".into(),
                );
            }
        };
        require(
            material.bindings.len() == 1,
            "exactly one _BaseMap binding required",
        )?;
        let binding = &material.bindings[0];
        require(
            binding.source_slot() == 0 && binding.property() == "_BaseMap",
            "unsupported texture slot",
        )?;
        let key = match binding.texture() {
            TextureRef::Resolved { key } => key,
            _ => return Err("GPU-004: pending/null base texture".into()),
        };
        let texture_use = scene
            .texture_uses()
            .iter()
            .find(|u| u.material == material.source_material && u.source_slot == 0)
            .ok_or("GPU-004: missing sampling description")?;
        let sampling = resolved(&texture_use.interpretation, "texture sampling")?;
        require(
            sampling.semantic == "base_color"
                && sampling.uv_channel == 0
                && sampling.swizzle == [Channel::R, Channel::G, Channel::B, Channel::A],
            "unsupported semantic/UV/swizzle",
        )?;
        let sampler = &sampling.sampler;
        if v2 {
            // The shared DTO has closed typed filter/wrap enums. These extra
            // backend constraints are explicit, not inferred raw Unity values.
            require(
                sampler.mip_bias.is_finite() && (1..=16).contains(&sampler.anisotropy),
                "unsupported v2 sampler; finite mip bias and anisotropy1..16 required",
            )?;
            require(
                sampler.anisotropy == 1
                    || (sampler.min == Filter::Linear && sampler.mag == Filter::Linear),
                "unsupported v2 anisotropy with non-linear min/mag filters",
            )?;
        } else {
            require(
                sampler.min == Filter::Nearest
                    && sampler.mag == Filter::Nearest
                    && sampler.mip == MipFilter::None
                    && sampler.wrap_u == Wrap::ClampToEdge
                    && sampler.wrap_v == Wrap::ClampToEdge
                    && sampler.anisotropy == 1
                    && sampler.mip_bias == 0.,
                "unsupported sampler; nearest/clamp/no mip/AF1/bias0 required",
            )?;
        }
        let encoding = match sampling.encoding {
            PixelEncoding::SrgbColor => TextureEncoding::SrgbColor,
            PixelEncoding::LinearRgba8Data => TextureEncoding::LinearRgba8Data,
        };
        let texture = scene
            .textures()
            .iter()
            .find(|t| t.source_texture == *key)
            .ok_or("GPU-004: dangling texture identity")?;
        let (width, height, bytes) = match &texture.decoded {
            DecodedTexture::Rgba8 {
                width,
                height,
                rgba,
                ..
            } if v2 || width == height => (*width, *height, rgba.as_slice()),
            _ => {
                return Err(if v2 {
                    "GPU-006: unavailable/unsupported texture; decoded RGBA8 required"
                } else {
                    "GPU-004: unavailable/unsupported texture; decoded square RGBA8 required"
                }
                .into());
            }
        };
        let (resource, layer) = if let Some((_, _, _, _, _, resource, layer)) =
            keys.iter().find(|(k, w, h, e, s, _, _)| {
                *k == key && *w == width && *h == height && *e == encoding && s == sampler
            }) {
            (*resource, *layer)
        } else {
            base_bytes = base_bytes
                .checked_add(bytes.len())
                .ok_or("GPU-004: texture byte overflow")?;
            require(
                base_bytes <= MAX_DECODED_TEXTURE_BYTES,
                "aggregate GPU base texture budget exceeded",
            )?;
            let resource = resources
                .iter()
                .position(|g| {
                    g.width == width
                        && g.height == height
                        && g.encoding == encoding
                        && g.sampler == *sampler
                })
                .unwrap_or(resources.len());
            if resource == resources.len() {
                require(
                    resources.len() < MAX_RESOURCES,
                    "texture resource budget exceeded",
                )?;
                resources.push(Resource {
                    width,
                    height,
                    encoding,
                    sampler: sampler.clone(),
                    layers: Vec::new(),
                });
            }
            let layer = u32::try_from(resources[resource].layers.len())?;
            resources[resource].layers.push(bytes);
            keys.push((
                key,
                width,
                height,
                encoding,
                sampler.clone(),
                resource,
                layer,
            ));
            (resource, layer)
        };
        let scale = binding.uv().scale();
        let offset = binding.uv().offset();
        materials.push((
            &material.source_material,
            Draw {
                resource,
                layer,
                scale_offset: [scale[0], scale[1], offset[0], offset[1]],
                tint,
                reflect_v: sampling.uv_orientation == UvOrientation::ReflectVAfterSlotTransform,
                first_index: 0,
                indices: 0,
                vertex_offset: 0,
            },
        ));
    }
    let mut stats = MaterialStats {
        texture_resources: u32::try_from(resources.len())?,
        ..MaterialStats::default()
    };
    for group in &resources {
        let layers = u32::try_from(group.layers.len())?;
        let mip_bytes = if group.width == group.height && is_v1_sampler(&group.sampler) {
            textures::mip_upload_bytes(group.width, layers)?
        } else {
            textures::rect_mip_upload_bytes(group.width, group.height, layers)?
        };
        stats.texture_bytes = stats
            .texture_bytes
            .checked_add(mip_bytes as u64)
            .ok_or("GPU-004: mip byte overflow")?;
        require(
            stats.texture_bytes
                <= if has_v2 {
                    MAX_TEXTURE_BYTES_V2
                } else {
                    MAX_TEXTURE_BYTES
                } as u64,
            "aggregate GPU mip budget exceeded",
        )?;
    }
    let mut vertex_count = 0usize;
    let mut index_count = 0usize;
    for primitive in scene.primitives() {
        let input = primitive.input();
        require(
            matches!(input.vertices.space, VertexSpace::NativeWorld { .. }),
            "unsupported SourceLocal geometry; NativeWorld required",
        )?;
        require(
            (if lambert {
                input.vertices.normals.is_some()
                    && matches!(
                        input.vertices.space,
                        VertexSpace::NativeWorld {
                            direction_normalization: DirectionNormalization::UnitLength,
                            ..
                        }
                    )
            } else {
                input.vertices.normals.is_none()
            }) && input.vertices.tangents.is_none()
                && input.vertices.colors.is_none()
                && input.vertices.uv_channels.len() == 1
                && input.vertices.uv_channels[0].channel == 0
                && input.vertices.uv_channels[0].dimension == 2,
            if lambert {
                "unsupported vertex channels; Lambert requires NativeWorld UnitLength normals, position and UV0dimension2 only"
            } else {
                "unsupported vertex channels; position and UV0dimension2 only"
            },
        )?;
        let (_, description) = materials
            .iter()
            .find(|(key, _)| **key == *primitive.material())
            .ok_or("GPU-004: dangling primitive material")?;
        for uv in input.vertices.uv_channels[0].values.as_chunks::<2>().0 {
            for (axis, coordinate) in uv.iter().enumerate() {
                let scaled = coordinate * description.scale_offset[axis];
                let transformed = scaled + description.scale_offset[axis + 2];
                require(
                    scaled.is_finite() && transformed.is_finite(),
                    "UV transform overflow",
                )?;
            }
        }
        vertex_count = vertex_count
            .checked_add(primitive.vertex_count())
            .ok_or("GPU-004: vertex overflow")?;
        index_count = index_count
            .checked_add(primitive.index_count())
            .ok_or("GPU-004: index overflow")?;
    }
    stats.vertex_bytes = vertex_count
        .checked_mul(if lambert {
            mem::size_of::<LitMaterialVertex>()
        } else {
            mem::size_of::<MaterialVertex>()
        })
        .ok_or("GPU-004: geometry overflow")? as u64;
    stats.index_bytes = index_count
        .checked_mul(mem::size_of::<u32>())
        .ok_or("GPU-004: geometry overflow")? as u64;
    require(
        stats.vertex_bytes + stats.index_bytes + if lambert { LIGHT_BYTES } else { 0 }
            <= native_assets::cache::materials::scene::MAX_GEOMETRY_BYTES as u64,
        "GPU geometry byte budget exceeded",
    )?;
    let mut vertices = Vec::with_capacity(if lambert { 0 } else { vertex_count });
    let mut lit_vertices = Vec::with_capacity(if lambert { vertex_count } else { 0 });
    let mut indices = Vec::with_capacity(index_count);
    let mut draws = Vec::with_capacity(scene.primitives().len());
    // Primitive/index order is authoritative, irrespective of registry/group order.
    for primitive in scene.primitives() {
        let input = primitive.input();
        let (_, description) = materials
            .iter()
            .find(|(key, _)| **key == *primitive.material())
            .ok_or("GPU-004: dangling primitive material")?;
        let mut draw = *description;
        draw.first_index = u32::try_from(indices.len())?;
        draw.vertex_offset = i32::try_from(if lambert {
            lit_vertices.len()
        } else {
            vertices.len()
        })?;
        draw.indices = u32::try_from(input.indices.len())?;
        for (index, (position, uv)) in input
            .vertices
            .positions
            .iter()
            .zip(input.vertices.uv_channels[0].values.as_chunks::<2>().0)
            .enumerate()
        {
            if lambert {
                let normals = input
                    .vertices
                    .normals
                    .as_ref()
                    .ok_or("GPU-007: missing normals")?;
                lit_vertices.push(LitMaterialVertex {
                    position: *position,
                    uv: [uv[0], uv[1]],
                    normal: normals[index],
                });
            } else {
                vertices.push(MaterialVertex {
                    position: *position,
                    uv: [uv[0], uv[1]],
                });
            }
        }
        indices.extend_from_slice(&input.indices);
        draws.push(draw);
    }
    stats.draws = u32::try_from(draws.len())?;
    Ok(Plan {
        resources,
        draws,
        vertices,
        lit_vertices,
        lighting,
        indices,
        stats,
    })
}

pub(super) struct MaterialGpu {
    device: ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    memory_allocation_bytes: u64,
    index_offset: u64,
    pub resources: Vec<Textures>,
    pub sampling_stats: Vec<super::textures::TextureSamplingStats>,
    pub lighting: Option<LightGpu>,
    draws: Vec<Draw>,
    pub stats: MaterialStats,
}
impl MaterialGpu {
    pub(super) fn allocation_summary(
        &self,
    ) -> std::result::Result<MaterialAllocationSummary, AllocationAccountingError> {
        let geometry = AllocationUsage::from_live_parts(
            self.memory != vk::DeviceMemory::null(),
            self.memory_allocation_bytes,
        )?;
        let mut texture_images = AllocationUsage::default();
        let mut retained_staging = AllocationUsage::default();
        for resource in &self.resources {
            let usage = resource.allocation_usage()?;
            texture_images = texture_images.checked_add(usage.image)?;
            retained_staging = retained_staging.checked_add(usage.retained_staging)?;
        }
        let light_uniform = self
            .lighting
            .as_ref()
            .map(LightGpu::allocation_usage)
            .transpose()?
            .unwrap_or_default();
        MaterialAllocationSummary::from_categories(
            geometry,
            texture_images,
            light_uniform,
            retained_staging,
        )
    }

    /// Independent test-only fresh requirements queries on the same live owned
    /// resources. No saved allocation-size field contributes to these values.
    #[cfg(test)]
    pub(super) fn queried_allocation_summary(
        &self,
    ) -> std::result::Result<MaterialAllocationSummary, AllocationAccountingError> {
        let geometry = if self.memory == vk::DeviceMemory::null() {
            AllocationUsage::default()
        } else {
            if self.buffer == vk::Buffer::null() {
                return Err(AllocationAccountingError::AccountingInvariant);
            }
            // SAFETY: this live buffer belongs to this device; requirements are
            // queried without changing the resource or its allocation.
            let size = unsafe { self.device.get_buffer_memory_requirements(self.buffer) }.size;
            AllocationUsage::from_live_parts(true, size)?
        };
        let mut texture_images = AllocationUsage::default();
        let mut retained_staging = AllocationUsage::default();
        for resource in &self.resources {
            let usage = resource.queried_allocation_usage()?;
            texture_images = texture_images.checked_add(usage.image)?;
            retained_staging = retained_staging.checked_add(usage.retained_staging)?;
        }
        let light_uniform = self
            .lighting
            .as_ref()
            .map(LightGpu::queried_allocation_usage)
            .transpose()?
            .unwrap_or_default();
        MaterialAllocationSummary::from_categories(
            geometry,
            texture_images,
            light_uniform,
            retained_staging,
        )
    }

    /// Checked actual live allocations: one shared geometry buffer, every
    /// owned texture image and optional light UBO. Texture constructors return
    /// only after freeing staging; the texture getter also counts any retained
    /// staging defensively. No Vulkan call, allocation or mutable handle escapes.
    pub(super) fn live_memory_allocation_count(&self) -> Result<u32> {
        let mut count = u32::from(self.memory != vk::DeviceMemory::null());
        for resource in &self.resources {
            count = count
                .checked_add(resource.live_memory_allocation_count())
                .ok_or("GPU015 material memory allocation count overflow")?;
        }
        if let Some(light) = &self.lighting {
            count = count
                .checked_add(light.live_memory_allocation_count())
                .ok_or("GPU015 material memory allocation count overflow")?;
        }
        Ok(count)
    }

    pub fn new(ctx: &DeviceContext, plan: Plan<'_>) -> Result<Self> {
        // Preflight every device/group before ANY image or packed buffer allocation.
        // SAFETY: immutable physical-device queries on a live instance.
        let limits = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        }
        .limits;
        require(
            limits.max_push_constants_size >= 112,
            "device push constant limit",
        )?;
        if plan.lighting.is_some() {
            require(
                limits.max_uniform_buffer_range >= LIGHT_BYTES as u32
                    && limits.max_bound_descriptor_sets >= 2
                    && limits.max_per_stage_descriptor_uniform_buffers >= 1
                    && limits.max_descriptor_set_uniform_buffers >= 1
                    && limits.max_vertex_input_binding_stride >= 32,
                "device does not support Lambert UBO/descriptor/vertex limits",
            )?;
        }
        for group in &plan.resources {
            require(
                group.width <= limits.max_image_dimension2_d
                    && group.height <= limits.max_image_dimension2_d
                    && group.layers.len() <= limits.max_image_array_layers as usize,
                "device texture dimensions/layers limit",
            )?;
            // SAFETY: the live instance enumerated ctx.physical. The encoding
            // enum maps only to valid formats. This query requires no device work.
            let flags = unsafe {
                ctx.base
                    .instance
                    .get_physical_device_format_properties(ctx.physical, group.encoding.format())
            }
            .optimal_tiling_features;
            sampling_caps(
                &group.sampler,
                flags,
                ctx.sampler_anisotropy_limit,
                limits.max_sampler_lod_bias,
            )?;
        }
        let mut gpu = Self {
            device: ctx.device.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            memory_allocation_bytes: 0,
            index_offset: plan.stats.vertex_bytes,
            resources: Vec::new(),
            sampling_stats: Vec::with_capacity(plan.resources.len()),
            lighting: None,
            draws: plan.draws,
            stats: plan.stats,
        };
        if let Some(lighting) = &plan.lighting {
            gpu.lighting = Some(LightGpu::new(ctx, lighting)?);
        }
        let mut batch = textures::Batch::new(ctx, gpu.stats.texture_bytes, plan.resources.len())?;
        for group in plan.resources {
            let legacy = group.width == group.height && is_v1_sampler(&group.sampler);
            batch.material(
                [group.width, group.height],
                &group.layers,
                group.encoding,
                (!legacy).then_some(&group.sampler),
            )?;
        }
        // CPU geometry work below overlaps the image batch. No descriptor is
        // published to the caller until its final fence or timeline value.
        batch.submit()?;
        // SAFETY: owner stores every allocation immediately; coherent host memory
        // is written once before any submission, then remains immutable until idle.
        unsafe {
            let d = &ctx.device;
            let size = gpu.stats.vertex_bytes + gpu.stats.index_bytes;
            gpu.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(gpu.buffer);
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(ctx.memory_type(
                    req.memory_type_bits,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )?);
            gpu.charge = Some(
                ctx.ledger
                    .reserve(info.memory_type_index, info.allocation_size)?,
            );
            gpu.memory = d.allocate_memory(&info, None)?;
            gpu.memory_allocation_bytes = req.size;
            d.bind_buffer_memory(gpu.buffer, gpu.memory, 0)?;
            let mapped = d.map_memory(gpu.memory, 0, size, vk::MemoryMapFlags::empty())?;
            ptr::copy_nonoverlapping(
                if plan.lighting.is_some() {
                    plan.lit_vertices.as_ptr().cast::<u8>()
                } else {
                    plan.vertices.as_ptr().cast::<u8>()
                },
                mapped.cast::<u8>(),
                gpu.stats.vertex_bytes as usize,
            );
            ptr::copy_nonoverlapping(
                plan.indices.as_ptr().cast::<u8>(),
                mapped.cast::<u8>().add(gpu.index_offset as usize),
                gpu.stats.index_bytes as usize,
            );
            d.unmap_memory(gpu.memory);
            gpu.stats.geometry_uploads = 1;
        }
        gpu.resources = batch.finish()?;
        for tex in &gpu.resources {
            gpu.sampling_stats.push(tex.sampling_info.clone());
            gpu.stats.texture_uploads += 1;
        }
        Ok(gpu)
    }
    pub fn record(
        &self,
        command: vk::CommandBuffer,
        layout: vk::PipelineLayout,
        matrix: &[f32; 16],
    ) {
        // SAFETY: called inside the shared live render pass after binding its
        // compatible material pipeline. Resources live until Renderer is idle.
        unsafe {
            let d = &self.device;
            d.cmd_bind_vertex_buffers(command, 0, &[self.buffer], &[0]);
            d.cmd_bind_index_buffer(
                command,
                self.buffer,
                self.index_offset,
                vk::IndexType::UINT32,
            );
            if let Some(lighting) = &self.lighting {
                d.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    layout,
                    1,
                    &[lighting.set],
                    &[],
                );
            }
            for draw in &self.draws {
                d.cmd_bind_descriptor_sets(
                    command,
                    vk::PipelineBindPoint::GRAPHICS,
                    layout,
                    0,
                    &[self.resources[draw.resource].set],
                    &[],
                );
                let mut push = [0f32; 28];
                push[..16].copy_from_slice(matrix);
                push[16..20].copy_from_slice(&draw.scale_offset);
                push[20..24].copy_from_slice(&draw.tint);
                push[24] = draw.layer as f32;
                push[25] = if draw.reflect_v { 1. } else { 0. };
                d.cmd_push_constants(
                    command,
                    layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    std::slice::from_raw_parts(push.as_ptr().cast::<u8>(), mem::size_of_val(&push)),
                );
                d.cmd_draw_indexed(
                    command,
                    draw.indices,
                    1,
                    draw.first_index,
                    draw.vertex_offset,
                    0,
                );
            }
        }
    }
}
impl Drop for MaterialGpu {
    fn drop(&mut self) {
        // SAFETY: covers partial construction and all buffers' outstanding work.
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
            self.memory = vk::DeviceMemory::null();
            self.memory_allocation_bytes = 0;
        }
        // Textures have their own owners and are dropped before the device.
    }
}
