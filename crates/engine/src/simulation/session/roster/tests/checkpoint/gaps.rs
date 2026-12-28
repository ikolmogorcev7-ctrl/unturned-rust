use super::*;
use crate::{
    camera::Shoulder,
    simulation::MissingInput::{Disconnected, Gap},
};

fn moving(yaw: i16, stance: PlayerStance) -> Command {
    Command {
        axes: [0, 1000],
        yaw,
        pitch: -800,
        stance,
        third_person: true,
        shoulder: Some(Shoulder::Left),
        lean: Some(Shoulder::Right),
        presses: Some(Presses::default()),
        ..Command::default()
    }
}

#[test]
fn a_gap_preserves_the_actual_stance_and_the_last_view_on_the_first_tick_after_load() {
    let rules = physical_scenario(0);
    let mut group = identified(&rules, 2);
    let sim = Simulator::new(1).unwrap();
    let walk = moving(9000, PlayerStance::Crouch);
    assert!(group.missing_input(2, Gap).is_none());
    group.step(&sim, 1, &[walk; 2]).unwrap();
    assert_eq!(
        group.snapshot(0).unwrap().position,
        group.snapshot(1).unwrap().position
    );
    assert!(group.snapshot(0).unwrap().position[0] > 0.);
    let mut restored = resume(&group, &rules);
    let silent = restored.missing_input(0, Gap).unwrap();
    let stand = Command {
        presses: Some(Presses::default()),
        ..Command::default()
    };
    assert_eq!(
        silent,
        Command {
            axes: [0, 0],
            ..walk
        }
    );
    for r in [&mut group, &mut restored] {
        r.step(&sim, 2, &[silent, stand]).unwrap();
        assert_eq!(r.game.player.stance(), PlayerStance::Crouch);
        assert_eq!(r.game.player.height(), 1.2);
        assert_eq!(r.others[0].player.stance(), PlayerStance::Stand);
        assert_eq!(r.others[0].player.height(), 2.);
        assert_eq!(r.missing_input(0, Gap), Some(silent));
        assert_eq!(r.missing_input(1, Gap), Some(stand));
    }
    assert_eq!(bytes(&group), bytes(&restored));
    let mut after = resume(&group, &rules);
    // Attach a new one-shot drop to each retained heading. The missing
    // tick itself never requests a drop, reselects an item or moves.
    let mut drops = [silent, stand];
    for (i, c) in drops.iter_mut().enumerate() {
        c.ground = Some(GroundRequest {
            id: i as u32 + 1,
            action: GroundAction::Drop,
            revision: after.snapshot(i).unwrap().revision,
        });
    }
    after.step(&sim, 3, &drops).unwrap();
    for seat in 0..2 {
        let feet = Vec3::from_array(after.snapshot(seat).unwrap().position);
        let offset = after.game.loose.bodies.get(seat as u32 + 1).unwrap().anchor - feet;
        assert!(
            if seat == 0 {
                offset.x > 0.3 && offset.z.abs() < 0.2
            } else {
                -offset.z > 0.3 && offset.x.abs() < 0.2
            },
            "{seat} {offset:?}"
        );
        assert_eq!(after.missing_input(seat, Gap), Some([silent, stand][seat]));
    }
    group.step(&sim, 3, &[walk; 2]).unwrap();
    assert_eq!(
        group.snapshot(0).unwrap().stance,
        group.snapshot(1).unwrap().stance
    );
    assert_eq!(group.missing_input(1, Gap), Some(silent));
}

#[test]
fn view_memory_is_per_seat_and_commits_only_after_the_whole_turn() {
    let rules = physical_scenario(0);
    let sim = Simulator::new(1).unwrap();
    let mut r = identified(&rules, MAX_PLAYERS);
    let commands =
        std::array::from_fn::<_, MAX_PLAYERS, _>(|i| moving(500 * i as i16, PlayerStance::Crouch));
    assert!(
        serde_json::to_value(r.freeze().unwrap())
            .unwrap()
            .get("views")
            .is_none()
    );
    r.step(&sim, 1, &commands).unwrap();
    let snapshot = bytes(&r);
    let mut invalid = commands;
    invalid[0].yaw = -9000;
    invalid[MAX_PLAYERS - 1].pitch = 9001;
    assert_eq!(r.step(&sim, 2, &invalid), Err(Reject::InvalidData));
    assert_eq!(snapshot, bytes(&r));
    let mut r = resume(&r, &rules);
    let stopped = std::array::from_fn::<_, MAX_PLAYERS, _>(|i| {
        assert_eq!(
            r.missing_input(i, Gap),
            Some(Command {
                axes: [0, 0],
                ..commands[i]
            })
        );
        let c = r.missing_input(i, Disconnected).unwrap();
        assert_eq!(
            (c.yaw, c.pitch, c.lean, c.shoulder),
            (commands[i].yaw, -800, None, Some(Shoulder::Left))
        );
        assert_eq!(c.gesture, Some(crate::gestures::Command::Cancel));
        assert!(c.presses.unwrap().cancel);
        c
    });
    r.step(&sim, 2, &stopped).unwrap();
    let r = resume(&r, &rules);
    for (i, command) in commands.into_iter().enumerate() {
        let gap = r.missing_input(i, Gap).unwrap();
        assert_eq!(
            gap,
            Command {
                axes: [0, 0],
                lean: None,
                ..command
            }
        );
    }
}

