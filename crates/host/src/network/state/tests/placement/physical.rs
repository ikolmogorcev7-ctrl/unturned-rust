//! The world can accept a released item even when it cannot be drawn
//! in a cell. A wide and a narrow list must produce the same physical drop.
use super::*;
use crate::network::PanelFeed;
use native_engine::{Player, simulation::TurnInput};

fn source(width: u8) -> Vec<u8> {
    let mut profile: Value = serde_json::from_slice(&scene(2)).unwrap();
    profile["nearby"]["size"] = json!([width, 16]);
    profile["spawns"][0]["kind"] = json!(337);
    let eye = Player::spawn([0.; 3]).eye_height();
    profile["spawns"][0]["position"] = json!([0., eye - 0.75, -2.]);
    serde_json::to_vec(&profile).unwrap()
}

fn run(seat: usize, width: u8) -> Vec<u8> {
    let source = source(width);
    let sim = Simulator::new(1).unwrap();
    let mut room = room(&source, 60);
    let mut p = Peer::join(&mut room, &source, seat);
    let mut friend = Peer::join(&mut room, &source, 1 - seat);
    assert_eq!(p.sync(&mut room).tick, 0);
    friend.sync(&mut room);
    let start = p.m.snapshot().unwrap();
    let rev = start.local().actor().state.gameplay_revision();
    let other = friend.m.local().unwrap().actor().state.gameplay_revision();
    let eye = Player::spawn([0.; 3]).eye_height();
    let mut list = PanelFeed::default();
    let mut show = |image: &SeatImage| {
        let v = list
            .present(image, Some([0., eye, 0.]), |_, _| true)
            .unwrap();
        assert_eq!(list.bodies().values().len(), image.ground().len());
        assert_eq!(
            v.actor.state.ground_item(1).is_some(),
            width >= 2 && image.ground().contains_key(&1)
        );
        assert!(v.actor.state.ground_item(2).is_some());
        assert_eq!(
            v.actor.state.gameplay_revision(),
            image.local().actor().state.gameplay_revision()
        );
    };
    show(&start);
    p.play(&mut room, request(&p, 1, PickupTarget::Aim));
    room.step(&sim).unwrap();
    assert_eq!(p.sync(&mut room).removed, [1]);
    friend.sync(&mut room);
    let held = p.m.snapshot().unwrap();
    assert_eq!(held.local().ack, Some((1, 1, true)));
    assert_eq!(held.local().actor().state.gameplay_revision(), rev + 1);
    show(&held);
    p.play(&mut room, drop_item(&p, 1));
    room.step(&sim).unwrap();
    p.sync(&mut room);
    friend.sync(&mut room);
    let drop = p.m.snapshot().unwrap();
    assert_eq!(
        drop.local().ack,
        Some((2, 1, true)),
        "seat={seat} width={width}"
    );
    assert_eq!(drop.local().actor().state.gameplay_revision(), rev + 2);
    assert!(drop.local().actor().state.item(1).is_none());
    assert_eq!(
        friend.m.local().unwrap().actor().state.gameplay_revision(),
        other
    );
    assert_eq!(drop.ground(), friend.m.ground());
    assert_eq!(drop.ground().len(), 2);
    let released = drop.ground()[&1];
    let before = start.ground()[&1].pose;
    let sample = released.pose;
    assert_eq!(
        (
            sample.id,
            sample.kind,
            sample.quality,
            sample.water,
            sample.fill_percent
        ),
        (
            before.id,
            before.kind,
            before.quality,
            before.water,
            before.fill_percent
        )
    );
    assert_eq!(released.appeared, 2);
    let expected = [-0.0625, 0., [-0.4375, -0.5416667][seat]];
    for (a, b) in released.anchor.into_iter().zip(expected) {
        assert!((a - b).abs() < 1e-6);
    }
    show(&drop);
    let mut restored = history::restore(&room, &source);
    let mut again = Peer::join(&mut restored, &source, seat);
    again.sync(&mut restored);
    let loaded = again.m.ground()[&1];
    assert_eq!(loaded.appeared, 0);
    assert_eq!(loaded.anchor, released.anchor);
    assert_eq!(loaded.pose, sample);

    let body = released.body(drop.local().actor().rules()).unwrap();
    let [x, y, z] = body.pivot.to_array();
    let [yaw, pitch] = TurnInput::wire_angles(x.atan2(-z), (y - eye).atan2(x.hypot(z))).unwrap();
    eprintln!(
        "manual seat={seat} width={width} from={rev} release={released:?} aim=[{yaw},{pitch}]"
    );
    // Install a fresh aim naming the correct release on each link.
    for (peer, game) in [(&mut p, &mut room), (&mut again, &mut restored)] {
        let aimed = Command {
            yaw,
            pitch,
            ..request(peer, 1, PickupTarget::Aim)
        };
        peer.play(game, aimed);
        game.step(&sim).unwrap();
        assert_eq!(peer.sync(game).removed, [1]);
        assert_eq!(peer.m.local().unwrap().ack, Some((3, 1, true)));
        assert_eq!(
            peer.m.local().unwrap().actor().state.gameplay_revision(),
            rev + 3
        );
        assert!(peer.m.local().unwrap().actor().state.item(1).is_some());
    }
    assert!(frozen(&room) == frozen(&restored));
    let mut path = vec![sample];
    // Throw once more and let the instance move freely. Compare this
    // release, the angle and all subsequent motion across page widths.
    for tick in 4..=36 {
        if tick == 4 {
            p.play(&mut room, drop_item(&p, 1));
        }
        room.step(&sim).unwrap();
        p.sync(&mut room);
        assert_eq!(p.m.ground()[&1].appeared, 4);
        path.push(p.m.ground()[&1].pose);
    }
    assert_ne!(path[1].base, path[9].base);
    room.finish().unwrap();
    restored.finish().unwrap();
    serde_json::to_vec(&path).unwrap()
}

