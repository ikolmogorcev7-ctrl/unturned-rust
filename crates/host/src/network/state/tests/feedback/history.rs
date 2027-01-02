use super::*;

fn history(seat: usize, first: u32) -> Vec<u8> {
    let source = two_items();
    let mut r = room(&source, 360);
    let mut p = Peer::join(&mut r, &source, seat);
    let sim = Simulator::new(1).unwrap();
    let rev = if seat == 0 { 2 } else { 0 };
    let mut picks = Vec::new();
    let mut screen = PanelFeed::default();
    let mut ops = 0;
    for tick in 1..=176 {
        let request = match tick {
            140 => Some((first, GroundAction::Nearby)),
            148 => Some((first, GroundAction::Drop)),
            156 => Some((X, GroundAction::Nearby)),
            164 => Some((Y, GroundAction::Nearby)),
            _ => None,
        };
        // Diagnostic command at the actual turn, not from a stale screen.
        let mut cmd = input(&r, seat);
        if let Some((id, action)) = request {
            if action == GroundAction::Nearby {
                let item = r.active().game().observation(p.id).unwrap().ground[&id];
                let appeared = if tick > 148 && id == first { 148 } else { 0 };
                assert_eq!(item.appeared, appeared);
                picks.push((tick, id, item.anchor));
            }
            cmd = pick(&r, seat, id, action);
            assert_eq!(cmd.ground.unwrap().revision, rev + ops);
        }
        cmd.stance = PlayerStance::Prone;
        p.play(&mut r, cmd);
        r.step(&sim).unwrap();
        if let Some((id, _)) = request {
            ops += 1;
            let info = r.active().game().snapshot(seat).unwrap();
            assert_eq!(info.revision, rev + ops);
            assert_eq!(info.ground.unwrap().last_request, Some((tick, id, true)));
        }
        if tick == 120 {
            p.sync(&mut r);
            assert_eq!(p.m.ground().len(), 2);
            assert_eq!(p.m.local().unwrap().ack, None);
            let one = show(&mut screen, &p);
            assert!(one.reset);
            assert_eq!(
                (one.notices().len(), one.missed(), one.suppressed()),
                (0, 0, 0)
            );
        }
    }
    let near = [0., 0., -1.5];
    let far = [0., 0., -3.];
    let landed = match (seat, first) {
        (0, X) => [0.0833333, 0., -0.4166667],
        (0, Y) => [-0.0625, 0., -0.4375],
        (1, X) => [-0.0416667, 0., -0.625],
        (1, Y) => [-0.0625, 0., -0.5416667],
        _ => unreachable!(),
    };
    let expected = if first == X {
        [(140, X, near), (156, X, landed), (164, Y, far)]
    } else {
        [(140, Y, far), (156, X, near), (164, Y, landed)]
    };
    assert_eq!(picks.len(), expected.len());
    for (&(tick, id, got), (t, k, want)) in picks.iter().zip(expected) {
        assert_eq!((tick, id), (t, k));
        assert!(
            got.into_iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6),
            "{picks:?}"
        );
    }
    let parts = p.parts(&mut r);
    let base = "/effects/entries";
    // Replacing an accepted pickup with the actual Drop result of this
    // same instance preserves ID, definition and number of successful
    // transfers, yet leaves the owner on the wrong side of a transfer.
    for index in [0, if first == X { 2 } else { 3 }] {
        let at = format!("{base}/{index}/effect/ground/result");
        assert!(
            !validation::accepts_copy(&mut p, &parts, |d| {
                let drop = d
                    .pointer("/effects/entries/1/effect/ground/result")
                    .unwrap()
                    .clone();
                *d.pointer_mut(&at).unwrap() = drop;
            }),
            "seat {seat} first {first}: {at}"
        );
        assert_eq!(show(&mut screen, &p).notices().len(), 0);
    }
    for (index, field, value) in [
        (if first == X { 2 } else { 3 }, "appeared", 0),
        (0, "kind", if first == X { 45 } else { 13 }),
    ] {
        let path = format!("{base}/{index}/effect/ground/result/pickup/{field}");
        assert!(
            !validation::accepts_copy(&mut p, &parts, |d| *d.pointer_mut(&path).unwrap() =
                json!(value)),
            "seat {seat} first {first}: {path}"
        );
        assert_eq!(show(&mut screen, &p).notices().len(), 0);
    }
    // On the plane a known manual release has a fixed sound origin,
    // even when both the release and the following pickup were skipped.
    let repeat = if first == X { 2 } else { 3 };
    assert!(!validation::accepts_copy(&mut p, &parts, |d| {
        d["effects"]["entries"][repeat]["effect"]["ground"]["result"]["pickup"]["anchor"] =
            json!([1., 0., -1.]);
    }));
    assert_eq!(show(&mut screen, &p).notices().len(), 0);
    let bytes: Vec<u8> = parts
        .iter()
        .flat_map(|b| Header::parse(b).unwrap().1.iter().copied())
        .collect();
    assert_eq!(p.receive(&parts[1]), Progress::Unchanged);
    let mut cmd = pick(&r, seat, X, GroundAction::Drop);
    cmd.stance = PlayerStance::Prone;
    p.play(&mut r, cmd);
    r.step(&sim).unwrap();
    // Request the same frozen response again after an additional drop.
    let retry = p.parts(&mut r);
    for (a, b) in parts.iter().zip(&retry) {
        assert_eq!(Header::parse(a).unwrap().1, Header::parse(b).unwrap().1);
    }
    for b in &retry[1..] {
        assert_eq!(p.receive(b), Progress::Unchanged);
    }
    p.installed(&parts[0]);
    let local = p.m.local().unwrap();
    assert_eq!(local.tick, 176);
    assert_eq!(local.ack, Some((164, Y, true)));
    assert_eq!(local.actor().state.gameplay_revision(), rev + 4);
    assert_eq!(
        local
            .actor()
            .state
            .items()
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        [X, Y]
    );
    assert!(p.m.ground().is_empty());
    let result = show(&mut screen, &p);
    assert_eq!(
        (result.notices().len(), result.missed(), result.suppressed()),
        (4, 0, 0)
    );
    let mut notices = result.notices();
    let take = |&(tick, id, anchor): &(u64, u32, [f32; 3]), appeared| Notice {
        tick,
        effect: Effect::Ground {
            id,
            result: Transfer::Pickup {
                kind: if id == X { 13 } else { 45 },
                anchor,
                appeared,
                worn: false,
                gesture: true,
            },
        },
    };
    assert_eq!(notices.next(), Some(&take(&picks[0], 0)));
    let dropped = if first == X { picks[1].2 } else { picks[2].2 };
    assert_eq!(
        notices.next(),
        Some(&Notice {
            tick: 148,
            effect: Effect::Ground {
                id: first,
                result: Transfer::Drop {
                    kind: if first == X { 13 } else { 45 },
                    anchor: dropped
                }
            }
        })
    );
    assert_eq!(
        notices.next(),
        Some(&take(&picks[1], if first == X { 148 } else { 0 }))
    );
    assert_eq!(
        notices.next(),
        Some(&take(&picks[2], if first == Y { 148 } else { 0 }))
    );
    assert_eq!(notices.next(), None);
    for packet in &retry {
        assert_eq!(p.receive(packet), Progress::Unchanged);
    }
    assert_eq!(show(&mut screen, &p).notices().len(), 0);
    // Drop the reply to the first acknowledgement of 176.
    let lost = p.pull(&mut r, 0);
    let next = p.parts(&mut r);
    assert_eq!(next[0], lost);
    assert_eq!(p.sync(&mut r).tick, 177);
    let later = show(&mut screen, &p);
    let item = p.m.ground()[&X];
    assert_eq!(item.appeared, 177);
    assert_eq!(
        later.notices().copied().collect::<Vec<_>>(),
        [Notice {
            tick: 177,
            effect: Effect::Ground {
                id: X,
                result: Transfer::Drop {
                    kind: 13,
                    anchor: item.anchor
                }
            }
        }]
    );
    for packet in parts.iter().chain(&next) {
        assert_eq!(p.receive(packet), Progress::Unchanged);
    }
    assert_eq!(show(&mut screen, &p).notices().len(), 0);
    // A window that has never been displayed must not play past sounds.
    let opening = show(&mut PanelFeed::default(), &p);
    assert_eq!(
        (
            opening.notices().len(),
            opening.missed(),
            opening.suppressed()
        ),
        (0, 0, 5)
    );
    println!("seat {seat} first {first}, {} bytes {picks:?}", bytes.len());
    bytes
}

