use super::super::overlay_clip::Clips;
use super::*;
use std::{cell::Cell, hint::black_box, time::Instant};

fn packet(i: usize, triangle: bool) -> Packet {
    let mut p: Packet = std::array::from_fn(|j| {
        (i as u32).wrapping_mul(0x9e3779b9) ^ (j as u32).wrapping_mul(0x85ebca6b)
    });
    let mode = if triangle {
        -3.0
    } else {
        [0., 1., -1., -2., -4., -5., -6.][i % 7]
    };
    p[11] = f32::to_bits(mode);
    if triangle {
        [p[0], p[1], p[8], p[9]] = [-30., 5., 95., 95.].map(f32::to_bits);
    }
    p
}

#[test]
fn adjacent_icons_and_inspect_triangles_switch_texture_without_reordering() {
    let mut p = [[0u32; 32]; 7];
    for (i, id) in [91, 91, 92, 0, 92, 91, 91].into_iter().enumerate() {
        p[i][11] = if i < 4 { -1f32 } else { -3f32 }.to_bits();
        if id != 0 {
            p[i][11] = if i < 4 {
                (-7f32).to_bits()
            } else {
                (-8f32).to_bits()
            };
            p[i][31] = id
        }
    }
    // A legacy packet may have arbitrary data in the last word.
    p[3][31] = 0x71ca005c;
    let whole = full(p.len());
    let list = List::new(&p, &whole, None, None).unwrap();
    let mut runs = Vec::new();
    list.commands(|cmd| {
        if let Command::Draw {
            atlas,
            count,
            vertices,
            ..
        } = cmd
        {
            runs.push((atlas, count, vertices))
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(
        runs,
        [(91, 2, 4), (92, 1, 4), (0, 1, 4), (92, 1, 3), (91, 2, 3)]
    );
}
fn full(n: usize) -> [Batch; 1] {
    [Batch {
        packets: 0..n,
        clip: Clip::Full,
    }]
}

#[derive(Debug, PartialEq)]
enum Event {
    Clear([f32; 4]),
    Primitive(Clip, u32, Packet),
    Steam,
    Restore,
}

// Original individual pushes and strips. Do not derive expected visibility,
// transitions, primitive order or payloads from the new stream.
fn reference(p: &[Packet], parts: &[Batch], steam: Option<usize>) -> Vec<Event> {
    let mut out = vec![];
    let mut mesh = false;
    let mut clip = Clip::Full;
    for part in parts {
        if part.clip == Clip::Skip {
            continue;
        }
        if mesh {
            out.push(Event::Restore);
            mesh = false;
        }
        clip = part.clip;
        for i in part.packets.clone() {
            let item = p[i];
            let tri = f32::from_bits(item[11]) == -3.;
            if tri != mesh {
                out.push(if tri {
                    Event::Clear([item[0], item[1], item[8], item[9]].map(f32::from_bits))
                } else {
                    Event::Restore
                });
                mesh = tri;
            }
            out.push(Event::Primitive(clip, if tri { 3 } else { 4 }, item));
            if steam == Some(i + 1) {
                out.extend([Event::Steam, Event::Restore]);
                mesh = false;
            }
        }
    }
    if mesh || clip != Clip::Full {
        out.push(Event::Restore);
    }
    out
}

fn compare(items: &[Packet], plan: Option<&Plan>, steam: Option<usize>) -> (usize, usize, usize) {
    let whole = full(items.len());
    let expected = reference(items, plan.map_or(&whole[..], Plan::batches), steam);
    let list = List::new(items, &whole, plan, steam).unwrap();
    let mut actual = Vec::new();
    let mut clip = Clip::Full;
    let mut depth = false;
    let mut head = None;
    let mut uploaded = vec![None; list.visible.min(instances::CAPACITY)];
    let (mut draws, mut pushes, mut writes) = (0, 0, 0);
    instances::copy_spans(&list, |start, packets| {
        for (i, p) in packets.iter().enumerate() {
            assert!(uploaded[start + i].replace(*p).is_none());
        }
        writes += packets.len();
    });
    list.commands(|op| {
        match op {
            Command::Scissor(next) => {
                assert!(!depth);
                clip = next;
            }
            Command::BeginMesh(v) => {
                assert_eq!(clip, Clip::Full);
                depth = true;
                actual.push(Event::Clear(v));
            }
            Command::Push(p) => {
                head = Some(*p);
                pushes += 1;
            }
            Command::Draw {
                atlas: _,
                vertices,
                count,
                first,
            } => {
                assert!(count > 0);
                assert_eq!(depth, vertices == 3);
                draws += 1;
                for j in first..first + count {
                    let p = if j == 0 { head } else { uploaded[j as usize] };
                    actual.push(Event::Primitive(clip, vertices, p.unwrap()));
                }
            }
            Command::Steam => {
                assert!(depth);
                actual.push(Event::Steam);
            }
            Command::Restore => {
                depth = false;
                clip = Clip::Full;
                actual.push(Event::Restore);
            }
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(expected, actual);
    assert_eq!(clip, Clip::Full);
    assert!(!depth);
    assert_eq!(writes + pushes, list.visible);
    (draws, pushes, writes * STRIDE)
}

#[test]
fn clipping_order_portrait_depth_and_steam() {
    let p: Vec<_> = (0..32).map(|i| packet(i, (10..22).contains(&i))).collect();
    let mut clips = Clips::default();
    clips.push(2..7, [-2., 8., 12., 31.], -1.5).unwrap();
    clips.push(24..29, [128., 4., 8., 16.], 0.).unwrap();
    let plan = clips.prepare(p.len(), [96, 64], Some(10..22)).unwrap();
    assert_eq!(compare(&p, Some(&plan), Some(22)), (6, 1, 26 * 128));
    assert_eq!(compare(&p, None, None), (3, 1, 31 * 128));
    assert_eq!(compare(&p[10..22], None, Some(12)), (1, 1, 11 * 128));
    assert_eq!(compare(&p[10..22], None, Some(5)), (2, 1, 11 * 128));
    assert_eq!(compare(&p[10..11], None, Some(1)), (1, 1, 0));
}

#[test]
fn every_short_mesh_and_ui_order_matches_unbatched() {
    for bits in 0..256 {
        let p: Vec<_> = (0..8).map(|i| packet(i, bits & (1 << i) != 0)).collect();
        compare(&p, None, None);
        for i in 0..8 {
            if bits & (1 << i) != 0 {
                compare(&p, None, Some(i + 1));
            }
        }
    }
}

#[test]
fn empty_hidden_and_invalid_lists() {
    assert_eq!(compare(&[], None, None), (0, 0, 0));
    let p: Vec<_> = (0..9).map(|i| packet(i, false)).collect();
    let hidden = Clips::default().prepare(9, [0, 20], None).unwrap();
    assert_eq!(compare(&p, Some(&hidden), None), (0, 0, 0));
    let whole = full(p.len());
    let stale = Clips::default().prepare(8, [20, 20], None).unwrap();
    assert!(List::new(&p, &whole, Some(&stale), None).is_err());
    for end in [0, 1, 9, 10, usize::MAX] {
        assert!(List::new(&p, &whole, None, Some(end)).is_err());
    }
    let mut c = Clips::default();
    c.push(0..2, [50., 0., 5., 4.], 0.).unwrap();
    c.push(5..9, [1., 1., 2., 3.], 0.).unwrap();
    let plan = c.prepare(9, [20, 20], None).unwrap();
    assert_eq!(compare(&p, Some(&plan), None), (2, 1, 6 * STRIDE));
    let mut invalid = p;
    invalid[6] = packet(6, true);
    let list = List::new(&invalid, &whole, Some(&plan), None).unwrap();
    assert!(list.commands(|_| Ok(())).is_err());
}

#[test]
fn tint_and_slot_ranges_cannot_alias() {
    use instances::*;
    let called = Cell::new(0);
    let ptr = Cell::<Option<usize>>::new(None);
    let get = |n| {
        mapping(&ptr, n, || {
            called.set(called.get() + 1);
            Ok(42)
        })
        .unwrap()
    };
    assert_eq!(get(0), None);
    assert_eq!(get(1), None);
    assert_eq!(called.get(), 0);
    assert!(mapping(&ptr, 2, || Err("simulated map failure".into())).is_err());
    assert_eq!(ptr.get(), None);
    let tint = packet(12, false);
    assert_eq!(compare(&[tint], None, None), (1, 1, 0));
    for size in [2, 3, CAPACITY, 2] {
        assert_eq!(get(size), Some(42));
    }
    assert_eq!(called.get(), 1);
    assert_eq!(get(1), None);
    assert_eq!(offset(0, 1).unwrap(), 0);
    assert_eq!(offset(1, 2).unwrap(), bytes(1).unwrap());
    assert_eq!(offset(1, 2).unwrap() + CAPACITY * STRIDE, bytes(2).unwrap());
    assert!(offset(1, 1).is_err());
    assert!(offset(2, 2).is_err());
    assert!(bytes(0).is_err());
    assert!(bytes(3).is_err());
    assert!(bytes(usize::MAX).is_err());
}

#[test]
fn allocation_bounds_and_attribute_layout() {
    use instances::*;
    let size = bytes(1).unwrap() as u64;
    let mut req = vk::MemoryRequirements {
        size,
        alignment: 256,
        memory_type_bits: 1,
    };
    check_size(req, size).unwrap();
    req.size += 256;
    check_size(req, size).unwrap();
    req.memory_type_bits = 0;
    assert!(check_size(req, size).is_err());
    req.memory_type_bits = 1;
    for invalid in [0, size - 1, size + 1024 * 1024 + 1, u64::MAX] {
        req.size = invalid;
        assert!(check_size(req, size).is_err());
    }
    assert_eq!(STRIDE, 128);
    for (i, attr) in attributes().iter().enumerate() {
        assert_eq!(
            (attr.binding, attr.location, attr.offset),
            (0, i as u32, i as u32 * 16)
        );
        assert_eq!(attr.format, vk::Format::R32G32B32A32_UINT);
    }
}

#[test]
fn bounded_prefix_and_ordered_tail() {
    use instances::CAPACITY;
    let p: Vec<_> = (0..CAPACITY + 2)
        .map(|i| packet(i, i >= CAPACITY - 1))
        .collect();
    assert_eq!(
        compare(&p, None, Some(p.len())),
        (4, 3, (CAPACITY - 1) * 128)
    );
}

// CPU comparison only. Both variants copy the same packet bytes to a
// preallocated CPU sink. No dispatch table, vkQueueSubmit or GPU timing.
#[test]
fn compare_cpu_recording() {
    let measure = std::env::var_os("OVERLAY_CPU_SAMPLES").is_some();
    for n in [0, 1, 16, 256, 4096, 16384] {
        let p: Vec<_> = (0..n).map(|i| packet(i, false)).collect();
        let whole = full(n);
        let mut dst = vec![[0u32; 32]; n];
        let (draws, pushes, written) = compare(&p, None, None);
        assert_eq!(draws, usize::from(n != 0));
        assert_eq!(written + pushes * 128, 128 * n);
        let mut sample = |batch: bool, iterations: usize| {
            let start = Instant::now();
            for _ in 0..iterations {
                let src = black_box(&p[..]);
                if batch {
                    let list = List::new(src, &whole, None, None).unwrap();
                    if list.visible > 0 {
                        instances::copy_spans(&list, |start, span| {
                            dst[start..start + span.len()].copy_from_slice(span);
                        });
                        list.commands(|op| {
                            match op {
                                Command::Push(head) => {
                                    dst[0] = *head;
                                    black_box(&dst[0]);
                                }
                                Command::Draw {
                                    atlas: _,
                                    vertices,
                                    count,
                                    first,
                                } => {
                                    black_box((vertices, count, first));
                                }
                                _ => unreachable!(),
                            }
                            Ok(())
                        })
                        .unwrap();
                    }
                } else {
                    for (i, p) in src.iter().enumerate() {
                        dst[i] = *p;
                        black_box(&dst[i]);
                        let vertices = if p[11] == (-3f32).to_bits() { 3u32 } else { 4 };
                        black_box((vertices, 1u32, 0u32));
                    }
                }
                black_box(&dst);
            }
            let ns = start.elapsed().as_nanos() as f64 / iterations as f64;
            assert_eq!(dst, p);
            ns
        };
        sample(true, 1);
        sample(false, 1);
        if measure {
            let iters = (131072 / n.max(1)).max(32);
            let mut times = [[0.; 21]; 2];
            let [old, new] = &mut times;
            for (i, (before, after)) in old.iter_mut().zip(new).enumerate() {
                if i % 2 == 0 {
                    *before = sample(false, iters);
                    *after = sample(true, iters);
                } else {
                    *after = sample(true, iters);
                    *before = sample(false, iters);
                }
            }
            for t in &mut times {
                t.sort_by(f64::total_cmp);
            }
            println!(
                "overlay_cpu packets={n} draws={n}->{draws} push={n}->{pushes} stream={written} old_ns={:.2}/{:.2} new_ns={:.2}/{:.2}",
                times[0][10], times[0][19], times[1][10], times[1][19]
            );
        }
    }
}
