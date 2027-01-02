use super::*;
use serde_json::{Value, json};
use std::io::Write;

fn record(id: u16, shade: u8) -> (Value, Vec<u8>) {
    let mut bytes = Vec::new();
    for v in [
        [-1f32, -1., -1., 0., 0.],
        [1., 0., 1., 0.5, 0.5],
        [1., 1., 0., 1., 1.],
    ] {
        for x in v {
            bytes.extend_from_slice(&x.to_le_bytes());
        }
    }
    for i in [0u32, 1, 2] {
        bytes.extend_from_slice(&i.to_le_bytes())
    }
    bytes.extend_from_slice(&[shade; 16]);
    let meta = json!({"id":id,"count":3,"vertices":3,"width":2,"height":2,"icon":[1,0,1,2],"half":[1.,1.,1.],"pivot":[0.,1.,0.],"sha256":native_assets::source::sha256(&bytes)});
    (meta, bytes)
}
fn pack(rows: Vec<Value>, raw: &[u8]) -> Result<Index> {
    let mut file = tempfile::tempfile()?;
    file.write_all(raw)?;
    Index::open(
        &serde_json::to_vec(&json!({"entries":rows,"schema":1}))?,
        (file, raw.len() as u64),
    )
}
#[test]
fn independent_ranges_keep_their_own_geometry_and_do_not_read_broken_neighbours() {
    let (a, mut one) = record(4, 0);
    let (b, two) = record(u16::MAX, 129);
    one[3] ^= 1;
    one.extend(two);
    let mut index = pack(vec![a, b], &one).unwrap();
    let p = index.read(u16::MAX).unwrap();
    assert_eq!(p.pixels(), [129; 16]);
    for (i, v) in p.triangles.iter().enumerate() {
        let point = index.entries[&u16::MAX]
            .unbake()
            .transform_point3(glam::Vec3::from_slice(v));
        assert!(point.abs_diff_eq(p.shape.vertices[i].into(), 0.000002));
    }
    assert!(index.read(4).is_err());
    assert!(index.read(0).is_err());
    assert!(index.read(u16::MAX).is_ok());
}
#[test]
fn reject_duplicate_truncated_and_unbounded_pages_before_worker_creation() {
    let (m, b) = record(2, 0);
    assert!(pack(vec![m.clone(), m.clone()], &[b.clone(), b.clone()].concat()).is_err());
    assert!(pack(vec![m.clone()], &b[1..]).is_err());
    for (k, v) in [
        ("count", json!(65537)),
        ("width", json!(1025)),
        ("vertices", json!(u32::MAX)),
        ("icon", json!([u32::MAX, 0, 1, 1])),
        ("sha256", json!("invalid")),
        ("id", json!(0)),
        ("extra", json!(0)),
    ] {
        let mut bad = m.clone();
        bad[k] = v;
        assert!(pack(vec![bad], &b).is_err());
    }
}
#[test]
fn correct_digest_does_not_authorize_wrong_indices_extents_or_nonfinite_uv() {
    let (meta, raw) = record(2, 0);
    for (position, value) in [
        (0, f32::NAN.to_bits()),
        (12, 2f32.to_bits()),
        (60, 3u32),
        (4, 0f32.to_bits()),
    ] {
        let mut changed = raw.clone();
        changed[position..position + 4].copy_from_slice(&value.to_le_bytes());
        let mut m = meta.clone();
        m["sha256"] = json!(native_assets::source::sha256(&changed));
        assert!(pack(vec![m], &changed).unwrap().read(2).is_err());
    }
}
#[test]
fn demand_deduplicates_views_and_observes_both_limits() {
    for side in [2, 1024] {
        let mut d = Demand::default();
        let mut m = record(1, 1).0;
        m["width"] = json!(side);
        m["height"] = json!(side);
        let mut m: Meta = serde_json::from_value(m).unwrap();
        for id in 1..=10000 {
            m.id = id;
            d.add(&m);
            d.add(&m);
        }
        assert_eq!(d.ids.len(), LIMIT.min(BYTES / m.charge()));
        assert!(d.bytes <= BYTES);
        assert_eq!(d.ids[0], 1);
        assert_eq!(d.ids.len(), d.set.len());
    }
}
#[test]
fn tagged_icon_resolves_once_and_a_worker_can_stop_with_full_queues() {
    let (m, b) = record(123, 1);
    let mut s = Stream::new(pack(vec![m], &b).unwrap()).unwrap();
    let mut p = [0u32; 32];
    p[11] = (-1f32).to_bits();
    p[12] = ((REGION + 123) as f32 / 512.).to_bits();
    p[24] = 2;
    for _ in 0..2 {
        s.icons(std::slice::from_mut(&mut p));
        assert_eq!(tag(&p), 123);
        assert_eq!(p[24], 2);
        assert_eq!(
            p[12..16],
            [1f32 / 512., 0., 2. / 512., 2. / 512.].map(f32::to_bits)
        );
    }
    assert_eq!(s.wanted.ids, [123]);
    for _ in 0..IN_FLIGHT {
        s.worker.as_ref().unwrap().tx.try_send(123).unwrap()
    }
    drop(s);
}

