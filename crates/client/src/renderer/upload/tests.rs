use super::*;
use ash::vk::Handle;
use std::{hint::black_box, time::Instant};

fn config() -> Config {
    Config {
        graphics: Queue {
            handle: vk::Queue::from_raw(1),
            family: 3,
        },
        transfer: Some(Queue {
            handle: vk::Queue::from_raw(2),
            family: 7,
        }),
        timeline: true,
        slots: 2,
        bytes_per_slot: 400,
        budget_bytes: 4096,
        available_allocations: 1,
    }
}
fn limits() -> vk::PhysicalDeviceLimits {
    vk::PhysicalDeviceLimits {
        max_memory_allocation_count: 32,
        max_image_dimension2_d: 65536,
        max_image_array_layers: 2048,
        non_coherent_atom_size: 256,
        ..Default::default()
    }
}
fn image(bytes: &[u8]) -> Image<'_> {
    Image {
        image: vk::Image::from_raw(7),
        format: vk::Format::R8G8B8A8_SRGB,
        width: 7,
        height: 3,
        layers: 2,
        mip_levels: 3,
        bytes,
    }
}

#[test]
fn checked_admission_and_atom_separation() {
    let c = config();
    let mut l = limits();
    let layout = Layout::new(c, &l).unwrap();
    assert_eq!((layout.stride, layout.size), (512, 1024));
    let req = vk::MemoryRequirements {
        size: 4096,
        alignment: 64,
        memory_type_bits: 1,
    };
    layout.check(req).unwrap();
    for size in [0, 1023, 4097, u64::MAX] {
        assert!(
            layout
                .check(vk::MemoryRequirements { size, ..req })
                .is_err()
        );
    }
    for bad in [
        Config { slots: 0, ..c },
        Config { slots: 5, ..c },
        Config {
            bytes_per_slot: 0,
            ..c
        },
        Config {
            bytes_per_slot: 399,
            ..c
        },
        Config {
            bytes_per_slot: 64 * 1024 * 1024 + 4,
            budget_bytes: u64::MAX,
            ..c
        },
        Config {
            slots: 3,
            bytes_per_slot: 64 * 1024 * 1024,
            budget_bytes: u64::MAX,
            ..c
        },
        Config {
            available_allocations: 0,
            ..c
        },
        Config {
            available_allocations: 33,
            ..c
        },
        Config {
            budget_bytes: 1023,
            ..c
        },
        Config {
            transfer: Some(Queue {
                family: 15,
                ..c.graphics
            }),
            ..c
        },
    ] {
        assert!(Layout::new(bad, &l).is_err());
    }
    l.non_coherent_atom_size = 1 << 63;
    assert!(Layout::new(c, &l).is_err());
    l.non_coherent_atom_size = 0;
    assert!(Layout::new(c, &l).is_err());
}

#[test]
fn flush_only_written_atoms_within_one_slot() {
    let l = Layout::new(config(), &limits()).unwrap();
    for (used, rounded) in [(4, 256), (256, 256), (260, 512), (400, 512)] {
        assert_eq!(l.dirty_range(0, used).unwrap(), (0, rounded));
        assert_eq!(l.dirty_range(1, used).unwrap(), (512, rounded));
    }
    for (slot, used) in [(0, 0), (0, 513), (1, u64::MAX), (2, 4), (usize::MAX, 4)] {
        assert!(l.dirty_range(slot, used).is_err());
    }
}

#[test]
fn memory_bits_and_coherence() {
    let mut p = vk::PhysicalDeviceMemoryProperties {
        memory_type_count: 3,
        ..Default::default()
    };
    p.memory_types[0].property_flags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
    p.memory_types[1].property_flags = vk::MemoryPropertyFlags::HOST_VISIBLE;
    p.memory_types[2].property_flags =
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    assert_eq!(staging::select_memory(&p, 7).unwrap(), (2, true));
    assert_eq!(staging::select_memory(&p, 3).unwrap(), (1, false));
    assert!(staging::select_memory(&p, 1).is_err());
}

