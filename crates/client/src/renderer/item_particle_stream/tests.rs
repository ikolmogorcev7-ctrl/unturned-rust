//! Pure host memory and metadata. No Vulkan function is called.
use super::*;
use crate::item_billboards::Vertex;
use ash::vk::Handle;

const PAD: usize = 32;
const SIZE: usize = 308_736;
const SENTINEL: u8 = 0xa7;

struct Host(Vec<Byte>);

impl Host {
    fn new() -> Self {
        Self(vec![Byte::new(SENTINEL); SIZE + 2 * PAD])
    }
    fn dst(&mut self) -> &mut [Byte] {
        &mut self.0[PAD..PAD + SIZE]
    }
    fn check(&self, expected: &[u8]) {
        // SAFETY: all bytes began initialized. Only complete u16 or fully
        // initialized padding-free Quad values were copied over them.
        let actual =
            unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast::<u8>(), self.0.len()) };
        assert_eq!(actual.len(), expected.len());
        if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
            panic!("byte {i}: expected {}, got {}", expected[i], actual[i]);
        }
    }
}

fn label() -> vk::Buffer {
    vk::Buffer::from_raw(1)
}

fn quads(count: usize, base: f32) -> Vec<Quad> {
    (0..count)
        .map(|q| {
            std::array::from_fn(|i| {
                let marker = base + ((q * 4 + i) as f32);
                Vertex {
                    clip: [marker, -marker, 0.5, 1.],
                    uv: [(i & 1) as f32, (i / 2) as f32],
                    color: [0., -0., marker * 0.25, 0.75],
                }
            })
        })
        .collect()
}

// Expected bytes come from the individual fields, independent of the raw
// copy implementation and of the renderer's offset calculations.
fn encode(expected: &mut [u8], start: usize, input: &[Quad]) {
    let mut dst = PAD + start;
    for vertex in input.iter().flatten() {
        for lane in vertex.clip.into_iter().chain(vertex.uv).chain(vertex.color) {
            expected[dst..dst + 4].copy_from_slice(&lane.to_ne_bytes());
            dst += 4;
        }
    }
}

fn initialized() -> (Host, Vec<u8>) {
    let mut host = Host::new();
    let mut expected = vec![SENTINEL; SIZE + 2 * PAD];
    install_indices(host.dst(), &INDICES).unwrap();
    let mut dst = PAD;
    for q in 0..128u16 {
        for v in [0, 1, 2, 2, 3, 0] {
            expected[dst..dst + 2].copy_from_slice(&(4 * q + v).to_ne_bytes());
            dst += 2;
        }
    }
    assert_eq!(dst, PAD + 1536);
    host.check(&expected);
    (host, expected)
}

#[test]
fn one_coherent_buffer_keeps_the_actual_allocation_size() {
    let info = buffer_info();
    assert_eq!(info.size, SIZE as u64);
    assert_eq!(info.sharing_mode, vk::SharingMode::EXCLUSIVE);
    assert_eq!(
        info.usage,
        vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER
    );
    assert_eq!(STARTS, [1536, 103936, 206336]);
    assert!(STARTS.iter().all(|s| s.is_multiple_of(4)));
    assert_eq!(INDEX_BYTES, 1536);
    assert_eq!(MAX_VERTEX_BYTES, 102400);
    let req = vk::MemoryRequirements {
        size: 311296,
        alignment: 4096,
        memory_type_bits: 1 << 31,
    };
    let allocation = allocation_info(req, |actual, flags| {
        assert_eq!(actual.size, 311296);
        assert_eq!(actual.memory_type_bits, 1 << 31);
        assert_eq!(
            flags,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT
        );
        Ok(31)
    })
    .unwrap();
    assert_eq!(allocation.allocation_size, 311296);
    assert_eq!(allocation.memory_type_index, 31);
}

