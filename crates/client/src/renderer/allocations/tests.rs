use super::*;
use std::{cell::Cell, hint::black_box, time::Instant};

fn properties(a: u64, b: u64) -> vk::PhysicalDeviceMemoryProperties {
    let mut props = vk::PhysicalDeviceMemoryProperties {
        memory_heap_count: 2,
        memory_type_count: 3,
        ..Default::default()
    };
    props.memory_heaps[0].size = a;
    props.memory_heaps[0].flags = vk::MemoryHeapFlags::DEVICE_LOCAL;
    props.memory_heaps[1].size = b;
    let host = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
    props.memory_types[0].property_flags = host | vk::MemoryPropertyFlags::DEVICE_LOCAL;
    props.memory_types[1].property_flags =
        props.memory_types[0].property_flags | vk::MemoryPropertyFlags::HOST_CACHED;
    props.memory_types[2].property_flags = host;
    props.memory_types[2].heap_index = 1;
    props
}

#[test]
fn validate_only_declared_heaps_and_types_including_last_slots() {
    let mut p = properties(1, 1);
    let new = |props: &vk::PhysicalDeviceMemoryProperties| Ledger::new(props, 1, None);
    for n in [0, vk::MAX_MEMORY_HEAPS as u32 + 1] {
        p.memory_heap_count = n;
        assert_eq!(new(&p).unwrap_err(), Error::InvalidHeaps);
    }
    p.memory_heap_count = 2;
    for n in [0, vk::MAX_MEMORY_TYPES as u32 + 1] {
        p.memory_type_count = n;
        assert_eq!(new(&p).unwrap_err(), Error::InvalidTypes);
    }
    p.memory_type_count = 3;
    p.memory_types[2].heap_index = 2;
    assert_eq!(new(&p).unwrap_err(), Error::InvalidHeapIndex);
    p.memory_type_count = 2;
    assert!(new(&p).is_ok());
    p.memory_heap_count = vk::MAX_MEMORY_HEAPS as u32;
    assert_eq!(new(&p).unwrap_err(), Error::InvalidHeaps);
    for heap in &mut p.memory_heaps {
        heap.size = 1;
    }
    p.memory_type_count = vk::MAX_MEMORY_TYPES as u32;
    p.memory_types[vk::MAX_MEMORY_TYPES - 1].heap_index = p.memory_heap_count - 1;
    let ledger = new(&p).unwrap();
    let _last = ledger.reserve(p.memory_type_count - 1, 1).unwrap();
    assert_eq!(
        ledger.snapshot().heaps.last().unwrap().usage.current_bytes,
        1
    );
}

#[test]
fn types_share_a_heap_devices_are_independent_and_json_omits_inactive_heaps() {
    let props = properties(100, 50);
    let ledger = Ledger::new(&props, 4, Some(120)).unwrap();
    let textures = ledger.clone();
    let mesh = ledger.reserve(0, 40).unwrap();
    let image = textures.reserve(1, 60).unwrap();
    assert_eq!(ledger.reserve(1, 1).unwrap_err(), Error::HeapLimit);
    let staging = textures.reserve(2, 20).unwrap();
    assert_eq!(ledger.reserve(2, 1).unwrap_err(), Error::TotalLimit);
    assert_eq!(ledger.reserve(3, 1).unwrap_err(), Error::UnknownMemoryType);
    assert_eq!(
        ledger.reserve(u32::MAX, 1).unwrap_err(),
        Error::UnknownMemoryType
    );
    assert_eq!(ledger.reserve(0, 0).unwrap_err(), Error::ZeroSize);
    let separate = Ledger::new(&props, 1, None).unwrap();
    let _all = separate.reserve(0, 100).unwrap();
    drop((mesh, staging));
    let snap = textures.snapshot();
    drop(image);
    assert_eq!(
        snap.total,
        Usage {
            current_bytes: 60,
            peak_bytes: 120,
            current_count: 1,
            peak_count: 3,
            errors: 5
        }
    );
    assert_eq!(
        ledger.snapshot().total,
        Usage {
            current_count: 0,
            current_bytes: 0,
            ..snap.total
        }
    );
    assert_eq!(separate.snapshot().total.current_bytes, 100);
    let json = serde_json::to_value(snap).unwrap();
    let heaps = json["heaps"].as_array().unwrap();
    assert_eq!(heaps.len(), 2);
    assert_eq!(heaps[0]["device_local"], true);
    assert_eq!(heaps[1]["device_local"], false);
    assert_eq!(heaps[0]["size"], 100);
    assert_eq!(
        heaps[0]["usage"],
        serde_json::json!({
            "peak_count":2,"current_count":1,"peak_bytes":100,"current_bytes":60,"errors":2
        })
    );
    assert_eq!(heaps[1]["usage"]["errors"], 1);
    assert_eq!(heaps[1]["usage"]["peak_bytes"], 20);
}

