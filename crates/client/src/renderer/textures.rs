//! One immutable texture array per resident preview scene. No per-frame uploads.
use super::{DeviceContext, Result};
use ash::vk;
use native_assets::cache::SceneCache;
use std::ptr;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

/// Explicit sampling encoding of one homogeneous RGBA8 array. This is a
/// backend choice, not a Unity enum, material semantic or normal-map decoder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TextureEncoding {
    #[default]
    SrgbColor,
    LinearRgba8Data,
}

impl TextureEncoding {
    pub(super) fn format(self) -> vk::Format {
        match self {
            Self::SrgbColor => vk::Format::R8G8B8A8_SRGB,
            Self::LinearRgba8Data => vk::Format::R8G8B8A8_UNORM,
        }
    }
}

#[cfg(test)]
static NEXT_RESIDENCY: AtomicU64 = AtomicU64::new(1);

/// Logical image/upload bytes, excluding Vulkan allocation alignment. Mips are
/// built once at startup; normal frames neither allocate nor upload textures.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct TextureStats {
    pub side: u32,
    pub layers: u32,
    pub mip_levels: u32,
    pub upload_bytes: u64,
    pub anisotropy: f32,
}

const MAX_MIP_UPLOAD_BYTES: usize = (native_assets::cache::MAX_TEXTURE_BYTES * 4).div_ceil(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MipLevel {
    side: u32,
    offset: usize,
    layer_bytes: usize,
}

struct MipChain {
    levels: Vec<MipLevel>,
    /// Level-major, then array layer, with tightly packed RGBA8 pixels.
    bytes: Vec<u8>,
}

fn mip_layout(side: u32, layers: u32) -> Result<(Vec<MipLevel>, usize)> {
    if side == 0 || layers == 0 {
        return Err("Texture mip chain requires nonempty dimensions and layers".into());
    }
    let mut levels = Vec::new();
    let mut side = side;
    let mut total = 0usize;
    loop {
        let layer_bytes = (side as usize)
            .checked_mul(side as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or("Texture mip size overflow")?;
        let bytes = layer_bytes
            .checked_mul(layers as usize)
            .ok_or("Texture array mip size overflow")?;
        if levels.is_empty() && bytes > native_assets::cache::MAX_TEXTURE_BYTES {
            return Err("Texture base image byte budget exceeded".into());
        }
        let next = total
            .checked_add(bytes)
            .ok_or("Texture mip offset overflow")?;
        if next > MAX_MIP_UPLOAD_BYTES {
            return Err("Texture mip chain byte budget exceeded".into());
        }
        levels.push(MipLevel {
            side,
            offset: total,
            layer_bytes,
        });
        total = next;
        if side == 1 {
            break;
        }
        side = (side / 2).max(1);
    }
    Ok((levels, total))
}

pub(super) fn mip_upload_bytes(side: u32, layers: u32) -> Result<usize> {
    Ok(mip_layout(side, layers)?.1)
}

fn linear_to_srgb_byte(linear: f64) -> u8 {
    let linear = linear.clamp(0., 1.);
    let encoded = if linear <= 0.003_130_8 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1. / 2.4) - 0.055
    };
    (encoded * 255.).round() as u8
}

/// Area-filter color RGB in linear light and data as independent raw channels.
/// Alpha is always straight, linearly averaged, not coverage-preserving. The
/// rational weights include odd borders; no normal-vector renormalization occurs.
fn downsample_rgba8(
    source: &[u8],
    source_side: u32,
    target: &mut [u8],
    target_side: u32,
    decoded: &[f64; 256],
    encoding: TextureEncoding,
) {
    let denominator = f64::from(source_side) * f64::from(source_side);
    for y in 0..target_side {
        let y0 = y * source_side;
        let y1 = (y + 1) * source_side;
        for x in 0..target_side {
            let x0 = x * source_side;
            let x1 = (x + 1) * source_side;
            let mut color = [0.; 4];
            for sy in y0 / target_side..y1.div_ceil(target_side) {
                let wy = y1.min((sy + 1) * target_side) - y0.max(sy * target_side);
                for sx in x0 / target_side..x1.div_ceil(target_side) {
                    let wx = x1.min((sx + 1) * target_side) - x0.max(sx * target_side);
                    let weight = f64::from(wx) * f64::from(wy) / denominator;
                    let pixel = ((sy * source_side + sx) * 4) as usize;
                    for channel in 0..3 {
                        color[channel] += decoded[source[pixel + channel] as usize] * weight;
                    }
                    color[3] += f64::from(source[pixel + 3]) * weight;
                }
            }
            let pixel = ((y * target_side + x) * 4) as usize;
            for channel in 0..3 {
                target[pixel + channel] = match encoding {
                    TextureEncoding::SrgbColor => linear_to_srgb_byte(color[channel]),
                    TextureEncoding::LinearRgba8Data => color[channel].round() as u8,
                };
            }
            target[pixel + 3] = color[3].round() as u8;
        }
    }
}

