use super::*;
use native_engine::{
    ground::{GroundAction, GroundRequest},
    simulation::MissingInput,
};

fn focused(room: &Room, seat: usize) -> Command {
    Command {
        yaw: 8700,
        pitch: -1450,
        stance: PlayerStance::Crouch,
        third_person: true,
        shoulder: Some(Shoulder::Left),
        ..input(room, seat)
    }
}
fn click(mut c: Command) -> Command {
    let edges = c.presses.as_mut().unwrap();
    edges.primary = true;
    edges.primary_released = true;
    c
}
fn prepare(sim: &Simulator, through: u64) -> (Room, [Connection; 2]) {
    timed(sim, through, 300)
}
fn timed(sim: &Simulator, through: u64, timeout: u64) -> (Room, [Connection; 2]) {
    let mut room = start(timeout);
    let peers = ids().map(|id| join(&mut room, id));
    for tick in 1..=through {
        for (i, c) in peers.iter().enumerate() {
            let mut cmd = focused(&room, i);
            if tick == 1 {
                cmd.slot = Some(3);
            }
            if tick == 30 {
                cmd = click(cmd);
            }
            assert_eq!(push(&mut room, c, tick, cmd), Receipt::Accepted);
        }
        room.step(sim).unwrap();
    }
    (room, peers)
}

fn restore(room: &Room) -> Room {
    let dir = tempfile::tempdir().unwrap();
    let b = Binding::new(&rules()).unwrap();
    let path = dir.path().join("group.json");
    let mut w = Writer::default();
    room.active().submit(&b, &mut w, path.clone()).unwrap();
    w.finish().unwrap();
    let loaded = b.open_in(&path, None).unwrap();
    assert_eq!(
        serde_json::to_vec(&loaded.game().freeze().unwrap()).unwrap(),
        frozen(room)
    );
    Room::new(loaded, NonZeroU64::new(300).unwrap()).unwrap()
}
fn drop_command(room: &Room, seat: usize) -> Command {
    let snapshot = room.active().game().snapshot(seat).unwrap();
    Command {
        ground: Some(GroundRequest {
            revision: snapshot.revision,
            id: snapshot.held.unwrap(),
            action: GroundAction::Drop,
        }),
        ..focused(room, seat)
    }
}
fn state(room: &Room, seat: usize) -> serde_json::Value {
    serde_json::to_value(room.active().game().snapshot(seat).unwrap()).unwrap()
}

#[test]
fn replacing_a_connection_discards_only_its_inputs_before_the_very_next_command() {
    let sim = Simulator::new(1).unwrap();
    for change in 0..2 {
        for fresh in [true, false] {
            for restart in [true, false] {
                let (mut room, mut peers) = prepare(&sim, 30);
                let before = frozen(&room);
                let other = 1 - change;
                let id = ids()[change];
                let prior = peers[change].link().unwrap();
                let old = drop_command(&room, change);
                let sent = peers[change].play(34, old).unwrap();
                assert_eq!(push(&mut room, &peers[change], 34, old), Receipt::Accepted);
                if restart {
                    room = restore(&room);
                    peers[other] = join(&mut room, ids()[other]);
                    assert_ne!(prior.boot, peers[other].link().unwrap().boot);
                }
                let walking = Command {
                    axes: [1000, 0],
                    ..focused(&room, other)
                };
                assert_eq!(
                    push(&mut room, &peers[other], 34, walking),
                    Receipt::Accepted
                );
                let neighbor = state(&room, other);
                let old_pose = room
                    .active()
                    .game()
                    .missing_input(change, MissingInput::Gap)
                    .unwrap();
                let bye = peers[change].leave().unwrap();
                assert_eq!(
                    peers[change].receive(transfer(&mut room, id, bye)),
                    Change::Closed
                );
                let mut next = join(&mut room, id);
                assert_ne!(next.link(), Some(prior));
                let pose = room
                    .active()
                    .game()
                    .missing_input(change, MissingInput::Gap)
                    .unwrap();
                assert_eq!(
                    (pose.yaw, pose.pitch, pose.stance, pose.shoulder),
                    (8700, -1450, PlayerStance::Crouch, Some(Shoulder::Left))
                );
                assert_eq!(old_pose, pose);
                assert_eq!(room.active().game().tick(), 30);
                assert_eq!(state(&room, other), neighbor);
                assert_ne!(before, frozen(&room));
                let first = focused(&room, change);
                assert_eq!(
                    push(
                        &mut room,
                        &next,
                        31,
                        if fresh { click(first) } else { first }
                    ),
                    Receipt::Accepted
                );
                for late in [sent, bye, Request::Confirm { link: prior }] {
                    assert_eq!(next.receive(transfer(&mut room, id, late)), Change::Ignored);
                }
                assert_eq!(push(&mut room, &next, 34, first), Receipt::Accepted);
                assert_eq!(
                    push(&mut room, &peers[other], 34, neutral()),
                    Receipt::Conflict
                );
                let origin = room.active().game().snapshot(other).unwrap().position;
                for t in 31..=34 {
                    room.step(&sim).unwrap();
                    assert_eq!(room.active().game().tick(), t);
                }
                let changed = room.active().game().snapshot(change).unwrap();
                assert_eq!(changed.held, Some(2 + change as u32));
                assert_eq!(changed.using, fresh.then_some(2 + change as u32));
                assert!(
                    changed.ground.is_none(),
                    "no bodies or delayed ground action"
                );
                let neighbor = room.active().game().snapshot(other).unwrap();
                assert_eq!(neighbor.using, (!restart).then_some(2 + other as u32));
                assert_ne!(neighbor.position, origin);
            }
        }
    }
}