#[test]
fn limits_and_checked_additions_do_not_publish_rejected_peaks() {
    let props = properties(u64::MAX, u64::MAX);
    for (count, cap, error) in [
        (0, None, Error::CountLimit),
        (1, Some(0), Error::TotalLimit),
    ] {
        let ledger = Ledger::new(&props, count, cap).unwrap();
        assert_eq!(ledger.reserve(0, 1).unwrap_err(), error);
        assert_eq!(
            ledger.snapshot().total,
            Usage {
                errors: 1,
                ..Usage::default()
            }
        );
    }
    let ledger = Ledger::new(&props, u32::MAX, None).unwrap();
    let large = ledger.reserve(1, u64::MAX).unwrap();
    assert_eq!(ledger.reserve(2, 1).unwrap_err(), Error::Overflow);
    let snap = ledger.snapshot();
    assert_eq!(snap.total.current_bytes, u64::MAX);
    assert_eq!(snap.total.peak_count, 1);
    assert_eq!(
        snap.heaps[1].usage,
        Usage {
            errors: 1,
            ..Usage::default()
        }
    );
    drop(large);
    assert_eq!(ledger.snapshot().total.current_bytes, 0);
    let full = Usage {
        current_count: u32::MAX,
        ..Usage::default()
    };
    assert_eq!(full.adding(1), Err(Error::Overflow));
    ledger.0.lock().total.errors = u64::MAX;
    assert_eq!(ledger.reserve(0, 0).unwrap_err(), Error::ZeroSize);
    assert_eq!(ledger.snapshot().total.errors, u64::MAX);
}

#[test]
fn one_device_count_limit_covers_competing_owners() {
    let ledger = Ledger::new(&properties(64, 64), 1, None).unwrap();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| ledger.reserve(0, 64));
        let second = scope.spawn(|| ledger.reserve(2, 64));
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results.iter().find_map(|r| r.as_ref().err()),
            Some(&Error::CountLimit)
        );
        assert_eq!(ledger.snapshot().total.peak_count, 1);
    });
    assert_eq!(ledger.snapshot().total.current_count, 0);
    let _retry = ledger.reserve(2, 64).unwrap();
}

#[test]
fn failed_replacement_keeps_old_owner_and_frees_before_returning_charge() {
    struct Memory<'a> {
        ledger: &'a Ledger,
        frees: &'a Cell<u32>,
        _charge: Charge,
    }
    impl Drop for Memory<'_> {
        fn drop(&mut self) {
            // Simulated free. The charge field is still live at this point.
            assert_eq!(self.ledger.snapshot().total.current_bytes, 80);
            self.frees.set(self.frees.get() + 1);
        }
    }
    let ledger = Ledger::new(&properties(80, 1), 2, None).unwrap();
    let old = ledger.reserve(0, 32).unwrap();
    let frees = Cell::new(0);
    let candidate = |allocate: bool, bind: bool| -> Option<Memory<'_>> {
        let charge = ledger.reserve(1, 48).unwrap();
        if !allocate {
            return None;
        }
        let memory = Memory {
            ledger: &ledger,
            frees: &frees,
            _charge: charge,
        };
        bind.then_some(memory)
    };
    assert!(candidate(false, false).is_none());
    assert_eq!(frees.get(), 0);
    assert_eq!(ledger.snapshot().total.current_bytes, 32);
    assert!(candidate(true, false).is_none());
    assert_eq!(frees.get(), 1);
    assert_eq!(ledger.snapshot().total.current_bytes, 32);
    assert_eq!(ledger.reserve(1, 49).unwrap_err(), Error::HeapLimit);
    let replacement = candidate(true, true).unwrap();
    assert_eq!(ledger.snapshot().total.current_count, 2);
    drop(replacement);
    assert_eq!(frees.get(), 2);
    drop(old);
    assert_eq!(ledger.snapshot().total.current_bytes, 0);
}