fn build_encoded_mips(side: u32, layers: &[&[u8]], encoding: TextureEncoding) -> Result<MipChain> {
    let layer_count = u32::try_from(layers.len())?;
    let (levels, total) = mip_layout(side, layer_count)?;
    // Validate every layer before allocating the large pixel/mip buffer.
    if layers
        .iter()
        .any(|source| source.len() != levels[0].layer_bytes)
    {
        return Err("Texture mip source length differs from its dimensions".into());
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(total)?;
    bytes.resize(total, 0);
    for (layer, source) in layers.iter().enumerate() {
        let offset = layer * levels[0].layer_bytes;
        bytes[offset..offset + source.len()].copy_from_slice(source);
    }
    let decoded = std::array::from_fn(|byte| {
        if encoding == TextureEncoding::LinearRgba8Data {
            return byte as f64;
        }
        let encoded = byte as f64 / 255.;
        if encoded <= 0.040_45 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        }
    });
    for pair in levels.windows(2) {
        let [source, target] = [pair[0], pair[1]];
        let (before, after) = bytes.split_at_mut(target.offset);
        for layer in 0..layer_count as usize {
            let source_offset = source.offset + layer * source.layer_bytes;
            let target_offset = layer * target.layer_bytes;
            downsample_rgba8(
                &before[source_offset..source_offset + source.layer_bytes],
                source.side,
                &mut after[target_offset..target_offset + target.layer_bytes],
                target.side,
                &decoded,
                encoding,
            );
        }
    }
    Ok(MipChain { levels, bytes })
}

// Keep the pre-existing legacy mip goldens unchanged. Production and explicit
// data callers use the encoding-aware builder above.
#[cfg(test)]
fn build_mips<'a>(side: u32, layers: impl ExactSizeIterator<Item = &'a [u8]>) -> Result<MipChain> {
    let layers: Vec<_> = layers.collect();
    build_encoded_mips(side, &layers, TextureEncoding::SrgbColor)
}

pub(super) struct Textures {
    device: ash::Device,
    pub layout: vk::DescriptorSetLayout,
    pub set: vk::DescriptorSet,
    pool: vk::DescriptorPool,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    staging: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    commands: vk::CommandPool,
    pub stats: TextureStats,
    #[cfg(test)]
    pub(super) residency: u64,
    #[cfg(test)]
    pub(super) uploads: u64,
}

impl Textures {
    pub fn new(ctx: &DeviceContext, scene: Option<&SceneCache>) -> Result<Self> {
        Self::new_with_encoding(ctx, scene, TextureEncoding::SrgbColor)
    }

    /// Legacy scene adapter. Encoding is supplied by the caller, never inferred
    /// from cache bytes, source names or raw serialized Unity fields.
    pub fn new_with_encoding(
        ctx: &DeviceContext,
        scene: Option<&SceneCache>,
        encoding: TextureEncoding,
    ) -> Result<Self> {
        if let Some(scene) = scene {
            scene.validate()?;
        }
        let actual = scene.filter(|s| !s.textures.is_empty());
        let side = actual.map_or(1, |s| s.texture_side);
        if let Some(scene) = actual {
            let layers: Vec<_> = scene
                .textures
                .iter()
                .map(|layer| layer.rgba.as_slice())
                .collect();
            Self::from_rgba8(ctx, side, &layers, encoding)
        } else {
            Self::from_rgba8(ctx, 1, &[&[255u8; 4]], encoding)
        }
    }