#[test]
fn reject_unsuitable_types_and_propagate_the_external_budget_refusal() {
    let req = vk::MemoryRequirements {
        size: BUFFER_BYTES,
        alignment: 256,
        memory_type_bits: 0b100,
    };
    for bad in [
        vk::MemoryRequirements {
            size: BUFFER_BYTES - 1,
            ..req
        },
        vk::MemoryRequirements {
            alignment: 0,
            ..req
        },
        vk::MemoryRequirements {
            alignment: 3,
            ..req
        },
        vk::MemoryRequirements {
            memory_type_bits: 0,
            ..req
        },
    ] {
        assert!(allocation_info(bad, |_, _| panic!("invalid request")).is_err());
    }
    for kind in [0, 1, 31, 32, 34, u32::MAX] {
        assert!(allocation_info(req, |_, _| Ok(kind)).is_err());
    }
    assert_eq!(
        allocation_info(req, |_, _| Err("no room".into()))
            .unwrap_err()
            .to_string(),
        "no room"
    );
}

#[test]
fn invalid_index_or_short_storage_does_not_change_any_byte() {
    let mut host = Host::new();
    let untouched = vec![SENTINEL; SIZE + 2 * PAD];
    for (at, value) in [(0, 4), (767, 512), (6, 3), (767, u16::MAX)] {
        let mut bad = INDICES;
        bad[at] = value;
        assert_eq!(
            install_indices(host.dst(), &bad),
            Err(Error::InvalidIndices)
        );
    }
    assert_eq!(
        install_indices(host.dst(), &INDICES[1..]),
        Err(Error::InvalidIndices)
    );
    assert_eq!(
        install_indices(&mut host.dst()[..1535], &INDICES),
        Err(Error::InvalidStorage)
    );
    host.check(&untouched);
}

#[test]
fn shrink_clear_repeat_and_refill_each_camera_without_touching_tails() {
    let (mut host, mut expected) = initialized();
    let inputs = [quads(640, 100.), quads(640, 5000.), quads(640, 10000.)];
    for counts in [
        [0, 0, 0],
        [1, 128, 129],
        [640; 3],
        [129, 1, 0],
        [0, 0, 0],
        [0, 0, 0],
        [128, 129, 1],
        [1, 0, 640],
        [640, 640, 640],
    ] {
        let src = std::array::from_fn(|i| &inputs[i][..counts[i]]);
        let frame = write_frame(label(), host.dst(), STARTS, src).unwrap();
        for (i, batch) in frame.iter().enumerate() {
            let start = 1536 + i * 102400;
            let (v, idx) = (batch.vertices, batch.indices);
            assert_eq!(batch.quads, counts[i]);
            assert_eq!((v.buffer, idx.buffer), (label(), label()));
            assert_eq!((v.size, idx.size), (308736, 308736));
            assert_eq!(
                (v.offset, v.bytes),
                (start as u64, (counts[i] * 160) as u64)
            );
            assert_eq!((idx.offset, idx.bytes), (0, 1536));
            draw::validate(v, idx, batch.quads).unwrap();
            assert!(draw::validate(v, idx, batch.quads + 1).is_err());
            encode(&mut expected, start, src[i]);
        }
        host.check(&expected);
    }
}

#[test]
fn invalid_camera_does_not_publish_a_partial_frame() {
    let (mut host, mut expected) = initialized();
    let data = quads(641, 40.);
    let first = &data[..1];
    let last = &data[1..2];
    write_frame(label(), host.dst(), STARTS, [first; 3]).unwrap();
    for start in [1536, 103936, 206336] {
        encode(&mut expected, start, first);
    }
    for index in 0..3 {
        let mut src = [last; 3];
        src[index] = data.as_slice();
        assert_eq!(
            write_frame(label(), host.dst(), STARTS, src).unwrap_err(),
            Error::TooManyQuads
        );
        host.check(&expected);
    }
    for (starts, error) in [
        ([1532, 103936, 206336], Error::OverlappingWindows),
        ([1536, 103932, 206336], Error::OverlappingWindows),
        ([1536, 103936, 206332], Error::OverlappingWindows),
        ([1536, 103936, 206340], Error::InvalidStorage),
        ([1536, 103936, u64::MAX - 3], Error::InvalidStorage),
        (
            [1537, 103936, 206336],
            Error::InvalidDraw(draw::Error::VertexRange),
        ),
    ] {
        assert_eq!(
            write_frame(label(), host.dst(), starts, [last; 3]).unwrap_err(),
            error
        );
        host.check(&expected);
    }
    assert_eq!(
        write_frame(label(), &mut host.dst()[..SIZE - 1], STARTS, [last; 3]).unwrap_err(),
        Error::InvalidStorage
    );
    assert_eq!(
        write_frame(vk::Buffer::null(), host.dst(), STARTS, [last; 3]).unwrap_err(),
        Error::InvalidStorage
    );
    host.check(&expected);
    let retry = write_frame(label(), host.dst(), STARTS, [&[], last, &[]]).unwrap();
    assert_eq!(retry.map(|b| b.quads), [0, 1, 0]);
    encode(&mut expected, 103936, last);
    host.check(&expected);
}

