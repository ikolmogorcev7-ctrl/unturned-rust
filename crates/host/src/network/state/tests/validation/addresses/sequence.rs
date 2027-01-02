use super::*;

// Reference execution applies each successful binding on its own turn.
// Local inventory openings happen on the same displayed pictures as in
// the sampled path, independently for the two displays.
#[test]
fn irregular_delivery_matches_every_successful_refresh_with_two_independent_menus() {
    let src = bag_source();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&src, 90);
    let mut clients = [Peer::join(&mut r, &src, 0), Peer::join(&mut r, &src, 1)];
    for client in &mut clients {
        client.sync(&mut r);
    }
    let mut screens = [
        [Display::default(), Display::default()],
        [Display::default(), Display::default()],
    ];
    let mut reference = [[ShortcutAddresses::default(); 2]; 2];
    let mut probes = [0; 5];
    let mut different = [0; 2];
    let start = clients
        .each_ref()
        .map(|a| a.m.local().unwrap().actor().state.gameplay_revision());
    let mut random = 0x70bb_12d5_u32;
    let mut choose = |n| {
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        (random >> 8) % n
    };
    for (i, a) in clients.iter().enumerate() {
        for j in 0..2 {
            screens[i][j].show(a, false);
            reference[i][j] = ShortcutAddresses::new(a.m.local().unwrap().actor());
        }
    }
    const END: u64 = 480;
    for tick in 1..=END {
        for a in &clients {
            let actor = r.active().game().seat_inventory(a.id).unwrap();
            let revision = actor.state.gameplay_revision();
            let index = choose(8u32) as u8;
            let it = actor
                .state
                .items()
                .iter()
                .filter(|it| it.kind == 337)
                .nth(choose(3) as usize)
                .unwrap();
            let from = it.place.unwrap();
            let cmd = match choose(11) {
                0..=2 => bind_key(revision, index, Some(it.id)),
                3 => bind_key(revision, index, None),
                4 => bind_key(revision, index, Some(999)),
                5 => bind_key(revision + 1, index, Some(it.id)),
                6 | 7 => carry(revision, Action::Transfer(it.id, 5 - from.page)),
                8 | 9 => carry(
                    revision,
                    Action::Move(
                        it.id,
                        place_on(from.page, choose(if from.page == 2 { 5 } else { 2 })),
                    ),
                ),
                _ => neutral(),
            };
            a.play(&mut r, cmd);
        }
        r.step(&sim).unwrap();
        for (i, a) in clients.iter_mut().enumerate() {
            let actor = r.active().game().seat_inventory(a.id).unwrap();
            if let Some(ack) = actor.last_binding().filter(|a| a.0 == tick) {
                if ack.3.is_none() {
                    probes[0] += 1;
                    for keys in &mut reference[i] {
                        keys.refresh(actor, Some(usize::from(ack.1)));
                    }
                } else {
                    probes[1] += 1;
                }
            }
            if tick == END || tick % 13 == 0 || choose(3) == 0 {
                let packets = a.parts(&mut r);
                for p in &packets[1..] {
                    assert_eq!(a.receive(p), Progress::Unchanged);
                }
                let received = a.m.receive(&mut a.c, &packets[0]);
                assert!(
                    matches!(received, Ok(Progress::Installed(_))),
                    "seat {i} tick {tick} {received:?}, edits {:?}",
                    unpack(&packets).get("shortcuts")
                );
                probes[2] += 1;
                let actor = r.active().game().seat_inventory(a.id).unwrap();
                for j in 0..2 {
                    if tick != END && j == 1 && choose(3) != 0 {
                        continue;
                    }
                    let open = choose(4) == 0;
                    if open {
                        reference[i][j].refresh(actor, None);
                        probes[3] += 1;
                    }
                    screens[i][j].show(a, open);
                    assert_eq!(
                        screens[i][j].keys, reference[i][j],
                        "seat {i} display {j} at {tick}"
                    );
                    if j == 1 && screens[i][0].keys != screens[i][1].keys {
                        different[i] += 1;
                    }
                    if tick == 5 && i == 0 {
                        let key = screens[i][j].keys.get(3).unwrap();
                        assert_eq!((key.page, key.cell), (3 - j as u8, [0, 0]));
                    }
                    probes[4] += 1;
                }
            }
        }
    }
    eprintln!("successful edits, rejected, received, Tab, displays: {probes:?}");
    assert_eq!(probes, [344, 184, 348, 131, 472]);
    assert_eq!(different, [11, 8]);
    for (i, client) in clients.iter().enumerate() {
        let actor = client.m.local().unwrap().actor();
        assert_eq!(actor.state.gameplay_revision() - start[i], [113, 128][i]);
        let items: Vec<_> = actor
            .state
            .items()
            .iter()
            .filter(|it| it.kind == 337)
            .map(|it| it.id)
            .collect();
        assert_eq!(items, [[2, 1, 3], [5, 7, 6]][i]);
        let assigned: Vec<_> = actor
            .quick()
            .iter()
            .skip(2)
            .enumerate()
            .filter_map(|(i, id)| id.map(|id| (i, id)))
            .collect();
        if i == 0 {
            assert_eq!(assigned, [(0, 2), (6, 3)]);
        } else {
            assert!(assigned.is_empty());
        }
        for screen in &screens[i] {
            let cells: Vec<_> = (0..8)
                .filter_map(|j| {
                    screen.keys.get(j).map(|cell| {
                        (
                            j,
                            cell.page,
                            cell.cell,
                            cell.occupant(actor).map(|it| it.id),
                        )
                    })
                })
                .collect();
            if i == 0 {
                assert_eq!(cells, [(0, 3, [0, 1], Some(2)), (6, 3, [0, 0], Some(3))]);
            } else {
                assert_eq!(cells, [(3, 2, [0, 0], Some(5))]);
            }
        }
    }
}