#[test]
fn regions_are_level_major_exact_and_aligned() {
    for format in [vk::Format::R8G8B8A8_UNORM, vk::Format::R8G8B8A8_SRGB] {
        let input = Image {
            format,
            ..image(&[7; 200])
        };
        let mut job = Job::checked(&input, &limits(), 200).unwrap();
        job.offset = 512 + 200;
        let mut regions = [vk::BufferImageCopy::default(); 32];
        let r = job.regions(&mut regions);
        assert_eq!(r.len(), 3);
        for (i, (w, h, relative)) in [(7, 3, 0), (3, 1, 168), (1, 1, 192)]
            .into_iter()
            .enumerate()
        {
            let c = r[i];
            assert_eq!(c.buffer_offset, 712 + relative);
            assert_eq!(
                (
                    c.image_extent.width,
                    c.image_extent.height,
                    c.image_extent.depth
                ),
                (w, h, 1)
            );
            assert_eq!(c.image_subresource.mip_level, i as u32);
            assert_eq!(c.image_subresource.layer_count, 2);
            assert_eq!(
                c.buffer_row_length | c.buffer_image_height | c.image_subresource.base_array_layer,
                0
            );
        }
    }
    let one = Image {
        width: 1,
        height: 1,
        layers: 1,
        mip_levels: 1,
        ..image(&[0; 4])
    };
    Job::checked(&one, &limits(), 4).unwrap();
    let row = Image {
        width: 1,
        height: 9,
        layers: 1,
        mip_levels: 4,
        ..image(&[0; 64])
    };
    Job::checked(&row, &limits(), 64).unwrap();
}

#[test]
fn bad_sources_rejected_before_copy() {
    let src = image(&[1; 200]);
    for bad in [
        image(&[0; 199]),
        image(&[0; 201]),
        Image {
            image: vk::Image::null(),
            ..src
        },
        Image {
            format: vk::Format::B8G8R8A8_SRGB,
            ..src
        },
        Image { width: 0, ..src },
        Image { height: 0, ..src },
        Image { layers: 0, ..src },
        Image {
            layers: 2049,
            ..src
        },
        Image {
            mip_levels: 0,
            ..src
        },
        Image {
            mip_levels: 4,
            ..src
        },
        Image {
            width: 65537,
            ..src
        },
        Image {
            width: 65536,
            height: 65536,
            ..src
        },
    ] {
        assert!(Job::checked(&bad, &limits(), 400).is_err());
    }
    assert!(Job::checked(&src, &limits(), 199).is_err());
    let l = vk::PhysicalDeviceLimits {
        max_image_dimension2_d: u32::MAX,
        ..limits()
    };
    assert!(
        Job::checked(
            &Image {
                width: u32::MAX,
                height: u32::MAX,
                ..src
            },
            &l,
            400
        )
        .is_err()
    );
    assert_eq!(plan::append(200, 200, 1, 400), Some(400));
    assert_eq!(plan::append(400, 4, 2, 400), None);
    assert_eq!(plan::append(0, 4, 64, 400), None);
    assert_eq!(plan::append(u64::MAX, 1, 0, u64::MAX), None);
}

