use super::*;
use native_engine::PlayerStance;

fn injury() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[2,1]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"height":0.18,"pivot":[0,0,0]},
            "action":{"consume":{"ticks":12,"effect":{"virus":100,"bleeding":true}}}}],
        "items":[{"id":1,"kind":42,"place":{"page":2,"cell":[0,0]}},
            {"id":2,"kind":42,"place":{"page":2,"cell":[1,0]}}],
        "shortcuts":[1,2,null,null,null,null,null,null]
    }))
    .unwrap()
}

fn press() -> Command {
    Command {
        primary: true,
        ..neutral()
    }
}

#[test]
fn an_enter_key_cannot_clear_a_live_jump_or_queue_movement_while_dead() {
    let respawn = Command {
        respawn: true,
        ..Default::default()
    };
    let forward = Command {
        jump: true,
        axes: [0, 1000],
        ..neutral()
    };
    for (seat, pose) in [(0, PlayerStance::Crouch), (1, PlayerStance::Prone)] {
        let mut p = Play::new(&injury(), seat, 20_000);
        for t in 0..60 {
            match t {
                15 => p.submit(
                    t,
                    Command {
                        slot: Some(2),
                        ..neutral()
                    },
                ),
                32 => p.submit(t, press()),
                33 => p.submit(t, neutral()),
                48..=59 => p.submit(
                    t,
                    Command {
                        stance: pose,
                        yaw: 3200,
                        ..neutral()
                    },
                ),
                _ => {}
            }
            p.step(t);
        }
        let living = p.image();
        let initial_status = p.shared.status.clone();
        assert!(living.local().life.alive());
        assert_eq!(living.local().player.stance(), pose);
        assert_eq!(living.local().view().yaw, 3200);
        let mut idle = Inputs::default();
        let start = p
            .room
            .active()
            .game()
            .connected_input(seat, Some(idle.next(60)))
            .unwrap();
        assert_eq!((start.stance, start.yaw), (pose, 3200));
        assert_eq!(living.local().actor().state.items().len(), 1);
        // Keep the link but skip thousands of intervening states on
        // both sides. The input driver advances on its own local time.
        for _ in 60..4450 {
            p.room.step(&p.sim).unwrap();
        }
        assert_eq!(
            p.room.active().game().snapshot(seat).unwrap().vitals.health,
            0
        );
        for t in 60..90 {
            p.step(t);
        }
        let dead = p.image();
        assert!(!dead.local().life.alive());
        assert_eq!(dead.local().player.stance(), pose);
        assert_eq!(dead.link(), living.link());
        // The last shown picture may lag the newest network image.
        p.shared.submit(&living, forward, 90).unwrap();
        p.shared.submit(&dead, respawn, 90).unwrap();
        p.shared.submit(&dead, forward, 90).unwrap();
        p.shared
            .submit(
                &dead,
                Command {
                    slot: Some(2),
                    ..neutral()
                },
                90,
            )
            .unwrap();
        let mut after_enter = Vec::new();
        for t in 90..110 {
            p.step(t);
            let state = p.room.active().game().snapshot(seat).unwrap();
            if state.vitals.health > 0 {
                after_enter.push((state.tick, state.stance));
            }
        }
        assert!(!after_enter.is_empty());
        assert!(
            after_enter.iter().all(|(_, s)| *s == PlayerStance::Stand),
            "{after_enter:?}"
        );
        let restored = p.image();
        // An unscheduled command belongs to the old life even if no
        // dead image was presented to this particular consumer.
        let mut slow = Shared::new();
        slow.publish(initial_status);
        slow.submit(&living, forward, 90).unwrap();
        let crossing = slow.next(91, 91, restored.local());
        assert_eq!(crossing.axes, [0, 0]);
        assert!(!crossing.jump);
        slow.submit(&living, forward, 91).unwrap();
        slow.publish(p.shared.status.clone());
        slow.submit(&living, forward, 92).unwrap();
        let after = slow.next(92, 92, restored.local());
        assert!(!after.jump);
        assert_eq!(after.axes, [0, 0]);
        assert!(restored.local().life.alive());
        assert_eq!(restored.link(), living.link());
        // A slow window can skip the death entirely while still
        // operating the same connection. Reset its pointer state once.
        for show_death in [true, false] {
            let mut view = crate::network::PanelFeed::default();
            let show = |view: &mut crate::network::PanelFeed, img: &SeatImage| {
                view.present(img, None, |_, _| panic!("closed inventory"))
                    .unwrap()
            };
            assert!(show(&mut view, &living).reset);
            assert!(!show(&mut view, &living).reset);
            if show_death {
                assert!(show(&mut view, &dead).reset);
                assert!(!show(&mut view, &dead).reset);
            }
            assert!(show(&mut view, &restored).reset);
            assert!(!show(&mut view, &restored).reset);
            assert!(view.present(&living, None, |_, _| false).is_err());
            assert_eq!(view.image().unwrap().local().tick, restored.local().tick);
        }
        assert_eq!(restored.local().player.position, [0.; 3]);
        assert_eq!(p.sent.iter().filter(|(_, c)| c.respawn).count(), 1);
        assert!(p.sent.iter().all(|(_, c)| !c.jump && c.axes == [0, 0]));
        assert_eq!(p.sent.iter().filter(|(_, c)| c.slot.is_some()).count(), 1);
        p.shared.submit(&living, press(), 110).unwrap();
        p.shared.submit(&restored, forward, 110).unwrap();
        // Both repeats must be ignored, with neither clearing the
        // preceding valid input for this life.
        p.shared.submit(&dead, respawn, 110).unwrap();
        p.shared.submit(&restored, respawn, 110).unwrap();
        for t in 110..135 {
            p.step(t);
        }
        assert_eq!(p.sent.iter().filter(|(_, c)| c.jump).count(), 1);
        assert_eq!(p.sent.iter().filter(|(_, c)| c.respawn).count(), 1);
        let host = p.room.active().game().snapshot(seat).unwrap();
        assert!(host.position[1] > 0.3 && host.position[2] < -0.5);
        assert_eq!(host.revision, 1);
        assert!(host.using.is_none());
        assert_eq!(
            p.room.active().game().snapshot(1 - seat).unwrap().position,
            [0.; 3]
        );
        p.finish();
    }
}
