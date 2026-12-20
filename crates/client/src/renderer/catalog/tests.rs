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
        if let Some(r) = s.take_result(2) {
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
    assert_eq!(stream.take_result(3).unwrap().0, 9);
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
