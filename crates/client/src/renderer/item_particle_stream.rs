//! A single in-flight frame with disjoint windows for three cameras.
//! Renderer owns the fence, host dependency, memory policy and submission.
use crate::{
    item_billboards::{INDICES, Quad},
    item_emitters::MAX_OUTPUT,
    item_particle_draw::{self as draw, BufferRange, INDEX_BYTES, MAX_VERTEX_BYTES},
};
use ash::vk;
use std::{
    cell::{RefCell, RefMut},
    mem::MaybeUninit,
    ptr::NonNull,
};

#[cfg(test)]
#[path = "item_particle_stream/tests.rs"]
mod tests;

const STARTS: [u64; 3] = [
    INDEX_BYTES,
    INDEX_BYTES + MAX_VERTEX_BYTES,
    INDEX_BYTES + 2 * MAX_VERTEX_BYTES,
];
pub const BUFFER_BYTES: vk::DeviceSize = INDEX_BYTES + 3 * MAX_VERTEX_BYTES;
const _: () = {
    assert!(BUFFER_BYTES <= isize::MAX as u64);
    assert!(INDEX_BYTES.is_multiple_of(4) && MAX_VERTEX_BYTES.is_multiple_of(4));
    assert!(size_of::<Quad>() == 4 * (4 + 2 + 4) * size_of::<f32>());
};

type Byte = MaybeUninit<u8>;
type Setup<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidStorage,
    FrameInUse,
    InvalidIndices,
    TooManyQuads,
    OverlappingWindows,
    InvalidDraw(draw::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "particle stream: {self:?}")
    }
}
impl std::error::Error for Error {}

/// Use the three arguments together for this camera's ParticleDraw::record.
#[derive(Debug)]
pub struct Batch {
    pub vertices: BufferRange,
    pub indices: BufferRange,
    pub quads: usize,
}

/// The stream retains no previous counts. The exclusive borrow lasts through
/// drop of this frame. Raw handles still require GPU synchronization.
#[derive(Debug)]
pub struct Frame<'a> {
    batches: [Batch; 3],
    _mapping: RefMut<'a, NonNull<Byte>>,
}

impl Frame<'_> {
    pub fn world(&self) -> &Batch {
        &self.batches[0]
    }
    pub fn hands(&self) -> &Batch {
        &self.batches[1]
    }
    pub fn portrait(&self) -> &Batch {
        &self.batches[2]
    }
}

fn bytes<T: Copy>(values: &[T]) -> &[Byte] {
    // SAFETY: byte alignment is one, MaybeUninit permits padding, and the
    // slice borrows exactly the same storage. Only u16 and Quad are copied.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), size_of_val(values)) }
}

fn install_indices(dst: &mut [Byte], indices: &[u16]) -> Result<(), Error> {
    // Every prefix of n quads must refer only to its own 4*n vertices.
    if indices.len() != INDICES.len()
        || indices
            .iter()
            .enumerate()
            .any(|(i, &index)| usize::from(index) / 4 != i / 6)
    {
        return Err(Error::InvalidIndices);
    }
    dst.get_mut(..INDEX_BYTES as usize)
        .ok_or(Error::InvalidStorage)?
        .copy_from_slice(bytes(indices));
    Ok(())
}

fn write_frame(
    buffer: vk::Buffer,
    dst: &mut [Byte],
    starts: [u64; 3],
    inputs: [&[Quad]; 3],
) -> Result<[Batch; 3], Error> {
    if dst.len() < BUFFER_BYTES as usize || buffer == vk::Buffer::null() {
        return Err(Error::InvalidStorage);
    }
    let indices = BufferRange {
        buffer,
        size: BUFFER_BYTES,
        offset: 0,
        bytes: INDEX_BYTES,
    };
    let mut previous_end = INDEX_BYTES;
    let mut prepare = |start: u64, count: usize| {
        if count > MAX_OUTPUT {
            return Err(Error::TooManyQuads);
        }
        if start < previous_end {
            return Err(Error::OverlappingWindows);
        }
        previous_end = start
            .checked_add(MAX_VERTEX_BYTES)
            .filter(|&end| end <= BUFFER_BYTES)
            .ok_or(Error::InvalidStorage)?;
        // MAX_OUTPUT bounds the product by GPU-064's MAX_VERTEX_BYTES.
        let vertices = BufferRange {
            offset: start,
            bytes: (count * size_of::<Quad>()) as u64,
            ..indices
        };
        draw::validate(vertices, indices, count).map_err(Error::InvalidDraw)?;
        Ok(Batch {
            vertices,
            indices,
            quads: count,
        })
    };
    let batches = [
        prepare(starts[0], inputs[0].len())?,
        prepare(starts[1], inputs[1].len())?,
        prepare(starts[2], inputs[2].len())?,
    ];
    // No writes until even the last camera passes preflight. Leave all tails
    // untouched and expose only the current prefix to the draw module.
    for (batch, src) in batches.iter().zip(inputs) {
        if !src.is_empty() {
            let start = batch.vertices.offset as usize;
            dst[start..start + size_of_val(src)].copy_from_slice(bytes(src));
        }
    }
    Ok(batches)
}

fn buffer_info() -> vk::BufferCreateInfo<'static> {
    vk::BufferCreateInfo::default()
        .size(BUFFER_BYTES)
        .usage(vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
}