#[test]
fn different_first_pickups_remain_distinguishable_after_the_same_final_receipt() {
    let equal: Vec<_> = (0..2)
        .filter(|&seat| history(seat, X) == history(seat, Y))
        .collect();
    assert!(equal.is_empty(), "identical payload on {equal:?}");
}

#[test]
fn the_other_player_can_return_an_item_again_between_two_acknowledged_views() {
    let sim = Simulator::new(1).unwrap();
    let source = two_items();
    for seat in 0..2 {
        for first in [X, Y] {
            let mut r = room(&source, 360);
            let mut peers = [
                Peer::join(&mut r, &source, seat),
                Peer::join(&mut r, &source, 1 - seat),
            ];
            let mut feeds = [PanelFeed::default(), PanelFeed::default()];
            for tick in 1..=176 {
                let request = match tick {
                    140 => Some((0, first, GroundAction::Nearby)),
                    148 => Some((0, first, GroundAction::Drop)),
                    150 => Some((1, first, GroundAction::Nearby)),
                    152 => Some((1, first, GroundAction::Drop)),
                    156 => Some((0, X, GroundAction::Nearby)),
                    164 => Some((0, Y, GroundAction::Nearby)),
                    _ => None,
                };
                for (i, peer) in peers.iter().enumerate() {
                    let mut cmd = input(&r, seat ^ i);
                    if let Some((actor, id, action)) = request
                        && i == actor
                    {
                        cmd = pick(&r, seat ^ i, id, action);
                    }
                    cmd.stance = PlayerStance::Prone;
                    peer.play(&mut r, cmd);
                }
                r.step(&sim).unwrap();
                if tick == 120 {
                    for (peer, feed) in peers.iter_mut().zip(&mut feeds) {
                        peer.sync(&mut r);
                        show(feed, peer);
                    }
                }
            }
            for peer in &mut peers {
                peer.sync(&mut r);
            }
            let owner = show(&mut feeds[0], &peers[0]);
            let neighbor = show(&mut feeds[1], &peers[1]);
            assert_eq!(
                owner.notices().map(|n| n.tick).collect::<Vec<_>>(),
                [140, 148, 156, 164]
            );
            assert_eq!(
                neighbor.notices().map(|n| n.tick).collect::<Vec<_>>(),
                [150, 152]
            );
            let returned = match neighbor.notices().nth(1).unwrap().effect {
                Effect::Ground {
                    id,
                    result: Transfer::Drop { anchor, .. },
                } if id == first => anchor,
                other => panic!("{other:?}"),
            };
            let expected = match (seat, first) {
                (0, X) => [-0.04166667, 0., -0.625],
                (0, Y) => [-0.0625, 0., -0.5416667],
                (1, X) => [0.08333333, 0., -0.4166666],
                (1, Y) => [-0.0625, 0., -0.4375],
                _ => unreachable!(),
            };
            assert!(
                returned
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 1e-6),
                "{returned:?}"
            );
            let t = if first == X { 156 } else { 164 };
            assert!(matches!(owner.notices().find(|n|n.tick==t).unwrap().effect,
                Effect::Ground{id,result:Transfer::Pickup{appeared:152,anchor,..}} if id==first && anchor==returned));
            assert_eq!(show(&mut feeds[0], &peers[0]).notices().len(), 0);
            assert_eq!(show(&mut feeds[1], &peers[1]).notices().len(), 0);
        }
    }
}