#[test]
fn the_host_manual_drop_and_the_next_aim_do_not_depend_on_the_display_width() {
    for seat in 0..2 {
        let wide = run(seat, 8);
        let narrow = run(seat, 1);
        assert!(wide == narrow);
    }
}

fn spill_profile(swap: bool, width: u8) -> Vec<u8> {
    let mut profile: Value =
        serde_json::from_slice(&super::super::overflow::garment(swap)).unwrap();
    profile["nearby"]["size"] = json!([width, 16]);
    profile["catalog"][0]["definition"]["size"] = json!([2, 2]);
    profile["catalog"][1]["definition"]["storage"]["size"] = json!([4, 2]);
    profile["items"][1]["place"]["cell"] = json!([0, 0]);
    profile["items"][2]["place"]["cell"] = json!([2, 0]);
    serde_json::to_vec(&profile).unwrap()
}

fn spill(seat: usize, swap: bool, width: u8) -> Vec<u8> {
    use native_engine::inventory::{Action, actor::Edit};
    let source = spill_profile(swap, width);
    let mut room = room(&source, 60);
    let sim = Simulator::new(1).unwrap();
    let mut owner = Peer::join(&mut room, &source, seat);
    let mut other = Peer::join(&mut room, &source, 1 - seat);
    owner.sync(&mut room);
    other.sync(&mut room);
    let ids = |p: &Peer, kind| {
        p.m.local()
            .unwrap()
            .actor()
            .state
            .items()
            .iter()
            .filter(|item| item.kind == kind)
            .map(|item| item.id)
            .collect::<Vec<_>>()
    };
    let loose = ids(&owner, 42);
    assert_eq!(loose.len(), 2);
    if seat == 0 {
        assert_eq!(loose, [1, 5]);
    }
    let manual = ids(&other, 42)[0];
    let action = if swap {
        Action::Wear(ids(&owner, 44)[0])
    } else {
        Action::Remove(ids(&owner, 43)[0])
    };
    for _ in 1..=32 {
        owner.play(
            &mut room,
            Command {
                axes: [-1000, 0],
                ..neutral()
            },
        );
        other.play(
            &mut room,
            Command {
                axes: [1000, 0],
                ..neutral()
            },
        );
        room.step(&sim).unwrap();
        owner.sync(&mut room);
        other.sync(&mut room);
    }
    for p in [&owner, &other] {
        assert_eq!(p.m.local().unwrap().actor().state.gameplay_revision(), 0);
    }
    owner.play(
        &mut room,
        Command {
            inventory: Some(Edit {
                revision: 0,
                action,
            }),
            ..neutral()
        },
    );
    other.play(&mut room, drop_item(&other, manual));
    room.step(&sim).unwrap();
    let changes = owner.sync(&mut room);
    other.sync(&mut room);
    assert_eq!(
        changes.changed.len(),
        3,
        "seat={seat} swap={swap} width={width}"
    );
    assert_eq!(owner.m.ground(), other.m.ground());
    let mut feed = PanelFeed::default();
    let mut path = Vec::new();
    for (p, ids, is_manual) in [
        (&owner, &loose[..], false),
        (&other, std::slice::from_ref(&manual), true),
    ] {
        let now = p.m.local().unwrap();
        assert_eq!(now.actor().state.gameplay_revision(), 1);
        let [x, _, z] = now.player.position;
        assert!(if is_manual { x > 2. } else { x < -2. });
        for &id in ids {
            let item = &p.m.ground()[&id];
            assert_eq!(item.appeared, 33);
            assert!(now.actor().state.item(id).is_none());
            let (offset, _) = native_engine::ground::scatter(id, 1, 0., !is_manual);
            let actual = &item.anchor;
            assert!(
                (actual[0] - x - offset.x).abs() < 1e-6 && (actual[2] - z - offset.z).abs() < 1e-6
            );
            assert_eq!(item.pose.kind, 42);
            path.push((item.pose, item.anchor));
        }
    }
    let at = owner.m.snapshot().unwrap();
    let [x, _, z] = at.local().player.position;
    let shown = feed.present(&at, Some([x, 1.75, z]), |_, _| true).unwrap();
    assert_eq!(feed.bodies().values().len(), 3);
    assert_eq!(
        shown.actor.state.ground_items().count(),
        if width < 2 { 0 } else { 2 }
    );
    assert_eq!(other.m.local().unwrap().ack, Some((33, manual, true)));
    let mut restored = history::restore(&room, &source);
    let mut again = Peer::join(&mut restored, &source, seat);
    again.sync(&mut restored);
    for id in &loose {
        assert_eq!(again.m.ground()[id].appeared, 0);
        assert_eq!(again.m.ground()[id].pose, owner.m.ground()[id].pose);
        assert_eq!(again.m.ground()[id].anchor, owner.m.ground()[id].anchor);
    }
    for (index, id) in loose.iter().copied().enumerate() {
        for (p, r) in [(&mut owner, &mut room), (&mut again, &mut restored)] {
            // The one-column list has no cell for this item. Aim at
            // the physical centre in the current image on both links.
            let now = p.m.local().unwrap();
            let [px, py, pz] = now.player.position;
            let body = p.m.ground()[&id].body(now.actor().rules()).unwrap();
            let [tx, ty, tz] = body.visual.to_array();
            let (dx, dy, dz) = (tx - px, ty - py - now.player.eye_height(), tz - pz);
            let [yaw, pitch] =
                TurnInput::wire_angles(dx.atan2(-dz), dy.atan2(dx.hypot(dz))).unwrap();
            p.play(
                r,
                Command {
                    yaw,
                    pitch,
                    ..request(p, id, PickupTarget::Aim)
                },
            );
            r.step(&sim).unwrap();
            assert_eq!(
                p.sync(r).removed,
                [id],
                "seat={seat} id={id} width={width} aim={yaw},{pitch}"
            );
            eprintln!(
                "spill seat={seat} swap={swap} width={width} id={id} anchor={:?} aim={yaw},{pitch}",
                body.anchor.to_array()
            );
            assert_eq!(
                p.m.local().unwrap().ack,
                Some((34 + index as u64, id, true))
            );
        }
        assert!(frozen(&room) == frozen(&restored));
    }
    assert_eq!(
        owner.m.ground().keys().copied().collect::<Vec<_>>(),
        [manual]
    );
    assert_eq!(
        owner.m.local().unwrap().actor().state.gameplay_revision(),
        3
    );
    room.finish().unwrap();
    restored.finish().unwrap();
    serde_json::to_vec(&path).unwrap()
}

