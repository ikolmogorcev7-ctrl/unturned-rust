//! Optional held-material table in the immutable vertex buffer. Descriptor
//! offset zero also satisfies devices with large storage alignment. The
//! shader skips the leading guard and sees only the validated table range.
use super::{Buffer, DeviceContext, GUARD, Result};
use ash::vk;

pub(super) struct Table {
    device: ash::Device,
    pool: vk::DescriptorPool,
    pub(super) layout: vk::DescriptorSetLayout,
    pub(super) set: vk::DescriptorSet,
    pub(super) vertex_start: u64,
}

impl Table {
    pub(super) fn new(ctx: &DeviceContext, buffer: &Buffer, len: usize) -> Result<Self> {
        if !ctx.storage_buffer_class {
            return Err("Held material table requires VK_KHR_storage_buffer_storage_class".into());
        }
        let range = (GUARD + len) as u64;
        // SAFETY: immutable capabilities of this live renderer's physical device.
        let limits = unsafe {
            ctx.base
                .instance
                .get_physical_device_properties(ctx.physical)
        }
        .limits;
        if range > u64::from(limits.max_storage_buffer_range)
            || limits.max_bound_descriptor_sets < 2
            || limits.max_descriptor_set_storage_buffers < 1
            || limits.max_per_stage_descriptor_storage_buffers < 1
            || limits.max_per_stage_resources < 3
        {
            return Err("Unsupported held material table limits".into());
        }
        let device = &ctx.device;
        let mut owner = Self {
            device: device.clone(),
            pool: vk::DescriptorPool::null(),
            layout: vk::DescriptorSetLayout::null(),
            set: vk::DescriptorSet::null(),
            vertex_start: range,
        };
        let ty = vk::DescriptorType::STORAGE_BUFFER;
        let binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(ty)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)];
        let sizes = [vk::DescriptorPoolSize::default().ty(ty).descriptor_count(1)];
        // SAFETY: descriptors refer to a bounded range of the retained buffer.
        // Surface owns both and is released only after completion. On failure
        // Drop releases the completed steps without touching the old surface.
        unsafe {
            owner.layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding),
                None,
            )?;
            owner.pool = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            owner.set = device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(owner.pool)
                    .set_layouts(&[owner.layout]),
            )?[0];
            let infos = [vk::DescriptorBufferInfo::default()
                .buffer(buffer.buffer)
                .offset(0)
                .range(range)];
            device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(owner.set)
                    .dst_binding(0)
                    .descriptor_type(ty)
                    .buffer_info(&infos)],
                &[],
            );
        }
        Ok(owner)
    }
}
impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: the owner is dropped before its buffer and live device.
        unsafe {
            self.device.destroy_descriptor_pool(self.pool, None);
            self.device.destroy_descriptor_set_layout(self.layout, None);
        }
    }
}

fn words(v: &[u8]) -> [u32; 4] {
    std::array::from_fn(|i| u32::from_ne_bytes(v[i * 4..i * 4 + 4].try_into().unwrap()))
}
fn rect([x, y, w, h]: [u32; 4]) -> bool {
    w > 0
        && h > 0
        && x.checked_add(w).is_some_and(|end| end <= 512)
        && y.checked_add(h).is_some_and(|end| end <= 512)
}