fn allocation_info(
    req: vk::MemoryRequirements,
    select: impl FnOnce(vk::MemoryRequirements, vk::MemoryPropertyFlags) -> Setup<u32>,
) -> Setup<vk::MemoryAllocateInfo<'static>> {
    if req.size < BUFFER_BYTES || !req.alignment.is_power_of_two() || req.memory_type_bits == 0 {
        return Err("invalid particle buffer memory requirements".into());
    }
    let flags = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    let kind = select(req, flags)?;
    if req.memory_type_bits & 1u32.checked_shl(kind).unwrap_or(0) == 0 {
        return Err("incompatible particle memory type index".into());
    }
    Ok(vk::MemoryAllocateInfo::default()
        .allocation_size(req.size)
        .memory_type_index(kind))
}

#[derive(Default)]
struct Storage {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    allocation_bytes: u64,
    mapped: Option<RefCell<NonNull<Byte>>>,
}

#[derive(Debug, PartialEq, Eq)]
enum Release {
    Unmap(vk::DeviceMemory),
    Buffer(vk::Buffer),
    Memory(vk::DeviceMemory),
}

impl Storage {
    fn release(&mut self, mut free: impl FnMut(Release)) {
        let old = std::mem::take(self);
        if old.mapped.is_some() {
            free(Release::Unmap(old.memory));
        }
        if old.buffer != vk::Buffer::null() {
            free(Release::Buffer(old.buffer));
        }
        if old.memory != vk::DeviceMemory::null() {
            free(Release::Memory(old.memory));
        }
    }

    // A shared stream borrow lets ground.record(&Renderer, ...) run while
    // the frame exists. Only the mapping needs an exclusive CPU lease.
    unsafe fn upload(&self, inputs: [&[Quad]; 3]) -> Result<Frame<'_>, Error> {
        let mapping = self
            .mapped
            .as_ref()
            .ok_or(Error::InvalidStorage)?
            .try_borrow_mut()
            .map_err(|_| Error::FrameInUse)?;
        // SAFETY: this live mapping spans the logical buffer. The caller
        // retired GPU reads, and the lease excludes overlapping host writes.
        let dst =
            unsafe { std::slice::from_raw_parts_mut(mapping.as_ptr(), BUFFER_BYTES as usize) };
        let batches = write_frame(self.buffer, dst, STARTS, inputs)?;
        Ok(Frame {
            batches,
            _mapping: mapping,
        })
    }
}

/// One exclusive, persistently mapped buffer on the renderer thread.
pub struct ParticleStream {
    device: ash::Device,
    storage: Storage,
}

impl ParticleStream {
    /// Allocate once and upload the shared indices. The callback admits one
    /// actual allocation and selects a compatible memory type in Renderer.
    ///
    /// # Safety
    /// Keep the device and dispatch alive until drop. The callback must
    /// enforce the supplied property flags on this physical device and check
    /// the device budget. Retire all references before drop or replacement.
    pub unsafe fn new(
        device: &ash::Device,
        select: impl FnOnce(vk::MemoryRequirements, vk::MemoryPropertyFlags) -> Setup<u32>,
    ) -> Setup<Self> {
        let mut owner = Self {
            device: device.clone(),
            storage: Storage::default(),
        };
        let s = &mut owner.storage;
        // SAFETY: exclusive setup on a live device. Each acquisition is
        // registered before the next fallible operation. Binding at zero
        // satisfies the alignment requirement, including allocation padding.
        unsafe {
            s.buffer = device.create_buffer(&buffer_info(), None)?;
            let req = device.get_buffer_memory_requirements(s.buffer);
            let info = allocation_info(req, select)?;
            s.memory = device.allocate_memory(&info, None)?;
            s.allocation_bytes = req.size;
            device.bind_buffer_memory(s.buffer, s.memory, 0)?;
            let ptr = device.map_memory(s.memory, 0, BUFFER_BYTES, vk::MemoryMapFlags::empty())?;
            let Some(mapped) = NonNull::new(ptr.cast::<Byte>()) else {
                device.unmap_memory(s.memory);
                return Err(Error::InvalidStorage.into());
            };
            s.mapped = Some(RefCell::new(mapped));
            let dst = std::slice::from_raw_parts_mut(mapped.as_ptr(), BUFFER_BYTES as usize);
            install_indices(dst, &INDICES)?;
        }
        Ok(owner)
    }

    pub fn allocation_bytes(&self) -> vk::DeviceSize {
        self.storage.allocation_bytes
    }
    pub fn buffer(&self) -> vk::Buffer {
        self.storage.buffer
    }

    /// Supply exactly the three live prefixes, including empty slices. Use
    /// only the returned frame for this submission. No map or allocation here.
    ///
    /// # Safety
    /// Wait for the previous frame fence before borrowing the mapping. Record
    /// the host-write dependency before rendering. Keep the stream unchanged
    /// until all uses finish and never resubmit commands for an earlier frame.
    pub unsafe fn upload(
        &self,
        world: &[Quad],
        hands: &[Quad],
        portrait: &[Quad],
    ) -> Result<Frame<'_>, Error> {
        // SAFETY: new established a coherent mapping and the caller has
        // completed all device access. No flush or queue operation is needed here.
        unsafe { self.storage.upload([world, hands, portrait]) }
    }
}

impl Drop for ParticleStream {
    fn drop(&mut self) {
        // SAFETY: failed setup has no submissions. Otherwise the caller has
        // retired uses and kept the device alive, as required by new.
        self.storage.release(|step| unsafe {
            match step {
                Release::Unmap(m) => self.device.unmap_memory(m),
                Release::Buffer(b) => self.device.destroy_buffer(b, None),
                Release::Memory(m) => self.device.free_memory(m, None),
            }
        });
    }
}
