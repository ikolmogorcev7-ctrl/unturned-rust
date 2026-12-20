//! An exclusive, coherent vertex stream. One allocation after atlas staging
//! has been freed. No additional device features, descriptor sets or submits.
use super::{DeviceContext, Packet, Result, batches::List};
use ash::vk;
use std::{cell::Cell, ptr::NonNull};

pub(super) const STRIDE: usize = size_of::<Packet>();
// Cover the character plan (300k indices) and UI. Bound resident storage
// independently of the unbounded painter list. Overflow stays inline.
pub(super) const CAPACITY: usize = 1 << 17;
const SLOT_BYTES: usize = STRIDE * CAPACITY;

pub(super) fn bytes(slots: usize) -> Result<usize> {
    match slots {
        1 | 2 => Ok(slots * SLOT_BYTES),
        _ => Err("Overlay needs one or two frame slots".into()),
    }
}

pub(super) fn offset(slot: usize, slots: usize) -> Result<usize> {
    if slot >= slots || slots > 2 {
        return Err("Invalid overlay frame slot".into());
    }
    Ok(slot * SLOT_BYTES)
}

pub(super) fn check_size(req: vk::MemoryRequirements, size: u64) -> Result<()> {
    if req.size < size || req.size > size + 1024 * 1024 || req.memory_type_bits == 0 {
        return Err("Invalid or excessive overlay memory requirements".into());
    }
    Ok(())
}

pub(super) struct Instances {
    device: ash::Device,
    pub buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<crate::renderer::allocations::Charge>,
    slots: usize,
    mapped: Cell<Option<NonNull<u8>>>,
}

impl Instances {
    pub fn new(ctx: &DeviceContext, slots: usize) -> Result<Self> {
        let size = bytes(slots)? as u64;
        let mut owner = Self {
            device: ctx.device.clone(),
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            slots,
            mapped: Cell::new(None),
        };
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::VERTEX_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: prepare_overlay admits two allocations. At this point
        // only the atlas image remains. Each success is owned before the
        // next fallible call. Offset zero meets every alignment.
        unsafe {
            owner.buffer = ctx.device.create_buffer(&info, None)?;
            let req = ctx.device.get_buffer_memory_requirements(owner.buffer);
            check_size(req, size)?;
            let flags =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let info = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(ctx.memory_type(req.memory_type_bits, flags)?);
            owner.charge = Some(
                ctx.ledger
                    .reserve(info.memory_type_index, info.allocation_size)?,
            );
            owner.memory = ctx.device.allocate_memory(&info, None)?;
            ctx.device
                .bind_buffer_memory(owner.buffer, owner.memory, 0)?;
        }
        Ok(owner)
    }

    fn map(&self) -> Result<NonNull<u8>> {
        // SAFETY: this owner is confined to the recording thread. Map
        // once on demand and keep the mapping until the renderer retires it.
        unsafe {
            let ptr = self.device.map_memory(
                self.memory,
                0,
                vk::WHOLE_SIZE,
                vk::MemoryMapFlags::empty(),
            )?;
            let Some(ptr) = NonNull::new(ptr.cast()) else {
                self.device.unmap_memory(self.memory);
                return Err("Null overlay mapping".into());
            };
            Ok(ptr)
        }
    }

    /// The caller has waited on this slot's fence. Only the multi-packet
    /// overlay writes the slot. The earlier health tint is always inline.
    pub fn stage(&self, slot: usize, list: &List<'_>) -> Result<u64> {
        let base = offset(slot, self.slots)?;
        if let Some(ptr) = mapping(&self.mapped, list.visible, || self.map())? {
            copy_spans(list, |start, packets| {
                // SAFETY: disjoint from the host list. The bounded prefix
                // stays in this completed slot. Submission makes preceding
                // coherent host writes visible to vertex input.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        packets.as_ptr().cast::<u8>(),
                        ptr.as_ptr().add(base + start * STRIDE),
                        size_of_val(packets),
                    );
                }
            });
        }
        Ok(base as u64)
    }
}

pub(super) fn mapping<T: Copy>(
    mapped: &Cell<Option<T>>,
    visible: usize,
    acquire: impl FnOnce() -> Result<T>,
) -> Result<Option<T>> {
    if visible <= 1 {
        return Ok(None);
    }
    if mapped.get().is_none() {
        mapped.set(Some(acquire()?));
    }
    Ok(mapped.get())
}

/// Instance zero comes from push constants. Avoid copying invisible panels
/// and never wrap into storage referenced by an earlier recorded draw.
pub(super) fn copy_spans(list: &List<'_>, mut copy: impl FnMut(usize, &[Packet])) {
    let mut at = 0;
    for span in list.spans() {
        let n = span.len().min(CAPACITY - at);
        let skip = usize::from(at == 0);
        if n > skip {
            copy(at + skip, &span[skip..n]);
        }
        at += n;
        if at == CAPACITY {
            break;
        }
    }
}

impl Drop for Instances {
    fn drop(&mut self) {
        // SAFETY: the renderer retires submissions before dropping the
        // pipeline. Partial installations were never submitted.
        unsafe {
            if self.mapped.take().is_some() {
                self.device.unmap_memory(self.memory);
            }
            self.device.destroy_buffer(self.buffer, None);
            self.device.free_memory(self.memory, None);
        }
    }
}