#[test]
fn ordered_retirement_repeated_signals_and_terminal_drain() {
    use RetireError::*;
    for cap in [0, usize::MAX] {
        assert!(matches!(Retire::<u8>::new(cap), Err(Capacity)));
    }
    let mut queue = Retire::new(3).unwrap();
    let mut freed = Vec::new();
    assert_eq!(queue.push(0, 'x'), Err((Stale, 'x')));
    queue.push(3, 'a').unwrap();
    queue.push(3, 'b').unwrap();
    assert_eq!(queue.push(2, 'x'), Err((OutOfOrder, 'x')));
    assert_eq!(queue.push_after(u64::MAX, 1, 'x'), Err((Overflow, 'x')));
    queue.push_after(u64::MAX - 1, 1, 'c').unwrap();
    assert_eq!(queue.complete(2, |x| freed.push(x)), Ok(0));
    assert_eq!(queue.complete(1, |x| freed.push(x)), Err(Stale));
    assert_eq!((queue.completed(), queue.len()), (2, 3));
    assert_eq!(queue.complete(3, |x| freed.push(x)), Ok(2));
    assert_eq!(queue.complete(3, |x| freed.push(x)), Ok(0));
    assert_eq!(queue.push(3, 'x'), Err((Stale, 'x')));
    assert_eq!(freed, ['a', 'b']);
    assert_eq!(queue.drain_after_idle(|x| freed.push(x)), 1);
    assert_eq!(queue.drain_after_idle(|x| freed.push(x)), 0);
    assert_eq!(freed, ['a', 'b', 'c']);
    assert_eq!(queue.push(4, 'x'), Err((Closed, 'x')));
    assert_eq!(queue.complete(4, |_| unreachable!()), Err(Closed));
    assert_eq!((queue.completed(), queue.len()), (3, 0));
}

#[test]
fn rejected_owners_keep_budget_and_can_be_retried_after_completion() {
    let ledger = Ledger::new(&properties(50, 1), 2, None).unwrap();
    let mut queue = Retire::new(1).unwrap();
    queue.push(1, ledger.reserve(0, 20).unwrap()).unwrap();
    let second = ledger.reserve(1, 30).unwrap();
    let (error, second) = queue.push(2, second).unwrap_err();
    assert_eq!(error, RetireError::Full);
    assert_eq!(ledger.reserve(0, 1).unwrap_err(), Error::CountLimit);
    assert_eq!(queue.complete(0, |_| unreachable!()), Ok(0));
    queue
        .complete(1, |owner| {
            assert_eq!(ledger.snapshot().total.current_bytes, 50);
            drop(owner);
            assert_eq!(ledger.snapshot().total.current_bytes, 30);
            let _reuse = ledger.reserve(0, 20).unwrap();
        })
        .unwrap();
    let (error, second) = queue.push(1, second).unwrap_err();
    assert_eq!(error, RetireError::Stale);
    let (error, second) = queue.push_after(u64::MAX, 1, second).unwrap_err();
    assert_eq!(error, RetireError::Overflow);
    assert_eq!(ledger.snapshot().total.current_bytes, 30);
    queue.push(2, second).unwrap();
    assert_eq!(queue.complete(u64::MAX, drop), Ok(1));
    assert_eq!(ledger.snapshot().total.current_bytes, 0);
}

#[test]
fn abandoned_queue_is_not_proof_of_completion() {
    struct Witness<'a>(&'a Cell<bool>);
    impl Drop for Witness<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let freed = Cell::new(false);
    let mut queue = Retire::new(1).unwrap();
    assert!(queue.push(1, Witness(&freed)).is_ok());
    drop(queue);
    assert!(!freed.get());
}

// Model replacement pressure, not the live driver's padding or allocation frequency.
// Mirror private overlay::instances::bytes(2) with overlay::Packet's 32 words.
const OVERLAY: u64 = 2 * (1 << 17) * size_of::<[u32; 32]>() as u64;
const SCENE: u64 = crate::scene::VERTEX_BUFFER_BYTES;
const PARTICLES: u64 = crate::item_particle_stream::BUFFER_BYTES;
const CYCLES: u64 = 4096;