    /// Borrowed square RGBA8 layers, with one explicit encoding for the array.
    /// Independent of scene/material DTOs; rejects empty or malformed inputs.
    pub fn from_rgba8(
        ctx: &DeviceContext,
        side: u32,
        source_layers: &[&[u8]],
        encoding: TextureEncoding,
    ) -> Result<Self> {
        Self::from_rgba8_internal(ctx, side, source_layers, encoding, false)
    }

    /// Exact GPU-004 sampler: nearest, clamp-to-edge, no mip sampling or AF.
    /// The complete owned mip chain still contributes to the upload budget.
    pub fn from_rgba8_nearest(
        ctx: &DeviceContext,
        side: u32,
        source_layers: &[&[u8]],
        encoding: TextureEncoding,
    ) -> Result<Self> {
        Self::from_rgba8_internal(ctx, side, source_layers, encoding, true)
    }

    fn from_rgba8_internal(
        ctx: &DeviceContext,
        side: u32,
        source_layers: &[&[u8]],
        encoding: TextureEncoding,
        nearest: bool,
    ) -> Result<Self> {
        let layers = u32::try_from(source_layers.len())?;
        // SAFETY: ctx is live; physical properties require no externally synchronized state.
        let limits = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        }
        .limits;
        if side > limits.max_image_dimension2_d || layers > limits.max_image_array_layers {
            return Err("Scene texture array exceeds this GPU's limits".into());
        }
        let mips = build_encoded_mips(side, source_layers, encoding)?;
        let format = encoding.format();
        // SAFETY: this immutable query creates no GPU resources. Both paths use
        // the same linear sampler, so unsupported sampling fails before upload.
        let features = unsafe {
            ctx.base
                .instance
                .get_physical_device_format_properties(ctx.physical, format)
        }
        .optimal_tiling_features;
        let required = if nearest {
            vk::FormatFeatureFlags::SAMPLED_IMAGE
        } else {
            vk::FormatFeatureFlags::SAMPLED_IMAGE
                | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
        };
        if !features.contains(required) {
            return Err(format!(
                "Texture encoding {encoding:?} does not support required sampling on this GPU"
            )
            .into());
        }
        let mip_levels = u32::try_from(mips.levels.len())?;
        let size = u64::try_from(mips.bytes.len())?;
        let mut r = Self {
            device: ctx.device.clone(),
            layout: vk::DescriptorSetLayout::null(),
            set: vk::DescriptorSet::null(),
            pool: vk::DescriptorPool::null(),
            image: vk::Image::null(),
            memory: vk::DeviceMemory::null(),
            view: vk::ImageView::null(),
            sampler: vk::Sampler::null(),
            staging: vk::Buffer::null(),
            staging_memory: vk::DeviceMemory::null(),
            commands: vk::CommandPool::null(),
            stats: TextureStats {
                side,
                layers,
                mip_levels,
                upload_bytes: size,
                anisotropy: if nearest { 1. } else { ctx.texture_anisotropy },
            },
            #[cfg(test)]
            residency: NEXT_RESIDENCY.fetch_add(1, Ordering::Relaxed),
            #[cfg(test)]
            uploads: 0,
        };
        // SAFETY: each successful allocation is immediately owned by r, including failure paths.
        // The temporary transfer is completed before staging memory is released or sampling begins.
        unsafe {
            let d = &r.device;
            r.image = d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: side,
                        height: side,
                        depth: 1,
                    })
                    .mip_levels(mip_levels)
                    .array_layers(layers)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_image_memory_requirements(r.image);
            r.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ctx.memory_type(
                        req.memory_type_bits,
                        vk::MemoryPropertyFlags::DEVICE_LOCAL,
                    )?),
                None,
            )?;
            d.bind_image_memory(r.image, r.memory, 0)?;
            r.staging = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(vk::BufferUsageFlags::TRANSFER_SRC)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(r.staging);
            r.staging_memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ctx.memory_type(
                        req.memory_type_bits,
                        vk::MemoryPropertyFlags::HOST_VISIBLE
                            | vk::MemoryPropertyFlags::HOST_COHERENT,
                    )?),
                None,
            )?;
            d.bind_buffer_memory(r.staging, r.staging_memory, 0)?;
            let mapped = d.map_memory(r.staging_memory, 0, size, vk::MemoryMapFlags::empty())?;
            ptr::copy_nonoverlapping(mips.bytes.as_ptr(), mapped.cast::<u8>(), mips.bytes.len());
            d.unmap_memory(r.staging_memory);
            r.commands = d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(ctx.family),
                None,
            )?;
            let command = d.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(r.commands)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )?[0];
            d.begin_command_buffer(
                command,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(mip_levels)
                .layer_count(layers);
            let barrier = vk::ImageMemoryBarrier::default()
                .image(r.image)
                .subresource_range(range)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
            d.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            // Every level packs all layers consecutively. RGBA8 offsets are
            // multiples of four, satisfying bufferOffset texel-block alignment.
            let copies: Vec<_> = mips
                .levels
                .iter()
                .enumerate()
                .map(|(level, data)| {
                    vk::BufferImageCopy::default()
                        .buffer_offset(data.offset as u64)
                        .image_subresource(
                            vk::ImageSubresourceLayers::default()
                                .aspect_mask(vk::ImageAspectFlags::COLOR)
                                .mip_level(level as u32)
                                .layer_count(layers),
                        )
                        .image_extent(vk::Extent3D {
                            width: data.side,
                            height: data.side,
                            depth: 1,
                        })
                })
                .collect();
            d.cmd_copy_buffer_to_image(
                command,
                r.staging,
                r.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &copies,
            );
            let barrier = barrier
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ);
            d.cmd_pipeline_barrier(
                command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            d.end_command_buffer(command)?;
            d.queue_submit(
                ctx.queue,
                &[vk::SubmitInfo::default().command_buffers(&[command])],
                vk::Fence::null(),
            )?;
            d.queue_wait_idle(ctx.queue)?;
            #[cfg(test)]
            {
                r.uploads += 1;
            }
            d.destroy_buffer(r.staging, None);
            r.staging = vk::Buffer::null();
            d.free_memory(r.staging_memory, None);
            r.staging_memory = vk::DeviceMemory::null();
            d.destroy_command_pool(r.commands, None);
            r.commands = vk::CommandPool::null();
            r.view = d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(r.image)
                    .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                    .format(format)
                    .subresource_range(range),
                None,
            )?;
            let sampler = if nearest {
                vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::NEAREST)
                    .min_filter(vk::Filter::NEAREST)
                    .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .max_anisotropy(1.)
                    .max_lod(0.)
            } else {
                vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                    .anisotropy_enable(ctx.texture_anisotropy > 1.)
                    .max_anisotropy(ctx.texture_anisotropy)
                    .address_mode_u(vk::SamplerAddressMode::REPEAT)
                    .address_mode_v(vk::SamplerAddressMode::REPEAT)
                    .address_mode_w(vk::SamplerAddressMode::REPEAT)
                    .max_lod((mip_levels - 1) as f32)
            };
            r.sampler = d.create_sampler(&sampler, None)?;
            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ];
            r.layout = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLED_IMAGE,
                    descriptor_count: 1,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLER,
                    descriptor_count: 1,
                },
            ];
            r.pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            r.set = d.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(r.pool)
                    .set_layouts(&[r.layout]),
            )?[0];
            let image = [vk::DescriptorImageInfo::default()
                .image_view(r.view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let sampler = [vk::DescriptorImageInfo::default().sampler(r.sampler)];
            d.update_descriptor_sets(
                &[
                    vk::WriteDescriptorSet::default()
                        .dst_set(r.set)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&image),
                    vk::WriteDescriptorSet::default()
                        .dst_set(r.set)
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::SAMPLER)
                        .image_info(&sampler),
                ],
                &[],
            );
        }
        Ok(r)
    }
}