fn clear_look() -> Command {
    Command {
        presses: Some(Presses::default()),
        ..Command::default()
    }
}

#[test]
fn an_oblique_entry_keeps_the_ladder_turn_when_either_seat_goes_quiet() {
    let rules = scenario(json!({
        "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],"spawns":[],
        "geometry":{"spawn":[1.7320508,0.,1.075],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]}
    }));
    let sim = Simulator::new(1).unwrap();
    let mut group = identified(&rules, 2);
    let enter = Command {
        yaw: -6000,
        ladder_target: Some(0),
        ..clear_look()
    };
    group.step(&sim, 1, &[enter; 2]).unwrap();
    for seat in 0..2 {
        let v = group.snapshot(seat).unwrap();
        assert!(v.climbing);
        assert!((v.position[2] - 0.5).abs() < 0.001);
    }
    for reason in [Gap, Disconnected] {
        let mut r = resume(&group, &rules);
        let stopped = std::array::from_fn::<_, 2, _>(|i| r.missing_input(i, reason).unwrap());
        r.step(&sim, 2, &stopped).unwrap();
        for (i, c) in stopped.into_iter().enumerate() {
            assert!(r.snapshot(i).unwrap().climbing, "detached at yaw {}", c.yaw);
            assert_eq!(c.yaw, 0);
        }
        let up = Command {
            axes: [0, 1000],
            ..clear_look()
        };
        r.step(&sim, 3, &[up; 2]).unwrap();
        for i in 0..2 {
            let v = r.snapshot(i).unwrap();
            assert!(v.climbing && v.position[1] > group.snapshot(i).unwrap().position[1]);
        }
    }
}

#[test]
fn a_new_angle_is_needed_after_relaxing_a_posture_or_gesture_limit() {
    use crate::gestures::Command::{Cancel, Select};
    let rules = scenario(json!({
        "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "gestures":[{"id":"stay","hold":{"stance":"stand","level_view":true}}],
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],"spawns":[]
    }));
    let sim = Simulator::new(1).unwrap();
    let mut group = identified(&rules, 2);
    for tick in 1..=180 {
        let level = Command {
            gesture: (tick == 160).then_some(Select(0)),
            ..clear_look()
        };
        let low = Command {
            stance: PlayerStance::Prone,
            ..clear_look()
        };
        group.step(&sim, tick, &[level, low]).unwrap();
    }
    assert_eq!(group.snapshot(0).unwrap().gesture, Some(0));
    assert_eq!(group.snapshot(1).unwrap().stance, PlayerStance::Prone);
    let mut requested = [
        Command {
            pitch: -3100,
            gesture: Some(Cancel),
            ..clear_look()
        },
        Command {
            pitch: -6000,
            ..clear_look()
        },
    ];
    group.step(&sim, 181, &requested).unwrap();
    assert_eq!(group.snapshot(0).unwrap().gesture, None);
    assert_eq!(group.snapshot(1).unwrap().stance, PlayerStance::Stand);
    let mut r = resume(&group, &rules);
    let stopped = std::array::from_fn::<_, 2, _>(|i| r.missing_input(i, Gap).unwrap());
    assert_eq!(stopped.map(|c| c.pitch), [0, -3000]);
    r.step(&sim, 182, &stopped).unwrap();
    requested[0].gesture = None;
    r.step(&sim, 183, &requested).unwrap();
    assert_eq!(
        [0, 1].map(|i| r.missing_input(i, Gap).unwrap().pitch),
        [-3100, -6000]
    );
    r.step(
        &sim,
        184,
        &[Command {
            stance: PlayerStance::Prone,
            pitch: -6000,
            ..clear_look()
        }; 2],
    )
    .unwrap();
    for i in 0..2 {
        let limit = if r.snapshot(i).unwrap().stance == PlayerStance::Prone {
            -3000
        } else {
            -6000
        };
        assert_eq!(r.missing_input(i, Gap).unwrap().pitch, limit);
    }
}