#[test]
fn sound_anchors_match_known_releases_even_on_intermediate_turns() {
    let sim = Simulator::new(1).unwrap();
    let source = two_items();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for (index, tag) in [(0, "pickup"), (1, "drop")] {
            let mut r = room(&source, 60);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            let old = p.m.ground()[&X];
            show(&mut feed, &p);
            r.step(&sim).unwrap();
            for action in [GroundAction::Nearby, GroundAction::Drop] {
                let cmd = pick(&r, seat, X, action);
                p.play(&mut r, cmd);
                r.step(&sim).unwrap();
            }
            r.step(&sim).unwrap();
            let parts = p.parts(&mut r);
            let fresh = r.active().game().observation(p.id).unwrap().ground[&X];
            assert_eq!((old.appeared, fresh.appeared), (0, 3));
            if validation::accepts_copy(&mut p, &parts, |v| {
                let anchor = &mut v["effects"]["entries"][index]["effect"]["ground"]["result"][tag]
                    ["anchor"];
                assert_eq!(
                    serde_json::from_value::<[f32; 3]>(anchor.clone()).unwrap(),
                    if index == 0 { old.anchor } else { fresh.anchor }
                );
                *anchor = json!([1., 0., -1.]);
            }) {
                accepted.push((seat, tag));
                continue;
            }
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
            p.sync(&mut r);
            let delivered = show(&mut feed, &p);
            assert_eq!(
                delivered.notices().map(|n| n.tick).collect::<Vec<_>>(),
                [2, 3]
            );
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn a_release_corrected_at_the_map_edge_keeps_its_date_but_moves_its_sound() {
    let sim = Simulator::new(1).unwrap();
    let mut scene: Value = serde_json::from_slice(&two_items()).unwrap();
    scene["geometry"] = json!({
        "spawn":[0.,0.,0.],
        "terrain":{"origin":[-2.,-4.],"spacing":1.,"dimensions":[5,9],"heights":vec![0.;45]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]
    });
    scene["spawns"][1]["position"] = json!([2.5, 0., -1.5]);
    let source = serde_json::to_vec(&scene).unwrap();
    for seat in 0..2 {
        for observe in [false, true] {
            let mut r = room(&source, 60);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            let start = p.m.ground()[&X];
            assert_eq!((start.appeared, start.anchor), (0, [2.5, 0., -1.5]));
            show(&mut feed, &p);
            r.step(&sim).unwrap();
            let moved = r.active().game().observation(p.id).unwrap().ground[&X];
            assert_eq!((moved.appeared, moved.anchor), (0, [1.9, 0., -1.5]));
            if observe {
                p.sync(&mut r);
            }
            let cmd = pick(&r, seat, X, GroundAction::Nearby);
            p.play(&mut r, cmd);
            for _ in 2..=4 {
                r.step(&sim).unwrap();
            }
            p.sync(&mut r);
            let shown = show(&mut feed, &p);
            assert!(
                matches!(shown.notices().copied().collect::<Vec<_>>().as_slice(),
               [Notice{tick:2,effect:Effect::Ground{id:X,result:Transfer::Pickup{appeared:0, anchor,..}}}] if *anchor==moved.anchor)
            );
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
        }
    }
}

#[test]
fn an_old_release_can_enter_view_and_be_picked_up_between_two_received_images() {
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&scene(1)).unwrap();
    profile["geometry"] = json!({"spawn":[127.,0.,1.],
        "terrain":{"origin":[0.,0.],"spacing":64.,"dimensions":[9,3],"heights":vec![0.;27]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    profile["spawns"][0]["position"] = json!([257., 0., 1.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut failed = Vec::new();
    for seat in 0..2 {
        for observe in [true, false] {
            let mut r = room(&source, 5000);
            let mut p = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            p.sync(&mut r);
            assert!(p.m.ground().is_empty());
            show(&mut feed, &p);
            for t in 1..=1710 {
                p.play(
                    &mut r,
                    Command {
                        axes: [1000, 0],
                        ..neutral()
                    },
                );
                r.step(&sim).unwrap();
                if t == 20 && observe {
                    assert_eq!(p.sync(&mut r).changed, [1]);
                    assert_eq!(p.m.ground()[&1].appeared, 0);
                }
            }
            let seen = r.active().game().observation(p.id).unwrap().ground[&1];
            assert_eq!(seen.appeared, 0);
            let cmd = pick(&r, seat, 1, GroundAction::Nearby);
            p.play(&mut r, cmd);
            r.step(&sim).unwrap();
            assert!(
                r.active()
                    .game()
                    .seat_inventory(p.id)
                    .unwrap()
                    .state
                    .item(1)
                    .is_some()
            );
            r.step(&sim).unwrap();
            let parts = p.parts(&mut r);
            for b in &parts[1..] {
                assert_eq!(p.receive(b), Progress::Unchanged);
            }
            match p.m.receive(&mut p.c, &parts[0]) {
                Ok(Progress::Installed(_)) => {}
                other => {
                    failed.push((seat, observe, format!("{other:?}")));
                    continue;
                }
            }
            let shown = show(&mut feed, &p);
            assert_eq!(shown.notices().len(), 1);
            assert!(
                matches!(shown.notices().next().unwrap().effect,Effect::Ground{id:1,result:Transfer::Pickup{appeared:0,anchor,..}} if anchor==seen.anchor)
            );
            assert_eq!(shown.notices().next().unwrap().tick, 1711);
            assert_eq!(p.m.local().unwrap().ack, Some((1711, 1, true)));
            for b in parts {
                assert_eq!(p.receive(&b), Progress::Unchanged);
            }
            assert_eq!(show(&mut feed, &p).notices().len(), 0);
            r.finish().unwrap();
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