pub(super) fn validate(data: &[u8], prefix: usize, count: usize) -> Result<()> {
    if !(16..=256 * 1024).contains(&prefix)
        || !prefix.is_multiple_of(16)
        || data.len() > 2 * 1024 * 1024
        || data.len() < prefix
        || Some(data.len() - prefix) != count.checked_mul(16)
    {
        return Err("Invalid held stream length".into());
    }
    let (meta, vertices) = data.split_at(prefix);
    let [m, a, 0, 0] = words(meta) else {
        return Err("Reserved held header bits".into());
    };
    let (m, a) = (m as usize, a as usize);
    if !(1..=1024).contains(&m) || !(m..=16384).contains(&a) || (1 + 3 * m + a) * 16 != prefix {
        return Err("Invalid held table length".into());
    }
    let (materials, addresses) = meta[16..].split_at(m * 48);
    for (row, header) in materials
        .as_chunks::<48>()
        .0
        .iter()
        .zip(addresses.as_chunks::<16>().0)
    {
        let [flags, mode, cutoff, family] = words(&row[32..]);
        let [first, n, _, _] = words(header);
        let region = words(row);
        if (flags == 0 && region != [0; 4])
            || (flags != 0 && (flags & !63 != 0 || flags & 3 != 3 || !rect(region)))
            || mode > 1
            || !(0.0..=1.0).contains(&f32::from_bits(cutoff))
            || !matches!((family, mode, flags & 1), (45 | 46, _, _) | (0x802d, 1, 1))
            || words(&row[16..])
                .iter()
                .any(|&v| !(0.0..=1.0).contains(&f32::from_bits(v)))
            || header[8..] != [0; 8]
            || (n == 0 && first != 0)
            || (n > 0 && (first < m as u32 || flags & 32 == 0))
            || n > 9
            || first.checked_add(n).is_none_or(|end| end > a as u32)
        {
            return Err("Invalid held material".into());
        }
        let [_, _, mut w, mut h] = region;
        if flags & 32 != 0 && n != w.max(h).ilog2() {
            return Err("Incomplete held mip chain".into());
        }
        for i in first..first + n {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            if words(&addresses[i as usize * 16..])[2..] != [w, h] {
                return Err("Invalid held mip dimensions".into());
            }
        }
    }
    if addresses[m * 16..]
        .as_chunks::<16>()
        .0
        .iter()
        .any(|r| !rect(words(r)))
    {
        return Err("Invalid held mip address".into());
    }
    for vertex in vertices.as_chunks::<16>().0 {
        let [u, v, _, id] = words(vertex);
        if !f32::from_bits(u).is_finite()
            || !f32::from_bits(v).is_finite()
            || (id != u32::MAX && id >= m as u32)
        {
            return Err("Invalid held vertex".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stream() -> Vec<u8> {
        let mut words = vec![
            [1u32, 2, 0, 0],
            [510, 0, 2, 1],
            [1f32.to_bits(); 4],
            [35, 1, 0.2f32.to_bits(), 45],
            [1, 1, 0, 0],
            [511, 0, 1, 1],
            [0, 0, u32::MAX, u32::MAX],
            [0, 0, 0, 0],
            [0, 0, 0, 0],
        ];
        words[7][0] = (-2.0f32).to_bits();
        words
            .into_iter()
            .flatten()
            .flat_map(u32::to_ne_bytes)
            .collect()
    }
    #[test]
    fn decal_pass_requires_verified_family_texture_and_cutout() {
        let mut bytes = stream();
        let family = 0x802du32;
        bytes[60..64].copy_from_slice(&family.to_ne_bytes());
        validate(&bytes, 96, 3).unwrap();
        for (word, value) in [(15, family + 1), (13, 0), (12, 0)] {
            let mut bad = bytes.clone();
            bad[word * 4..word * 4 + 4].copy_from_slice(&value.to_ne_bytes());
            assert!(validate(&bad, 96, 3).is_err());
        }
    }

    #[test]
    fn validates_guarded_table_before_device_access() {
        let bytes = stream();
        validate(&bytes, 96, 3).unwrap();
        for (i, v) in [
            (0, 0),
            (1, 3),
            (3, 1),
            (4, 511),
            (5, u32::MAX),
            (7, 0),
            (8, u32::MAX),
            (12, 1),
            (12, 3),
            (13, 2),
            (14, f32::NAN.to_bits()),
            (15, 0),
            (16, 0),
            (17, 2),
            (18, 1),
            (20, 512),
            (21, 512),
            (23, 2),
            (22, 0),
            (23, 513),
            (31, 1),
            (32, u32::MAX),
        ] {
            let mut bad = bytes.clone();
            bad[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
            assert!(validate(&bad, 96, 3).is_err(), "word {i}");
        }
        for prefix in [0, 12, 16, 92, 112, usize::MAX] {
            assert!(validate(&bytes, prefix, 3).is_err());
        }
        assert!(validate(&bytes[..bytes.len() - 1], 96, 3).is_err());
        assert!(validate(&bytes, 96, usize::MAX).is_err());
    }
}