#[test]
fn foreground_preempts_old_visible_backlog_and_pressure_reuses_reply() {
    let mut raw = Vec::new();
    let mut rows = Vec::new();
    for id in 1..=9 {
        let (r, b) = record(id, id as u8);
        rows.push(r);
        raw.extend(b);
    }
    let mut stream = Stream::new(pack(rows, &raw).unwrap()).unwrap();
    for id in 1..=8 {
        stream.wanted.add(&stream.entries[&id])
    }
    stream.schedule(1).unwrap();
    assert_eq!(stream.pending, Some(1));
    stream.wanted.ids.insert(0, 9);
    stream.wanted.set.insert(9);
    let start = std::time::Instant::now();
    let wait = |s: &mut Stream| loop {
        if let Some(r) = s.take_result(2).unwrap() {
            break r;
        }
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now()
    };
    assert_eq!(wait(&mut stream).0, 1);
    stream.schedule(2).unwrap();
    assert_eq!(stream.pending, Some(9));
    let r = wait(&mut stream);
    assert_eq!(r.0, 9);
    stream.retry = Some(r);
    stream.schedule(3).unwrap();
    assert!(stream.pending.is_none());
    assert_eq!(stream.take_result(3).unwrap().unwrap().0, 9);
    assert_eq!((stream.reads, stream.retries), (2, 1));
    assert_eq!(stream.scratch_peak, stream.entries[&9].scratch());
}

#[test]
fn largest_legal_decode_is_bounded_even_while_an_upload_is_deferred() {
    let mut v = record(9, 1).0;
    v["vertices"] = json!(65536);
    let mut m: Meta = serde_json::from_value(v).unwrap();
    m.count = 65_535;
    m.width = 1024;
    m.height = 1024;
    assert!(m.scratch() <= SCRATCH && m.scratch() > m.charge());
}

fn sample_index() -> Index {
    let (mut large, mut raw) = record(1, 1);
    raw.resize(72 + 64 * 64 * 4, 1);
    large["width"] = json!(64);
    large["height"] = json!(64);
    large["sha256"] = json!(native_assets::source::sha256(&raw));
    let mut rows = vec![large];
    for id in 2..=5 {
        let (row, bytes) = record(id, id as u8);
        raw.extend(bytes);
        rows.push(row);
    }
    pack(rows, &raw).unwrap()
}

fn reply(s: &mut Stream, serial: u64) -> Option<(u16, Page)> {
    let start = std::time::Instant::now();
    loop {
        let result = s.take_result(serial).unwrap();
        if s.pending.is_none() {
            return result;
        }
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now()
    }
}