#[test]
fn two_in_flight_submissions_keep_every_buffer_charged_until_completion() {
    let peak = OVERLAY + 2 * (SCENE + PARTICLES);
    let ledger = Ledger::new(&properties(peak, 1), 5, Some(peak)).unwrap();
    let overlay = ledger.reserve(0, OVERLAY).unwrap();
    let mut queue = Retire::new(4).unwrap();
    let mut freed = 0;
    let mut release = |(id, kind, owner): (u64, u64, Charge)| {
        assert_eq!((id, kind), (freed / 2 + 1, freed % 2));
        drop(owner);
        freed += 1;
    };
    for id in 1..=CYCLES {
        if id > 2 {
            assert_eq!(queue.complete(id - 2, &mut release), Ok(2));
        }
        for (ty, bytes) in [(0, SCENE), (1, PARTICLES)] {
            let memory = ledger.reserve(ty, bytes).unwrap();
            queue.push(id, (id, u64::from(ty), memory)).unwrap();
        }
        let frames = id.min(2);
        let expected = OVERLAY + frames * (SCENE + PARTICLES);
        let snap = ledger.snapshot();
        assert_eq!(snap.total.current_bytes, expected);
        assert_eq!(snap.total.current_count, 1 + 2 * frames as u32);
        assert_eq!(snap.heaps[0].usage, snap.total);
        assert_eq!(queue.len(), 2 * frames as usize);
    }
    assert_eq!(queue.complete(CYCLES, &mut release), Ok(4));
    assert_eq!(freed, CYCLES * 2);
    assert_eq!(ledger.snapshot().total.current_bytes, OVERLAY);
    drop(overlay);
    let usage = ledger.snapshot().total;
    assert_eq!(
        usage,
        Usage {
            peak_bytes: peak,
            peak_count: 5,
            ..Usage::default()
        }
    );
    println!(
        "allocation_model cycles={CYCLES} overlay={OVERLAY} scene={SCENE} particles={PARTICLES} freed={freed} {usage:?}"
    );
    println!(
        "allocation_sizes ledger={} device_budget={} charge={} snapshot={} queue={} entry={}",
        size_of::<Ledger>(),
        size_of::<DeviceBudget>(),
        size_of::<Charge>(),
        size_of::<Snapshot>(),
        size_of::<Retire<Charge>>(),
        size_of::<(u64, Charge)>()
    );
}

// Identical inputs, loop and opaque owner sink. Each sample is a block
// mean per reserve/drop pair, never a single-call tail latency.
fn block(ledger: Option<&Ledger>) -> f64 {
    let ledger = black_box(ledger);
    let start = Instant::now();
    for i in 0..CYCLES {
        let (ty, size) = black_box(if i % 2 == 0 {
            (0, SCENE)
        } else {
            (1, PARTICLES)
        });
        let receipt = ledger.map(|l| l.reserve(ty, size).unwrap());
        drop(black_box((ty, size, receipt)));
    }
    start.elapsed().as_secs_f64() * 1e9 / CYCLES as f64
}

#[test]
fn paired_cpu_cost() {
    let ledger = Ledger::new(&properties(SCENE.max(PARTICLES), 1), 1, None).unwrap();
    if std::env::var("ALLOCATION_CPU_SAMPLES").as_deref() != Ok("1") {
        block(None);
        block(Some(&ledger));
        let total = ledger.snapshot().total;
        assert_eq!(
            (total.current_count, total.peak_count, total.errors),
            (0, 1, 0)
        );
        return;
    }
    for _ in 0..16 {
        block(None);
        block(Some(&ledger));
    }
    let mut samples = [[0.; 3]; 301];
    for (i, pair) in samples.iter_mut().enumerate() {
        for j in [i % 2, 1 - i % 2] {
            pair[j] = block((j == 1).then_some(&ledger));
        }
        pair[2] = pair[1] - pair[0];
    }
    for (index, name) in ["baseline", "ledger", "paired_delta"]
        .into_iter()
        .enumerate()
    {
        let mut row = samples.map(|pair| pair[index]);
        row.sort_unstable_by(f64::total_cmp);
        println!(
            "allocation_cpu {name} ns_per_pair p50={:.3} p95={:.3} p99={:.3}",
            row[150], row[285], row[297]
        );
    }
    let total = ledger.snapshot().total;
    assert_eq!(
        (total.current_count, total.current_bytes, total.errors),
        (0, 0, 0)
    );
}

#[test]
fn driver_rejection_releases_budget_before_the_next_resize_attempt() {
    let ledger = Ledger::new(&properties(64, 64), 1, Some(64)).unwrap();
    let mut info = vk::MemoryAllocateInfo::default().allocation_size(64);
    for kind in [2, 0] {
        info.memory_type_index = kind;
        let err = ledger
            .allocate(&info, || {
                assert!(!ledger.snapshot().released());
                Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
            })
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<vk::Result>(),
            Some(&vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)
        );
        assert!(ledger.snapshot().released());
        assert_eq!(ledger.snapshot().total.peak_bytes, 64);
    }
}

