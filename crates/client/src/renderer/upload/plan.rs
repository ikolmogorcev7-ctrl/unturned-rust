//! Pure admission and tightly packed RGBA8 copy regions. No Vulkan calls.
use super::{Config, Image, Queue, Result};
use ash::vk;

pub(super) const MAX_SLOTS: usize = 4;
pub(super) const MAX_IMAGES: usize = 64;
const MAX_CHAIN: u64 = 64 << 20;
const MAX_RESIDENT: u64 = 128 << 20;

#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub stride: u64,
    atom: u64,
    pub size: u64,
    pub budget: u64,
    pub copy: Queue,
    pub split: bool,
}

impl Layout {
    pub fn new(c: Config, l: &vk::PhysicalDeviceLimits) -> Result<Self> {
        if !(1..=MAX_SLOTS).contains(&c.slots)
            || !(4..=MAX_CHAIN).contains(&c.bytes_per_slot)
            || c.bytes_per_slot & 3 != 0
            || c.available_allocations == 0
            || c.available_allocations > l.max_memory_allocation_count
            || !l.non_coherent_atom_size.is_power_of_two()
        {
            return Err("Invalid upload slot count, size, atom or allocation allowance".into());
        }
        let atom = l.non_coherent_atom_size.max(4);
        let stride = c
            .bytes_per_slot
            .checked_next_multiple_of(atom)
            .ok_or("Upload stride overflow")?;
        let size = stride
            .checked_mul(c.slots as u64)
            .ok_or("Upload size overflow")?;
        let budget = c.budget_bytes.min(MAX_RESIDENT);
        if size > budget {
            return Err("Upload staging exceeds budget".into());
        }
        let graphics = c.graphics;
        if graphics.handle == vk::Queue::null() || graphics.family == vk::QUEUE_FAMILY_IGNORED {
            return Err("Invalid graphics queue".into());
        }
        // Keep 1.0 and same-family transfers on the exact graphics queue.
        let copy = c
            .transfer
            .filter(|q| c.timeline && q.family != graphics.family)
            .unwrap_or(graphics);
        let split = copy.family != graphics.family;
        if copy.handle == vk::Queue::null()
            || copy.family == vk::QUEUE_FAMILY_IGNORED
            || (split && copy.handle == graphics.handle)
        {
            return Err("Invalid transfer queue".into());
        }
        Ok(Self {
            stride,
            atom,
            size,
            budget,
            copy,
            split,
        })
    }

    /// Round only the dirty prefix. The unused end of a large slot does not
    /// need host cache maintenance. Both ends are isolated from adjacent slots.
    pub fn dirty_range(&self, slot: usize, used: u64) -> Result<(u64, u64)> {
        let start = (slot as u64)
            .checked_mul(self.stride)
            .filter(|&offset| offset < self.size)
            .ok_or("Invalid upload slot")?;
        if used == 0 || used > self.stride {
            return Err("Invalid upload dirty prefix".into());
        }
        // stride was rounded up to atom and checked against the budget.
        Ok((start, used.next_multiple_of(self.atom)))
    }

    pub fn check(&self, req: vk::MemoryRequirements) -> Result<()> {
        if req.size < self.size || req.size > self.budget || req.memory_type_bits == 0 {
            return Err("Upload memory requirements exceed allowance".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Job {
    pub image: vk::Image,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub mips: u32,
    pub offset: u64,
}

impl Job {
    pub fn checked(
        src: &Image<'_>,
        limits: &vk::PhysicalDeviceLimits,
        capacity: u64,
    ) -> Result<Self> {
        let Image {
            image,
            format,
            width,
            height,
            layers,
            mip_levels,
            bytes,
        } = *src;
        let longest = width.max(height);
        let levels = u32::BITS - longest.leading_zeros();
        if image == vk::Image::null()
            || !matches!(
                format,
                vk::Format::R8G8B8A8_UNORM | vk::Format::R8G8B8A8_SRGB
            )
            || width == 0
            || height == 0
            || layers == 0
            || longest > limits.max_image_dimension2_d
            || layers > limits.max_image_array_layers
            || !(1..=levels).contains(&mip_levels)
        {
            return Err("Invalid RGBA8 upload image, dimensions, layers or mip count".into());
        }
        let mut total = 0u64;
        for level in 0..mip_levels {
            let size = u64::from((width >> level).max(1))
                .checked_mul(u64::from((height >> level).max(1)))
                .and_then(|n| n.checked_mul(u64::from(layers)))
                .and_then(|n| n.checked_mul(4))
                .ok_or("RGBA8 upload size overflow")?;
            if level == 0 && size > native_assets::cache::MAX_TEXTURE_BYTES as u64 {
                return Err("Texture base image byte budget exceeded".into());
            }
            total = total.checked_add(size).ok_or("RGBA8 mip offset overflow")?;
        }
        if total > capacity || total > MAX_CHAIN || total != bytes.len() as u64 {
            return Err("RGBA8 byte count or upload slot capacity".into());
        }
        Ok(Self {
            image,
            width,
            height,
            layers,
            mips: mip_levels,
            offset: 0,
        })
    }

    pub fn range(self) -> vk::ImageSubresourceRange {
        vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(self.mips)
            .layer_count(self.layers)
    }

    pub fn regions(self, out: &mut [vk::BufferImageCopy; 32]) -> &[vk::BufferImageCopy] {
        let mut offset = self.offset;
        for level in 0..self.mips {
            let width = (self.width >> level).max(1);
            let height = (self.height >> level).max(1);
            out[level as usize] = vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .mip_level(level)
                        .layer_count(self.layers),
                )
                .image_extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                });
            // Every level and the entire slot were admitted before recording.
            offset += u64::from(width) * u64::from(height) * u64::from(self.layers) * 4;
        }
        &out[..self.mips as usize]
    }
}

/// The capacity counts logical bytes. Padding between slots belongs solely
/// to the preceding slot, so a flush cannot touch another submission.
pub(super) fn append(used: u64, len: u64, count: usize, cap: u64) -> Option<u64> {
    let end = used.checked_add(len)?;
    (count < MAX_IMAGES && end <= cap).then_some(end)
}
