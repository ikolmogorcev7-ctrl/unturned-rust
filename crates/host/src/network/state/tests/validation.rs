use super::*;

mod addresses;
mod continuity;
mod panel;
mod peers;

fn make(source: Header, data: Value) -> Vec<Vec<u8>> {
    let raw = serde_json::to_vec(&data).unwrap();
    let meta = Header {
        stamp: Stamp::of(source.stamp.sequence, &raw),
        size: raw.len() as u32,
        ..source
    };
    (0..meta.count())
        .map(|part| {
            let mut out = [0; DATAGRAM];
            let n = Header { part, ..meta }.write(&raw, &mut out).unwrap();
            out[..n].to_vec()
        })
        .collect()
}

#[test]
fn malformed_full_and_incremental_updates_leave_the_last_complete_view_untouched() {
    let source = scene(2);
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    for tick in 0..=1 {
        if tick > 0 {
            r.step(&sim).unwrap();
        }
        let parts = a.parts(&mut r);
        let before = a.m.ground().clone();
        let held = a.m.local().map(|s| s.tick);
        let data = unpack(&parts);
        let h = Header::parse(&parts[0]).unwrap().0;
        assert_eq!(data["personal"]["tick"], json!(tick));
        assert_eq!(data["changed"].as_array().unwrap().len(), 2);
        // Keep the frame length and checksum consistent with each edited image.
        for (path, bad) in [
            ("/personal/peers/0/feet/1", json!(1.0e6)),
            ("/personal/peers/0/velocity/0", json!(101.)),
            ("/personal/peers/0/held_kind", json!(13)),
            ("/personal/peers/0/id", json!(500)),
            ("/personal/id", json!(101)),
            ("/personal/kit/next_id", json!(1_234_567)),
            ("/personal/kit/projection", json!(1)),
            ("/personal/tick", json!(tick + 1)),
            ("/changed/0/pose/base/1", json!(1.0e6)),
            ("/changed/0/anchor/1", json!(-1.0e6)),
            ("/changed/0/pose/base/0", json!(500.)),
            ("/changed/0/pose/quality", json!(101)),
            ("/changed/0/pose/rotation", json!([0., 0., 0., 0.])),
            ("/changed/1/pose/id", json!(1)),
            ("/changed/1/pose/id", json!(ItemId::MAX)),
            ("/removed", json!([5])),
            ("/removed", json!([1])),
            (
                "/base",
                if tick == 0 {
                    json!({"sequence":42,"digest":vec![0;32]})
                } else {
                    Value::Null
                },
            ),
        ] {
            let mut changed = data.clone();
            *changed.pointer_mut(path).expect(path) = bad;
            let packets = make(h, changed);
            let (last, first) = packets.split_last().unwrap();
            for p in first {
                assert_eq!(a.receive(p), Progress::Unchanged);
            }
            assert!(
                a.m.receive(&mut a.c, last).is_err(),
                "accepted {path} at {tick}"
            );
            assert_eq!(a.m.local().map(|s| s.tick), held);
            assert_eq!(a.m.ground(), &before);
            assert_eq!(a.m.missing().collect::<Vec<_>>(), [0]);
        }
        let mut bad = parts[0].clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(a.receive(&bad), Progress::Unchanged);
        assert!(a.m.receive(&mut a.c, &parts[0]).is_err());
        assert_eq!(a.receive(&bad), Progress::Unchanged);
        for p in &parts[1..parts.len() - 1] {
            assert_eq!(a.receive(p), Progress::Unchanged);
        }
        assert!(a.m.receive(&mut a.c, parts.last().unwrap()).is_err());
        assert_eq!(a.m.ground(), &before);
        assert_eq!(a.m.local().map(|s| s.tick), held);
        let good = a.sync(&mut r);
        assert_eq!(good.tick, tick);
        assert_eq!(good.full, tick == 0);
    }
}

#[test]
fn a_mirror_requires_the_confirmed_route_and_the_agreed_source() {
    let source = rules();
    let mut r = room(&source, 60);
    let [a, b] = ids();
    let mut c = Connection::new(a, Contract::from_bytes(&source, None)).unwrap();
    let good = Arc::new(Scenario::load(&source).unwrap());
    assert!(Mirror::new(&mut c, good.clone()).is_err());
    for _ in 0..2 {
        let res = message(&mut r, a, c.handshake().unwrap());
        c.receive(Reply::decode(&res).unwrap());
    }
    let different = [source.clone(), vec![b' ']].concat();
    let bad = Arc::new(Scenario::load(&different).unwrap());
    assert!(Mirror::new(&mut c, bad).is_err());
    let mut m = Mirror::new(&mut c, good.clone()).unwrap();
    let mut buf = [0; DATAGRAM];
    let n = m.pull(&c, 0, &mut buf).unwrap();
    let response = route(&mut r, b, &buf[..n]);
    assert!(matches!(
        Reply::decode(&response),
        Some(Reply::Closed { .. })
    ));
    assert!(r.seats.iter().all(|s| s.publisher.next.is_none()));
    let mut out = [0; DATAGRAM];
    assert!(r.datagram(a, b"?{}", &mut out).unwrap().is_none());
    assert!(
        r.datagram(a, &[b'?'; DATAGRAM + 1], &mut out)
            .unwrap()
            .is_none()
    );
    drop(m);
    assert!(Mirror::new(&mut c, good).is_err());
}

pub(super) fn accepts_copy(
    a: &mut Peer,
    parts: &[Vec<u8>],
    change: impl FnOnce(&mut Value),
) -> bool {
    let mut image = unpack(parts);
    change(&mut image);
    let displayed = |peer: &Peer| {
        peer.m.local().map(|s| {
            (
                s.tick,
                s.life.vision(),
                s.player.position,
                s.peers.clone(),
                s.actor().state.gameplay_revision(),
                s.actor().state.items().to_vec(),
                s.ack,
                s.actor().last_binding(),
                s.actor().quick().iter().collect::<Vec<_>>(),
                serde_json::to_value(&s.actor().flags).unwrap(),
            )
        })
    };
    let before = displayed(a);
    let ground = a.m.ground().clone();
    let h = Header::parse(&parts[0]).unwrap().0;
    let packets = make(h, image);
    let (last, first) = packets.split_last().unwrap();
    for p in first {
        assert_eq!(a.receive(p), Progress::Unchanged);
    }
    if a.m.receive(&mut a.c, last).is_ok() {
        return true;
    }
    assert_eq!(before, displayed(a));
    assert_eq!(a.m.ground(), &ground);
    assert_eq!(a.m.missing().collect::<Vec<_>>(), [0]);
    false
}