#[test]
fn ownership_is_paired_or_ignored() {
    let c = config();
    let job = Job::checked(&image(&[0; 200]), &limits(), 400).unwrap();
    let split = Layout::new(c, &limits()).unwrap();
    assert!(split.split);
    let (release, acquire) = sync::finish(job, split.copy.family, c.graphics.family);
    let acquire = acquire.unwrap();
    for b in [release, acquire] {
        assert_eq!(b.image, job.image);
        assert_eq!((b.src_queue_family_index, b.dst_queue_family_index), (7, 3));
        assert_eq!(b.old_layout, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        assert_eq!(b.new_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        assert_eq!(b.subresource_range.level_count, 3);
        assert_eq!(b.subresource_range.layer_count, 2);
        assert_eq!(b.subresource_range.aspect_mask, vk::ImageAspectFlags::COLOR);
    }
    assert_eq!(release.src_access_mask, vk::AccessFlags::TRANSFER_WRITE);
    assert!(release.dst_access_mask.is_empty());
    assert!(acquire.src_access_mask.is_empty());
    assert_eq!(acquire.dst_access_mask, vk::AccessFlags::SHADER_READ);
    for one in [
        Config {
            timeline: false,
            ..c
        },
        Config {
            transfer: None,
            ..c
        },
        Config {
            transfer: Some(c.graphics),
            ..c
        },
    ] {
        let layout = Layout::new(one, &limits()).unwrap();
        assert!(!layout.split);
        assert_eq!(layout.copy.handle, c.graphics.handle);
        let (b, a) = sync::finish(job, layout.copy.family, c.graphics.family);
        assert!(a.is_none());
        assert_eq!(b.src_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
        assert_eq!(b.dst_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
        assert_eq!(b.dst_access_mask, vk::AccessFlags::SHADER_READ);
    }
}

#[test]
fn partial_submit_retry_and_completion() {
    let mut p = Progress {
        phase: Phase::Open,
        value: 2,
    };
    let mut submits = 0;
    assert!(
        p.submit(true, &mut submits, |_, _| Err(
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
        ))
        .is_err()
    );
    assert_eq!((p.phase, p.pending(), submits), (Phase::Open, None, 0));
    let mut calls = Vec::new();
    assert!(
        p.submit(true, &mut submits, |acquire, v| {
            calls.push((acquire, v));
            if acquire {
                Err(vk::Result::ERROR_OUT_OF_HOST_MEMORY)
            } else {
                Ok(())
            }
        })
        .is_err()
    );
    assert_eq!(
        (p.phase, p.pending(), submits),
        (Phase::Released, Some(1), 1)
    );
    assert!(!p.ready(2, |_| panic!("premature query")).unwrap());
    p.submit(true, &mut submits, |a, v| {
        calls.push((a, v));
        Ok(())
    })
    .unwrap();
    assert_eq!(calls, [(false, 1), (true, 2), (true, 2)]);
    assert_eq!(
        (p.phase, p.pending(), submits),
        (Phase::Submitted, Some(2), 2)
    );
    assert!(!p.ready(2, |_| Ok(false)).unwrap());
    assert!(p.ready(2, |_| Err(vk::Result::ERROR_DEVICE_LOST)).is_err());
    assert_eq!(p.pending(), Some(2));
    assert!(p.ready(2, |v| Ok(v == 2)).unwrap());
    assert_eq!(p.pending(), None);
}

#[test]
fn recycled_slot_cannot_complete_later_generation() {
    let mut p = Progress::default();
    let mut submits = 0;
    for n in 1..=64 {
        p.value = p.next().unwrap();
        p.phase = Phase::Open;
        p.submit(false, &mut submits, |acquire, v| {
            assert!(!acquire);
            assert_eq!(v, n * 2);
            Ok(())
        })
        .unwrap();
        if n > 1 {
            assert!(p.ready(2, |_| panic!("old fence")).unwrap());
        }
        for invalid in [0, n * 2 - 1, n * 2 + 2] {
            assert!(p.ready(invalid, |_| Ok(true)).is_err());
        }
        assert_eq!(p.phase, Phase::Submitted);
        assert!(p.ready(n * 2, |_| Ok(true)).unwrap());
    }
    assert_eq!(submits, 64);
    p.value = u64::MAX - 1;
    assert!(p.next().is_err());
}

// CPU only. Compare the old per-image region Vec with validation + bounded
// staging and region generation. A reusable host sink models mapped writes.
// No timing of command recording, allocation by a driver or GPU execution.
#[test]
fn preparation_cost() {
    const BYTES: usize = 10928; // 32x16 RGBA8, 4 layers, 6 levels
    let bytes: Vec<_> = (0..BYTES).map(|i| (i % 251) as u8).collect();
    let mut dst = vec![0u8; BYTES * 64];
    let limits = limits();
    let cap = dst.len() as u64;
    let levels = [
        (32, 16, 0),
        (16, 8, 8192),
        (8, 4, 10240),
        (4, 2, 10752),
        (2, 1, 10880),
        (1, 1, 10912),
    ];
    for n in [1, 8, 32, 64] {
        let inputs: Vec<_> = (0..n)
            .map(|i| Image {
                image: vk::Image::from_raw(i as u64 + 1),
                width: 32,
                height: 16,
                layers: 4,
                mip_levels: 6,
                ..image(&bytes)
            })
            .collect();
        // Compare successful submit counts for a batch that fits one slot.
        // This is the actual phase machine with a CPU stand-in for vkQueueSubmit.
        for split in [false, true] {
            let mut submits = 0;
            let mut p = Progress {
                phase: Phase::Open,
                value: 2,
            };
            p.submit(split, &mut submits, |_, _| Ok(())).unwrap();
            assert_eq!(submits, if split { 2 } else { 1 });
        }
        let mut jobs = Vec::with_capacity(plan::MAX_IMAGES);
        let mut sample = |batch: bool, repeat: usize| {
            let start = Instant::now();
            for _ in 0..repeat {
                let mut used = 0;
                jobs.clear();
                for (i, input) in black_box(&inputs).iter().enumerate() {
                    if batch {
                        let mut job = Job::checked(input, &limits, cap).unwrap();
                        let end =
                            plan::append(used, input.bytes.len() as u64, jobs.len(), cap).unwrap();
                        job.offset = used;
                        dst[used as usize..end as usize].copy_from_slice(input.bytes);
                        used = end;
                        jobs.push(job);
                    } else {
                        dst[i * BYTES..(i + 1) * BYTES].copy_from_slice(input.bytes);
                        let old: Vec<_> = black_box(&levels)
                            .iter()
                            .enumerate()
                            .map(|(m, &(w, h, offset))| {
                                vk::BufferImageCopy::default()
                                    .buffer_offset(offset)
                                    .image_subresource(
                                        vk::ImageSubresourceLayers::default()
                                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                                            .mip_level(m as u32)
                                            .layer_count(4),
                                    )
                                    .image_extent(vk::Extent3D {
                                        width: w,
                                        height: h,
                                        depth: 1,
                                    })
                            })
                            .collect();
                        black_box(&old);
                    }
                }
                let mut ranges = [vk::BufferImageCopy::default(); 32];
                for job in &jobs {
                    black_box(job.regions(&mut ranges));
                }
                black_box(&dst);
            }
            let ns = start.elapsed().as_nanos() as f64 / repeat as f64;
            for part in dst[..n * BYTES].as_chunks::<BYTES>().0 {
                assert_eq!(part.as_slice(), bytes);
            }
            dst.fill(0);
            ns
        };
        sample(false, 1);
        sample(true, 1);
        if std::env::var_os("UPLOAD_CPU_SAMPLES").is_some() {
            let mut old = [0.; 21];
            let mut new = [0.; 21];
            let iters = 2048 / n;
            for (i, (a, b)) in old.iter_mut().zip(&mut new).enumerate() {
                if i % 2 == 0 {
                    *a = sample(false, iters);
                    *b = sample(true, iters);
                } else {
                    *b = sample(true, iters);
                    *a = sample(false, iters);
                }
            }
            old.sort_by(f64::total_cmp);
            new.sort_by(f64::total_cmp);
            println!(
                "upload_cpu images={n} bytes={} old_ns={:.2}/{:.2} new_ns={:.2}/{:.2}",
                n * BYTES,
                old[10],
                old[19],
                new[10],
                new[19]
            );
        }
        for (i, job) in jobs.iter().enumerate() {
            let mut ranges = [vk::BufferImageCopy::default(); 32];
            for (r, &(w, h, o)) in job.regions(&mut ranges).iter().zip(&levels) {
                assert_eq!(
                    (r.image_extent.width, r.image_extent.height, r.buffer_offset),
                    (w, h, o + (i * BYTES) as u64)
                );
            }
        }
    }
}