#[test]
fn two_spills_and_a_simultaneous_manual_drop_use_their_own_origins() {
    for seat in 0..2 {
        for swap in [false, true] {
            let baseline = spill(seat, swap, 8);
            assert_eq!(baseline, spill(seat, swap, 1));
        }
    }
}

#[test]
fn replacing_a_bag_then_removing_it_preserves_personal_order_after_two_earlier_spills() {
    use native_engine::inventory::{Action, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    for filled in [false, true] {
        let mut profile: Value = serde_json::from_slice(&spill_profile(true, 1)).unwrap();
        profile["catalog"][2]["definition"]["storage"]["size"] = json!([4, 2]);
        if filled {
            profile["hands"]["size"] = json!([1, 1]);
            profile["catalog"][1]["definition"]["storage"]["size"] = json!([6, 2]);
            profile["catalog"][2]["definition"]["size"] = json!([2, 2]);
            profile["items"][3]["place"] = json!({"page":3,"cell":[4,0]});
        }
        let source = serde_json::to_vec(&profile).unwrap();
        let mut room = room(&source, 60);
        let mut p = Peer::join(&mut room, &source, 0);
        let mut viewer = Peer::join(&mut room, &source, 1);
        p.sync(&mut room);
        viewer.sync(&mut room);
        let ids = |m: &Peer| {
            m.m.local()
                .unwrap()
                .actor()
                .state
                .items()
                .iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        let edit = |revision, action| Command {
            inventory: Some(Edit { revision, action }),
            ..neutral()
        };
        p.play(&mut room, edit(0, Action::Wear(3)));
        room.step(&sim).unwrap();
        assert!(p.sync(&mut room).changed.is_empty());
        assert_eq!(ids(&p), [2, 1, 5, 3]);
        assert_eq!(
            p.m.local().unwrap().actor().state.item(3).unwrap().place,
            None
        );
        p.play(&mut room, edit(1, Action::Remove(3)));
        room.step(&sim).unwrap();
        let spilled = if filled { vec![1, 3, 5] } else { vec![1, 5] };
        assert_eq!(p.sync(&mut room).changed, spilled, "filled={filled}");
        assert_eq!(viewer.sync(&mut room).changed, spilled);
        assert_eq!(ids(&p), if filled { vec![2] } else { vec![2, 3] });
        assert_eq!(p.m.local().unwrap().actor().state.gameplay_revision(), 2);
        assert_eq!(p.m.ground(), viewer.m.ground());
        for &id in &spilled {
            let item = &p.m.ground()[&id];
            assert_eq!(item.appeared, 2);
            let (offset, _) = native_engine::ground::scatter(id, 2, 0., true);
            assert!(
                (item.anchor[0] - offset.x).abs() < 1e-6
                    && (item.anchor[2] - offset.z).abs() < 1e-6
            );
        }
        let mut restored = history::restore(&room, &source);
        let mut again = Peer::join(&mut restored, &source, 0);
        again.sync(&mut restored);
        assert_eq!(ids(&again), ids(&p));
        assert_eq!(again.m.ground().len(), spilled.len());
        let first = again.m.ground()[&1].anchor;
        assert_eq!(first, [-0.375, 0., -0.25]);
        assert_eq!(again.m.ground()[&5].anchor, first);
        for (confirm, game) in [(&mut p, &mut room), (&mut again, &mut restored)] {
            let mut view = PanelFeed::default();
            let attempts = if filled {
                vec![(3, 3), (1, 5), (1, 1)]
            } else {
                vec![(1, 5), (5, 5), (1, 1)]
            };
            for (step, (aim, closest)) in attempts.into_iter().enumerate() {
                let image = confirm.m.snapshot().unwrap();
                let player = &image.local().player;
                let [x, y, z] = player.position;
                let eye = [x, y + player.eye_height(), z];
                view.present(&image, None, |_, _| {
                    panic!("closed inventory queried visibility")
                })
                .unwrap();
                let [tx, ty, tz] = view.bodies().get(aim).unwrap().visual.to_array();
                let (dx, dy, dz) = (tx - x, ty - eye[1], tz - z);
                let [yaw, pitch] =
                    TurnInput::wire_angles(dx.atan2(-dz), dy.atan2(dx.hypot(dz))).unwrap();
                let direction = TurnInput::looking(
                    (f32::from(yaw) / 100.).to_radians(),
                    (f32::from(pitch) / 100.).to_radians(),
                )
                .direction;
                let ray =
                    native_engine::ground::InteractionRay::from_player(player, direction, false);
                let hit = ray.item(view.bodies().candidates(ray.eye), None, |_, _| true);
                eprintln!(
                    "bag filled={filled} step={step} on={aim} hit={hit:?} angles={yaw},{pitch}"
                );
                assert_eq!(hit, Some(closest));
                let requested = if !filled && step == 0 { 1 } else { closest };
                confirm.play(
                    game,
                    Command {
                        yaw,
                        pitch,
                        ..request(confirm, requested, PickupTarget::Aim)
                    },
                );
                game.step(&sim).unwrap();
                let update = confirm.sync(game);
                let ok = requested == closest;
                assert_eq!(
                    confirm.m.local().unwrap().ack,
                    Some((3 + step as u64, requested, ok))
                );
                assert_eq!(update.removed, if ok { vec![requested] } else { vec![] });
                if !ok {
                    assert_eq!(
                        confirm.m.local().unwrap().actor().state.gameplay_revision(),
                        2
                    );
                }
            }
            assert!(confirm.m.ground().is_empty());
        }
        assert!(frozen(&room) == frozen(&restored));
        restored.finish().unwrap();
        room.finish().unwrap();
    }
}