#[test]
fn respawn_has_no_camera_fields_and_keeps_heading_and_shoulder() {
    let rules = physical_scenario(0);
    let mut r = identified(&rules, 2);
    let sim = Simulator::new(1).unwrap();
    let c = Command {
        third_person: true,
        shoulder: Some(Shoulder::Left),
        lean: Some(Shoulder::Right),
        yaw: -8150,
        pitch: -2300,
        ..clear_look()
    };
    r.step(&sim, 1, &[c; 2]).unwrap();
    r.game.life.damage(100, false);
    r.others[0].life.damage(100, false);
    r.step(
        &sim,
        2,
        &[Command {
            respawn: true,
            ..Default::default()
        }; 2],
    )
    .unwrap();
    let r = resume(&r, &rules);
    for i in 0..2 {
        assert_eq!(r.missing_input(i, Gap), Some(Command { lean: None, ..c }));
    }
}

#[test]
fn a_repeated_respawn_of_a_living_player_must_not_aim_at_a_ladder_or_force_standing() {
    // At 0.65 m a zero yaw is close enough for automatic attachment.
    let rules = scenario(json!({
        "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],"spawns":[],
        "geometry":{"spawn":[0.,0.,0.65],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]}
    }));
    let sim = Simulator::new(1).unwrap();
    let side = Command {
        yaw: -9000,
        third_person: true,
        shoulder: Some(Shoulder::Left),
        ..clear_look()
    };
    let enter = Command {
        respawn: true,
        ..Default::default()
    };
    let mut legacy = identified(&rules, 2);
    legacy
        .step(
            &sim,
            1,
            &[Command {
                yaw: -9000,
                ..Default::default()
            }; 2],
        )
        .unwrap();
    legacy.step(&sim, 2, &[enter; 2]).unwrap();
    assert!(legacy.snapshot(0).unwrap().climbing);
    for respawn_first in [false, true] {
        for seat in 0..2 {
            let mut r = identified(&rules, 2);
            let mut cmds = [Command {
                axes: [0, 1000],
                yaw: 9000,
                ..clear_look()
            }; 2];
            cmds[seat] = side;
            r.step(&sim, 1, &cmds).unwrap();
            assert!(!r.snapshot(seat).unwrap().climbing);
            if respawn_first {
                if seat == 0 {
                    r.game.life.damage(100, false);
                } else {
                    r.others[0].life.damage(100, false);
                }
                cmds[seat] = enter;
                r.step(&sim, 2, &cmds).unwrap();
                assert!(!r.snapshot(seat).unwrap().climbing);
                assert_eq!(r.snapshot(seat).unwrap().vitals.health, 100);
            }
            let mut exact = resume(&r, &rules);
            let tick = r.tick() + 1;
            let x = r.snapshot(1 - seat).unwrap().position[0];
            cmds[seat] = enter;
            r.step(&sim, tick, &cmds).unwrap();
            cmds[seat] = exact.missing_input(seat, Gap).unwrap();
            exact.step(&sim, tick, &cmds).unwrap();
            assert!(
                !r.snapshot(seat).unwrap().climbing,
                "respawn_first={respawn_first} seat={seat}"
            );
            assert!(r.snapshot(1 - seat).unwrap().position[0] > x);
            assert_eq!(r.missing_input(seat, Gap), Some(side));
            assert_eq!(bytes(&r), bytes(&exact));
            cmds[seat] = r.missing_input(seat, Gap).unwrap();
            r.step(&sim, tick + 1, &cmds).unwrap();
            assert!(!r.snapshot(seat).unwrap().climbing);
        }
    }
    let mut crouched = identified(&rules, 2);
    let lower = Command {
        stance: PlayerStance::Crouch,
        ..side
    };
    crouched.step(&sim, 1, &[lower; 2]).unwrap();
    assert_eq!(crouched.snapshot(0).unwrap().stance, PlayerStance::Crouch);
    crouched.step(&sim, 2, &[enter; 2]).unwrap();
    assert_eq!(crouched.snapshot(0).unwrap().stance, PlayerStance::Crouch);
}