#[cfg(test)]
#[path = "texture_encoding_tests.rs"]
mod encoding_tests;

impl Drop for Textures {
    fn drop(&mut self) {
        // SAFETY: Renderer waits before destroying its textures; this additional wait also
        // covers a partially initialized texture whose transfer submission succeeded.
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            d.destroy_command_pool(self.commands, None);
            d.destroy_buffer(self.staging, None);
            d.free_memory(self.staging_memory, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_descriptor_set_layout(self.layout, None);
            d.destroy_sampler(self.sampler, None);
            d.destroy_image_view(self.view, None);
            d.destroy_image(self.image, None);
            d.free_memory(self.memory, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checker_mips_average_linear_light_and_preserve_base_pixels() {
        let checker: Vec<_> = (0..4)
            .flat_map(|y| {
                (0..4).flat_map(move |x| {
                    let value = if (x + y) % 2 == 0 { 0 } else { 255 };
                    [value, value, value, 255]
                })
            })
            .collect();
        let chain = build_mips(4, std::iter::once(checker.as_slice())).unwrap();
        assert_eq!(
            chain.levels.iter().map(|m| m.side).collect::<Vec<_>>(),
            [4, 2, 1]
        );
        assert_eq!(&chain.bytes[..checker.len()], checker);
        assert_eq!(chain.bytes.len(), 84);
        for pixel in chain.bytes[64..].as_chunks::<4>().0 {
            // sRGB encoding of 50% linear intensity is 188, not byte-average 128.
            assert_eq!(pixel, &[188, 188, 188, 255]);
        }
    }

    #[test]
    fn every_array_layer_has_independent_complete_mips_and_alpha() {
        let red = [255, 0, 0, 96].repeat(16);
        let blue = [0, 0, 255, 255].repeat(16);
        let chain = build_mips(4, [red.as_slice(), blue.as_slice()].into_iter()).unwrap();
        assert_eq!(chain.bytes.len(), 168);
        for level in &chain.levels {
            assert_eq!(level.offset % 4, 0);
            for (layer, expected) in [[255, 0, 0, 96], [0, 0, 255, 255]].iter().enumerate() {
                let offset = level.offset + layer * level.layer_bytes;
                for pixel in chain.bytes[offset..offset + level.layer_bytes]
                    .as_chunks::<4>()
                    .0
                {
                    assert_eq!(pixel, expected);
                }
            }
        }
    }

    #[test]
    fn odd_sizes_include_border_texels_with_area_weights() {
        let mut pixels = [0, 0, 0, 0].repeat(25);
        pixels[24 * 4..].copy_from_slice(&[255, 255, 255, 255]);
        let chain = build_mips(5, std::iter::once(pixels.as_slice())).unwrap();
        assert_eq!(
            chain.levels.iter().map(|m| m.side).collect::<Vec<_>>(),
            [5, 2, 1]
        );
        assert_eq!(chain.bytes.len(), 120);
        let last = &chain.bytes[116..120];
        let expected = linear_to_srgb_byte(1. / 25.);
        for &channel in &last[..3] {
            assert!((i16::from(channel) - i16::from(expected)).abs() <= 1);
        }
        assert_eq!(last[3], 10);
        // A 2x2-only filter would drop this odd border and yield black/transparent.
        assert!(last[0] > 0);
    }

    #[test]
    fn one_pixel_fallback_needs_no_additional_level() {
        let white = [255u8; 4];
        let chain = build_mips(1, std::iter::once(white.as_slice())).unwrap();
        assert_eq!(chain.bytes, white);
        assert_eq!(
            chain.levels,
            [MipLevel {
                side: 1,
                offset: 0,
                layer_bytes: 4
            }]
        );
    }

    #[test]
    fn layout_is_level_major_bounded_and_checked_before_allocation() {
        let (levels, total) = mip_layout(5, 3).unwrap();
        assert_eq!(total, 360);
        assert_eq!(
            levels,
            [
                MipLevel {
                    side: 5,
                    offset: 0,
                    layer_bytes: 100
                },
                MipLevel {
                    side: 2,
                    offset: 300,
                    layer_bytes: 16
                },
                MipLevel {
                    side: 1,
                    offset: 348,
                    layer_bytes: 4
                },
            ]
        );
        let (levels, total) = mip_layout(1024, 8).unwrap();
        assert_eq!(levels.len(), 11);
        assert_eq!(total, 44_739_232);
        assert!(total <= MAX_MIP_UPLOAD_BYTES);
        assert!(mip_layout(0, 1).is_err());
        assert!(mip_layout(1, 0).is_err());
        assert!(mip_layout(u32::MAX, u32::MAX).is_err());
        assert!(mip_layout(1024, 9).is_err());
        assert!(build_mips(2, std::iter::once([255u8; 4].as_slice())).is_err());
    }
}