#[test]
fn replacing_the_sender_after_a_drink_started_does_not_consume_a_second_time() {
    let sim = Simulator::new(1).unwrap();
    let (mut original, mut peers) = prepare(&sim, 34);
    let mut recovered = restore(&original);
    let mut reconnect = ids().map(|id| join(&mut recovered, id));
    for (i, seat) in peers.iter_mut().enumerate() {
        let id = ids()[i];
        let before = state(&original, i);
        assert!(before["using"].is_number());
        transfer(&mut original, id, seat.leave().unwrap());
        *seat = join(&mut original, id);
        assert_eq!(before, state(&original, i));
    }
    for tick in 35..=180 {
        for i in 0..2 {
            for (room, peer) in [(&mut original, &peers[i]), (&mut recovered, &reconnect[i])] {
                let c = focused(room, i);
                let c = if tick == 35 { click(c) } else { c };
                assert_eq!(push(room, peer, tick, c), Receipt::Accepted);
            }
        }
        original.step(&sim).unwrap();
        recovered.step(&sim).unwrap();
        assert_eq!(frozen(&original), frozen(&recovered));
        for i in 0..2 {
            let shot = original.active().game().snapshot(i).unwrap();
            assert_eq!(shot.using, (tick < 173).then_some(2 + i as u32));
            assert_eq!(shot.revision, 1);
        }
    }
    for (i, c) in reconnect.iter_mut().enumerate() {
        transfer(&mut recovered, ids()[i], c.leave().unwrap());
    }
}

#[test]
fn a_single_missing_message_keeps_a_real_click_and_the_future_command() {
    let sim = Simulator::new(1).unwrap();
    let (mut room, peers) = prepare(&sim, 30);
    let walking = Command {
        axes: [1000, 0],
        ..focused(&room, 0)
    };
    assert_eq!(push(&mut room, &peers[0], 34, walking), Receipt::Accepted);
    let origin = room.active().game().snapshot(0).unwrap().position;
    for _ in 31..=34 {
        room.step(&sim).unwrap();
    }
    let shot = room.active().game().snapshot(0).unwrap();
    assert_ne!(origin, shot.position);
    assert_eq!(shot.using, Some(2));
    assert_eq!(shot.stance, PlayerStance::Crouch);
}

#[test]
fn the_timeout_tick_is_playable_and_only_a_new_command_renews_it() {
    let sim = Simulator::new(1).unwrap();
    for timeout in [4, 5, 6] {
        let (mut room, peers) = timed(&sim, 30, timeout);
        assert!(ids().iter().all(|&id| room.link(id).is_some()));
        // Both presses arrived at host tick 29 for turn 30. Only the
        // neighbor sends an additional command just before the deadline.
        for t in 31..=36 {
            if t == 29 + timeout || t == 34 {
                let c = focused(&room, 1);
                assert_eq!(push(&mut room, &peers[1], t, c), Receipt::Accepted);
            }
            room.step(&sim).unwrap();
            assert_eq!(room.link(ids()[0]).is_some(), t < 29 + timeout);
            assert_eq!(room.link(ids()[1]), peers[1].link());
            for i in 0..2 {
                let started = t >= 34 && (i == 1 || timeout >= 5);
                assert_eq!(
                    room.active().game().snapshot(i).unwrap().using,
                    started.then_some(2 + i as u32),
                    "{timeout}/{t}/{i}"
                );
            }
        }
        let old = peers[0].link().unwrap();
        let play = peers[0].play(37, neutral()).unwrap();
        assert_eq!(
            transfer(&mut room, ids()[0], play),
            Reply::Closed { link: old }
        );
    }
}

#[test]
fn the_first_command_after_open_cannot_stand_a_live_player_up_by_repeating_respawn() {
    let sim = Simulator::new(1).unwrap();
    let b = Binding::new(&rules()).unwrap();
    let mut group = b.start_in(&ids(), 2, None).unwrap();
    // A real v5 written by the diagnostic level-only driver has no views.
    let crouch = Command {
        stance: PlayerStance::Crouch,
        ..Command::default()
    };
    for tick in 1..=60 {
        group.step(&sim, tick, &[crouch; 2]).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.json");
    let mut writer = Writer::default();
    group.submit(&b, &mut writer, path.clone()).unwrap();
    writer.finish().unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(saved["session"]["state"].get("views").is_none());
    let open = || {
        Room::new(
            b.open_in(&path, None).unwrap(),
            NonZeroU64::new(20).unwrap(),
        )
        .unwrap()
    };
    let (mut reference, mut resumed) = (open(), open());
    let peers = ids().map(|id| join(&mut resumed, id));
    for (i, id) in ids().into_iter().enumerate() {
        join(&mut reference, id);
        assert_eq!(
            resumed.active().game().snapshot(i).unwrap().stance,
            PlayerStance::Crouch
        );
        let again = Command {
            respawn: true,
            ..Command::default()
        };
        assert_eq!(push(&mut resumed, &peers[i], 61, again), Receipt::Accepted);
    }
    for tick in 61..=64 {
        resumed.step(&sim).unwrap();
        reference.step(&sim).unwrap();
        for i in 0..2 {
            assert_eq!(
                resumed.active().game().snapshot(i).unwrap().stance,
                PlayerStance::Crouch,
                "{tick}/{i}"
            );
        }
        assert!(frozen(&resumed) == frozen(&reference), "tick {tick}");
    }
}