#[test]
fn ordered_groups_cross_the_batch_boundary_without_rebasing_indices_twice() {
    // GPU-063 supplies whole groups, including caller order on depth ties.
    // Label each member distinctly. Group 13 straddles the first split.
    let groups = [8, 2, 11, 0, 7, 5, 4, 10, 9, 3, 6, 1, 12];
    let prefix: Vec<_> = groups
        .into_iter()
        .flat_map(|group| quads(10, (100 * group) as f32))
        .collect();
    let (mut host, mut expected) = initialized();
    let frame = write_frame(label(), host.dst(), STARTS, [&prefix, &[], &[]]).unwrap();
    let b = &frame[0];
    draw::validate(b.vertices, b.indices, b.quads).unwrap();
    assert_eq!(b.quads, 130);
    for (chunk, inputs) in prefix.chunks(128).enumerate() {
        encode(&mut expected, 1536 + chunk * 20480, inputs);
        for (i, q) in inputs.iter().enumerate() {
            let index = 128 * chunk + i;
            let marker = 100 * groups[index / 10] + 4 * (index % 10);
            assert_eq!(q[0].clip[0], marker as f32);
        }
    }
    host.check(&expected);
}

#[test]
fn rollback_before_and_after_binding_and_mapping_only_releases_live_resources() {
    let mut host = Host::new();
    let buffer = label();
    let memory = vk::DeviceMemory::from_raw(5);
    // Creation, selection/allocation, binding, mapping, index upload, retirement.
    for stage in 0..=5 {
        let mut storage = Storage::default();
        let mut expected = Vec::new();
        if stage >= 1 {
            storage.buffer = buffer;
        }
        if stage >= 2 {
            storage.memory = memory;
            storage.allocation_bytes = 311296;
        }
        if stage >= 4 {
            storage.mapped = NonNull::new(host.dst().as_mut_ptr()).map(RefCell::new);
            expected.push(Release::Unmap(memory));
            if stage == 5 {
                install_indices(host.dst(), &INDICES).unwrap();
            }
        }
        if stage >= 1 {
            expected.push(Release::Buffer(buffer));
        }
        if stage >= 2 {
            expected.push(Release::Memory(memory));
        }
        let mut freed = Vec::new();
        storage.release(|op| freed.push(op));
        assert_eq!(freed, expected);
        assert!(storage.mapped.is_none());
        assert_eq!(storage.allocation_bytes, 0);
        storage.release(|_| panic!("double free"));
    }
}

#[test]
fn live_frame_blocks_second_upload_until_recording_is_finished() {
    let (mut host, mut expected) = initialized();
    let data = quads(641, 32.);
    let storage = Storage {
        buffer: label(),
        mapped: NonNull::new(host.dst().as_mut_ptr()).map(RefCell::new),
        ..Default::default()
    };
    // SAFETY: the exclusively owned host allocation outlives storage. No
    // aliases access its contents while a pointer may still be used.
    unsafe {
        let frame = storage.upload([&data[..129], &data[..1], &[]]).unwrap();
        assert_eq!(
            (
                frame.world().quads,
                frame.hands().quads,
                frame.portrait().quads
            ),
            (129, 1, 0)
        );
        assert_eq!(
            storage.upload([&data[500..]; 3]).unwrap_err(),
            Error::FrameInUse
        );
        drop(frame);
        assert_eq!(
            storage.upload([&[], &[], &data]).unwrap_err(),
            Error::TooManyQuads
        );
        let empty = storage.upload([&[]; 3]).unwrap();
        assert_eq!(
            (
                empty.world().quads,
                empty.hands().quads,
                empty.portrait().quads
            ),
            (0, 0, 0)
        );
    }
    encode(&mut expected, 1536, &data[..129]);
    encode(&mut expected, 103936, &data[..1]);
    host.check(&expected);
}