#[test]
fn refused_large_hand_yields_the_only_slot_then_recovers_first() {
    use super::super::allocations::Ledger;
    let mut props = vk::PhysicalDeviceMemoryProperties {
        memory_heap_count: 1,
        memory_type_count: 1,
        ..Default::default()
    };
    props.memory_heaps[0].size = 32_768;
    let ledger = Ledger::new(&props, 8, None).unwrap();
    let occupied = ledger.reserve(0, 24_576).unwrap();
    let mut s = Stream::new(sample_index()).unwrap();
    s.requests[0] = Some(1);
    s.request(1);
    s.schedule(1).unwrap();
    let (id, p) = reply(&mut s, 2).unwrap();
    assert_eq!(id, 1);
    let attempt = |bytes: usize| {
        ledger.optional(
            ledger
                .reserve(0, bytes as u64)
                .map(Some)
                .map_err(Into::into),
        )
    };
    let large = s.entries[&id].charge();
    assert!(
        s.finish_candidate(id, 2, p, attempt(large))
            .unwrap()
            .is_none()
    );
    s.schedule(2).unwrap();
    assert!(s.retry.is_some() && s.pending.is_none());
    assert!(s.take_result(3).unwrap().is_none());
    for id in 2..=4 {
        let serial = u64::from(id) + 2;
        s.wanted = Demand::default();
        s.request(1);
        s.request(id);
        s.schedule(serial).unwrap();
        s.schedule(serial).unwrap();
        assert_eq!(s.pending, Some(id));
        assert!(s.retry.is_none());
        let (actual, p) = reply(&mut s, serial).unwrap();
        assert_eq!(actual, id);
        let small = s.entries[&id].charge();
        assert!(
            s.finish_candidate(id, serial, p, attempt(small))
                .unwrap()
                .is_some()
        );
    }
    drop(occupied);
    assert_eq!(s.next_missing(31), Some(4));
    s.schedule(32).unwrap();
    let (id, p) = reply(&mut s, 32).unwrap();
    assert_eq!(id, 1);
    assert!(
        s.finish_candidate(id, 32, p, attempt(large))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        (s.reads, s.pressure, ledger.snapshot().total.current_bytes),
        (5, 1, 0)
    );
    assert!(s.backoff.is_empty() && s.failed.is_empty());
}

#[test]
fn hints_are_ordered_after_requests_and_reserve_real_demand_without_visibility() {
    let mut s = Stream::new(sample_index()).unwrap();
    for id in [5, 2, 1] {
        s.request(id);
    }
    s.requests = [Some(1), Some(2), None];
    s.hints = [Some(4), Some(3)];
    for id in [1, 2, 4, 3, 5] {
        assert_eq!(s.next_missing(1), Some(id));
        s.postpone(id, 1);
    }
    assert_eq!(s.next_missing(30), None);
    assert_eq!(s.next_missing(31), Some(1));
    assert_eq!(s.wanted.ids, [5, 2, 1]);
    assert!(s.poses.iter().all(Option::is_none));
    assert!(!s.wanted.set.contains(&4) && !s.wanted.set.contains(&3));
    s.hints = [Some(3), Some(3)];
    assert_eq!(s.hints_with_room(), [Some(3), None]);
    s.hints = [Some(0), Some(99)];
    assert_eq!(s.hints_with_room(), [None; 2]);
    s.hints = [Some(4), Some(3)];
    s.wanted.bytes = BYTES - s.entries[&4].charge();
    assert_eq!(s.hints_with_room(), [Some(4), None]);
    s.bytes = BYTES;
    assert_eq!(s.hints_with_room(), [None; 2]);
    s.bytes = 0;
    s.wanted.ids.resize(LIMIT, 5);
    assert_eq!(s.hints_with_room(), [None; 2]);
}

#[test]
fn hand_switch_preempts_sent_hint_or_parked_page_and_cancellation_drops_both() {
    let mut s = Stream::new(sample_index()).unwrap();
    s.hints = [Some(1), None];
    s.schedule(1).unwrap();
    assert_eq!(s.pending, Some(1));
    s.requests[0] = Some(2);
    s.request(2);
    assert!(reply(&mut s, 2).is_none());
    s.schedule(2).unwrap();
    let (id, p) = reply(&mut s, 3).unwrap();
    assert_eq!(id, 2);
    s.finish_candidate::<()>(id, 3, p, Ok(None)).unwrap();
    s.request(3);
    s.requests[0] = Some(3);
    s.schedule(3).unwrap();
    assert!(s.retry.is_none());
    assert_eq!(s.pending, Some(3));
    s.requests = [None; 3];
    s.hints = [None; 2];
    s.wanted = Demand::default();
    assert!(reply(&mut s, 4).is_none());
    s.schedule(4).unwrap();
    assert!(s.pending.is_none() && s.retry.is_none());
    s.hints[0] = Some(4);
    s.schedule(5).unwrap();
    s.retry = reply(&mut s, 5);
    s.hints[0] = None;
    s.schedule(6).unwrap();
    assert!(s.pending.is_none() && s.retry.is_none());
}

