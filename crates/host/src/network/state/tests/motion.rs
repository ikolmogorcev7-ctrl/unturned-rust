use super::*;

// Use a fresh stamp for each copy. A refusal here tests reconstruction
// and installation, independently of transit checks.
fn deliver(a: &mut Peer, header: Header, raw: &[u8]) -> std::io::Result<Progress> {
    let h = Header {
        stamp: Stamp::of(header.stamp.sequence, raw),
        size: raw.len() as u32,
        ..header
    };
    let mut out = [0; DATAGRAM];
    for part in (0..h.count()).rev() {
        let n = Header { part, ..h }.write(raw, &mut out)?;
        let result = a.m.receive(&mut a.c, &out[..n])?;
        if part == 0 {
            return Ok(result);
        }
        assert_eq!(result, Progress::Unchanged);
    }
    panic!("empty image");
}

#[test]
fn mixed_pose_delta_applies_once_and_invalid_rows_preserve_the_base() {
    let mut profile: Value = serde_json::from_slice(&scene(64)).unwrap();
    profile["spawns"][2]["position"] = json!([512., 0., 0.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let sim = Simulator::new(1).unwrap();
    a.sync(&mut r);
    let before = a.m.ground().clone();
    assert_eq!(before.len(), 63);
    assert!(!before.contains_key(&3));
    // Two turns allow the fifth item to be picked up and released.
    r.step(&sim).unwrap();
    r.step(&sim).unwrap();
    let parts = a.parts(&mut r);
    let h = Header::parse(&parts[0]).unwrap().0;
    let bytes: Vec<_> = parts
        .iter()
        .flat_map(|b| Header::parse(b).unwrap().1.iter().copied())
        .collect();
    let mut image = Image::decode(&bytes, &before).unwrap();
    let mut expected = before.clone();
    expected.remove(&2);
    let mut arrival = before[&2];
    arrival.pose.id = 3;
    expected.insert(3, arrival);
    for (&id, entry) in &mut expected {
        match id {
            3 => {}
            4 => entry.anchor[0] += 0.125,
            5 => entry.appeared = 2,
            _ => entry.pose.base[1] += 0.25,
        }
    }
    image.changed = expected.values().copied().collect();
    image.removed = vec![2];
    let full_size = serde_json::to_vec(&image).unwrap().len();
    let valid = image.encode(&before).unwrap();
    assert!(valid.len() < full_size);
    assert_eq!(valid[0], b'M');
    let rows = usize::from(u16::from_le_bytes([valid[1], valid[2]]));
    assert_eq!(rows, 60);
    let split = 3 + rows * 32;
    let plain: Image = serde_json::from_slice(&valid[split..]).unwrap();
    assert_eq!(
        plain.changed.iter().map(|x| x.pose.id).collect::<Vec<_>>(),
        [3, 4, 5]
    );
    assert_eq!(plain.removed, [2]);
    for (offset, word) in [
        (3, 0_u32), // zero ID
        (3, 3),     // newly visible, no baseline
        (3, 4),     // same ID in the ordinary changes
        (3, 2),     // simultaneously removed
        (35, 1),    // duplicate within the pose rows
        (7, f32::NAN.to_bits()),
        (11, 1e6_f32.to_bits()),
        (19, 3.0_f32.to_bits()), // invalid rotation
    ] {
        let mut bad = valid.clone();
        bad[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
        assert!(
            deliver(&mut a, h, &bad).is_err(),
            "accepted {word} at {offset}"
        );
        assert_eq!(a.m.local().unwrap().tick, 0);
        assert_eq!(a.m.ground(), &before);
    }
    for raw in [&valid[..split - 1], &[b'M', 255, 255], &[b'M', 0, 0]] {
        assert!(deliver(&mut a, h, raw).is_err());
        assert_eq!(a.m.ground(), &before);
    }
    let Progress::Installed(app) = deliver(&mut a, h, &valid).unwrap() else {
        panic!("missing delta");
    };
    assert_eq!(app.tick, 2);
    assert_eq!(app.changed, expected.keys().copied().collect::<Vec<_>>());
    assert_eq!(app.removed, [2]);
    assert_eq!(a.m.ground(), &expected);
    assert_eq!(deliver(&mut a, h, &valid).unwrap(), Progress::Unchanged);
    assert_eq!(a.m.ground(), &expected);
}