#[test]
fn dynamic_budget_counts_residents_once_and_rejects_growth_atomically() {
    let ledger = Ledger::new(&properties(500, 500), 20, Some(300)).unwrap();
    let resident = ledger.reserve(0, 100).unwrap();
    assert!(ledger.snapshot().heaps[0].driver.is_none());
    let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
    budget.heap_budget[..2].copy_from_slice(&[200, 500]);
    budget.heap_usage[0] = 170;
    ledger.observe(&budget);
    let next = ledger.reserve(1, 30).unwrap();
    assert_eq!(ledger.reserve(0, 1).unwrap_err(), Error::DriverBudget);
    assert_eq!(ledger.snapshot().total.peak_bytes, 130);
    budget.heap_usage[0] = 220;
    ledger.observe(&budget);
    drop(next);
    assert_eq!(ledger.reserve(1, 1).unwrap_err(), Error::DriverBudget);
    let independent = ledger.reserve(2, 2).unwrap();
    budget.heap_usage[0] = 100;
    ledger.observe(&budget);
    let estimate = ledger.snapshot().heaps[0].driver.unwrap();
    assert_eq!(
        (
            estimate.min_observed_available_bytes,
            estimate.peak_observed_usage_bytes,
            estimate.available_bytes,
            estimate.samples
        ),
        (0, 220, 100, 3)
    );
    let recovered = ledger.reserve(0, 100).unwrap();
    assert_eq!(ledger.reserve(2, 99).unwrap_err(), Error::TotalLimit);
    drop((resident, independent, recovered));
    assert!(ledger.snapshot().released());
}

#[test]
fn optional_pressure_releases_partial_pass_before_retry_and_keeps_failures_visible() {
    let ledger = Ledger::new(&properties(1024, 1024), 16, Some(100)).unwrap();
    let scene = ledger.reserve(0, 40).unwrap();
    let candidate = |size| -> super::super::Result<Option<_>> {
        let mask = ledger.reserve(0, 30)?;
        let filter = ledger.reserve(0, size)?;
        Ok(Some((mask, filter)))
    };
    assert!(ledger.optional(candidate(31)).unwrap().is_none());
    assert_eq!(ledger.snapshot().total.current_bytes, 40);
    let fallback = ledger.optional(candidate(8)).unwrap().unwrap();
    assert_eq!(ledger.snapshot().total.current_bytes, 78);
    assert!(
        ledger
            .optional::<()>(Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY.into()))
            .unwrap()
            .is_none()
    );
    assert!(
        ledger
            .optional::<()>(Err(Error::DriverBudget.into()))
            .unwrap()
            .is_none()
    );
    assert!(
        ledger
            .optional::<()>(Err(vk::Result::ERROR_DEVICE_LOST.into()))
            .is_err()
    );
    assert!(ledger.optional::<()>(Err(Error::Overflow.into())).is_err());
    assert_eq!(ledger.snapshot().effect_fallbacks, 3);
    drop((fallback, scene));
    assert!(ledger.snapshot().released());
}

#[test]
fn device_local_peak_requires_simultaneous_reservations() {
    let mut props = properties(100, 300);
    props.memory_heap_count = 3;
    props.memory_heaps[2] = props.memory_heaps[0];
    props.memory_types[1].heap_index = 2;
    let ledger = Ledger::new(&props, 6, None).unwrap();
    let staging = ledger.reserve(2, 240).unwrap();
    let first = ledger.reserve(0, 90).unwrap();
    let overlap = ledger.reserve(1, 10).unwrap();
    drop(first);
    let next = ledger.reserve(1, 70).unwrap();
    assert_eq!(ledger.reserve(1, 21).unwrap_err(), Error::HeapLimit);
    let before = ledger.snapshot();
    assert_eq!(before.total.peak_bytes, 340);
    assert_eq!(
        (
            before.heaps[0].usage.peak_bytes,
            before.heaps[2].usage.peak_bytes
        ),
        (90, 80)
    );
    assert_eq!(
        (
            before.device_local.current_bytes,
            before.device_local.peak_bytes
        ),
        (80, 100)
    );
    assert_eq!(
        (
            before.device_local.current_count,
            before.device_local.peak_count
        ),
        (2, 2)
    );
    assert_eq!(before.device_local.errors, 1);
    drop((staging, overlap, next));
    assert!(ledger.snapshot().released());
    assert_eq!(ledger.snapshot().device_local.peak_bytes, 100);
}