#[test]
fn persistent_pressure_is_bounded_and_partial_payload_is_never_reused() {
    let mut s = Stream::new(sample_index()).unwrap();
    s.request(1);
    s.schedule(1).unwrap();
    let (id, mut p) = reply(&mut s, 1).unwrap();
    p.triangles = Vec::new();
    let err = Vec::<u8>::new().try_reserve_exact(usize::MAX).unwrap_err();
    assert!(
        s.finish_candidate::<()>(id, 1, p, Err(err.into()))
            .unwrap()
            .is_none()
    );
    assert!(s.retry.is_none());
    let mut serial = 1;
    for delay in [30, 60, 120, 240, 480, 600, 600, 600] {
        serial += delay;
        assert_eq!(s.next_missing(serial - 1), None);
        assert_eq!(s.next_missing(serial), Some(1));
        s.postpone(1, serial);
    }
    s.postpone(1, u64::MAX - 1);
    assert_eq!(s.backoff[&1].until, u64::MAX);
    assert_eq!(s.backoff.len(), 1);
    let device = vk::Result::ERROR_DEVICE_LOST;
    let p = sample_index().read(1).unwrap();
    let Err(err) = s.finish_candidate::<()>(1, serial, p, Err(device.into())) else {
        panic!("lost device was downgraded to pressure");
    };
    assert_eq!(err.downcast_ref::<vk::Result>(), Some(&device));
}

#[test]
fn worker_memory_is_transient_but_corruption_is_quarantined_and_disconnect_is_fatal() {
    let mut s = Stream::new(sample_index()).unwrap();
    let (tx, _requests) = mpsc::sync_channel(1);
    let (send, rx) = mpsc::sync_channel(1);
    s.worker = Some(Worker { tx, rx });
    s.request(1);
    s.request(2);
    s.pending = Some(1);
    send.send((1, Err(ReadFailure::Memory))).unwrap();
    assert!(s.take_result(1).unwrap().is_none());
    assert_eq!(s.next_missing(2), Some(2));
    s.pending = Some(2);
    send.send((2, Err(ReadFailure::Invalid("bad digest".into()))))
        .unwrap();
    assert!(s.take_result(2).unwrap().is_none());
    assert_eq!(s.next_missing(3), None);
    assert_eq!(s.next_missing(31), Some(1));
    assert_eq!(s.failed, BTreeSet::from([2]));
    drop(send);
    assert!(s.take_result(32).is_err());
}

#[test]
fn full_size_page_survives_split_hash_and_each_phase_including_rgba_copy_fits() {
    let (mut row, tiny) = record(7, 17);
    let mut raw = tiny[..60].to_vec();
    raw.resize(65_536 * 20, 0);
    for _ in 0..21_845 {
        raw.extend_from_slice(&tiny[60..72]);
    }
    raw.resize(raw.len() + (4 << 20), 17);
    row["vertices"] = json!(65_536);
    row["count"] = json!(65_535);
    row["width"] = json!(1024);
    row["height"] = json!(1024);
    row["sha256"] = json!(native_assets::source::sha256(&raw));
    let mut index = pack(vec![row.clone()], &raw).unwrap();
    let mut p = index.read(7).unwrap();
    let shape = p.shape.vertices.capacity() * 12
        + p.shape.uv.capacity() * 8
        + p.shape.indices.capacity() * 4;
    let expanded = p.triangles.capacity() * 36;
    let rgba = p.pixels().len();
    let peak = index.entries[&7].scratch();
    assert_eq!(peak, 9_961_468);
    assert!(raw.len() + shape <= peak);
    assert!(shape + expanded + rgba <= peak);
    assert!(shape + expanded + 2 * rgba > SCRATCH);
    p.triangles = Vec::new();
    assert_eq!(p.triangles.capacity(), 0);
    assert_eq!(shape + 2 * rgba, peak);
    assert!(peak <= SCRATCH);
    assert!(p.pixels().iter().all(|&b| b == 17));
    *raw.last_mut().unwrap() ^= 1;
    assert!(pack(vec![row], &raw).unwrap().read(7).is_err());
}
