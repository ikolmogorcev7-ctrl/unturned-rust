//! A single mapped allocation. Slots never share a noncoherent atom.
use super::{Result, plan::Layout};
use ash::vk;
use std::ptr::NonNull;

pub(super) fn select_memory(
    props: &vk::PhysicalDeviceMemoryProperties,
    bits: u32,
) -> Result<(u32, bool)> {
    let count = props.memory_type_count.min(vk::MAX_MEMORY_TYPES as u32);
    let mut fallback = None;
    for i in 0..count {
        let flags = props.memory_types[i as usize].property_flags;
        if bits & (1 << i) == 0 || !flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE) {
            continue;
        }
        if flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT) {
            return Ok((i, true));
        }
        fallback = Some((i, false));
    }
    fallback.ok_or_else(|| "No host-visible staging memory".into())
}

pub(super) struct Staging {
    device: ash::Device,
    pub buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    mapped: Option<NonNull<u8>>,
    pub allocation: u64,
    coherent: bool,
    layout: Layout,
}

impl Staging {
    pub fn new(
        device: &ash::Device,
        props: &vk::PhysicalDeviceMemoryProperties,
        layout: Layout,
        ledger: &crate::renderer::allocations::Ledger,
    ) -> Result<Self> {
        let mut s = Self {
            device: device.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            mapped: None,
            allocation: 0,
            coherent: false,
            layout,
        };
        let info = vk::BufferCreateInfo::default()
            .size(layout.size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: Uploads::new requires a live device and matching physical
        // properties. Each acquisition is owned before the next fallible call.
        // Offset zero meets binding alignment. The copy family alone uses it.
        unsafe {
            s.buffer = device.create_buffer(&info, None)?;
            let req = device.get_buffer_memory_requirements(s.buffer);
            layout.check(req)?;
            let (index, coherent) = select_memory(props, req.memory_type_bits)?;
            s.coherent = coherent;
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(index);
            s.charge = Some(ledger.reserve(info.memory_type_index, info.allocation_size)?);
            s.memory = device.allocate_memory(&info, None)?;
            s.allocation = req.size;
            device.bind_buffer_memory(s.buffer, s.memory, 0)?;
            let ptr =
                device.map_memory(s.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?;
            s.mapped = NonNull::new(ptr.cast());
            if s.mapped.is_none() {
                device.unmap_memory(s.memory);
                return Err("Null staging mapping".into());
            }
        }
        Ok(s)
    }

    pub fn write(&mut self, offset: u64, src: &[u8]) -> Result<()> {
        if offset
            .checked_add(src.len() as u64)
            .is_none_or(|end| end > self.layout.size)
        {
            return Err("Staging write beyond allocation".into());
        }
        let ptr = self.mapped.ok_or("Missing staging mapping")?;
        // SAFETY: the scheduler writes only unsubmitted ranges in a retired
        // slot. The mapping is private, disjoint from src and <= 128 MiB.
        unsafe {
            std::ptr::copy_nonoverlapping(
                src.as_ptr(),
                ptr.as_ptr().add(offset as usize),
                src.len(),
            );
        }
        Ok(())
    }

    pub fn flush(&self, slot: usize, used: u64) -> Result<()> {
        if !self.coherent {
            let (offset, size) = self.layout.dirty_range(slot, used)?;
            let range = vk::MappedMemoryRange::default()
                .memory(self.memory)
                .offset(offset)
                .size(size);
            // SAFETY: whole allocation mapped. The slot is atom-aligned at
            // both ends and has no in-flight readers. Queue submit performs
            // the subsequent host-to-device memory domain operation.
            unsafe {
                self.device.flush_mapped_memory_ranges(&[range])?;
            }
        }
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // SAFETY: the parent retires all accepted work before field drops.
        // Partial setup has no submissions. Null handles may be destroyed.
        unsafe {
            if self.mapped.take().is_some() {
                self.device.unmap_memory(self.memory);
            }
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}
