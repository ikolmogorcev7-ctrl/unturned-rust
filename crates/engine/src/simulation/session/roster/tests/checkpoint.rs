use super::*;
use crate::inventory::actor::Control;
use serde_json::Value;

fn ids(count: usize) -> Vec<PlayerId> {
    (0..count)
        .map(|i| PlayerId::new(500 - i as u64 * 3).unwrap())
        .collect()
}
fn identified(s: &Scenario, count: usize) -> Roster {
    let mut world = World::demo(7, 0);
    world.obstacles.clear();
    Roster::identified(world, s, &ids(count)).unwrap()
}
fn bytes(r: &Roster) -> Vec<u8> {
    serde_json::to_vec(&r.freeze().unwrap()).unwrap()
}
fn resume(r: &Roster, s: &Scenario) -> Roster {
    let original = bytes(r);
    let restored = serde_json::from_slice::<RosterSave>(&original)
        .unwrap()
        .restore(s)
        .unwrap();
    assert_eq!(r.player_ids(), restored.player_ids());
    assert_eq!(original, bytes(&restored));
    restored
}
fn scenario(mut p: Value) -> Scenario {
    for d in p["catalog"].as_array_mut().unwrap() {
        d["ground"] =
            json!({"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]});
    }
    Scenario::load_detailed(&serde_json::to_vec(&p).unwrap()).unwrap()
}
fn control(r: &Roster, seat: usize, c: Control) -> Command {
    Command {
        control: Some((r.snapshot(seat).unwrap().revision, c)),
        ..Default::default()
    }
}

#[test]
fn the_same_first_player_admits_the_same_96_bodies_after_resume() {
    let mut positions = vec![[0.; 3]; 95];
    positions.extend([[0., 0., 2.], [0., 0., -2.]]);
    let rules = scenario_at(positions);
    let serial = Simulator::new(1).unwrap();
    let parallel = Simulator::new(4).unwrap();
    for count in [2, MAX_PLAYERS] {
        let mut r = identified(&rules, count);
        let mut restored = resume(&r, &rules);
        let mut commands = vec![Command::default(); count];
        commands[0].axes = [0, 1000];
        commands[count - 1].axes = [0, -1000];
        let height = |r: &Roster, id| r.game.loose.bodies.get(id).unwrap().base.y;
        let old = [97, 98].map(|id| height(&r, id));
        for tick in 1..=4 {
            r.step(&serial, tick, &commands).unwrap();
            restored.step(&parallel, tick, &commands).unwrap();
            if tick == 1 {
                assert!(r.snapshot(0).unwrap().position[2] < 0.);
                assert_eq!(height(&r, 97), old[0]);
                assert!(height(&r, 98) < old[1]);
                assert_eq!(restored.game.loose.bodies.waiting(), 1);
                restored = resume(&restored, &rules);
            } else {
                assert!(height(&r, 97) < old[0]);
                assert_eq!(restored.game.loose.bodies.waiting(), 0);
            }
            assert_eq!(bytes(&r), bytes(&restored));
        }
    }
}

#[test]
fn a_blocked_last_respawn_does_not_commit_earlier_seats() {
    let rules = physical_scenario(0);
    let mut r = identified(&rules, MAX_PLAYERS);
    let sim = Simulator::new(1).unwrap();
    let mut cmds = [Command::default(); MAX_PLAYERS];
    r.others.last_mut().unwrap().life.damage(100, false);
    r.step(&sim, 1, &cmds).unwrap();
    r.game.world.obstacles = vec![crate::Aabb {
        min: [-1., -1., -1.],
        max: [1., 3., 1.],
    }]
    .into_iter()
    .collect();
    cmds[0].axes = [0, 1000];
    cmds[0].ground = Some(GroundRequest {
        id: 1,
        action: GroundAction::Drop,
        revision: r.snapshot(0).unwrap().revision,
    });
    cmds[MAX_PLAYERS - 1].respawn = true;
    let before = bytes(&r);
    assert_eq!(r.step(&sim, 2, &cmds), Err(Reject::InvalidData));
    assert_eq!(before, bytes(&r));
    r.game.world.obstacles.clear();
    r.step(&sim, 2, &cmds).unwrap();
    assert!(r.game.actor.state.ground_item(1).is_some());
    assert!(r.others.last().unwrap().life.alive());
    resume(&r, &rules);
}

// A consistent cursor in every seat and a real source of new IDs are
// insufficient. The saved items still have to account for the allocation.
fn reject_unearned_number(r: &Roster, rules: &Scenario, next: ItemId) {
    assert_eq!(r.game.actor.state.pending_id() + 1, next);
    assert!(rules.group_issued(r.others.len(), next, r.tick()).is_ok());
    let mut image = serde_json::to_value(r.freeze().unwrap()).unwrap();
    image["game"]["kit"]["next_id"] = json!(next);
    for seat in image["guests"].as_array_mut().unwrap() {
        seat["kit"]["next_id"] = json!(next);
    }
    let edited = serde_json::from_value::<RosterSave>(image).unwrap();
    assert!(matches!(edited.restore(rules), Err(Reject::InvalidData)));
    resume(r, rules);
}

#[test]
fn guest_crafting_continues_one_allocator_after_every_handoff() {
    let rules = scenario(
        json!({"schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":10,"size":[1,1]},"usable":false},
                   {"definition":{"id":11,"size":[1,1]},"usable":true,"equip_ticks":18}],
        "items":[{"id":1,"kind":10,"place":{"page":2,"cell":[0,0]}},
                 {"id":2,"kind":10,"place":{"page":2,"cell":[1,0]}}],
        "shortcuts":[null,null,null,null,null,null,null,null],
        "recipes":[{"product":11,"material":10,"count":2,"operation":"combine"}]}),
    );
    let sim = Simulator::new(1).unwrap();
    let mut idle = identified(&rules, 3);
    idle.step(&sim, 1, &[Command::default(); 3]).unwrap();
    reject_unearned_number(&idle, &rules, 8);

    let mut r = identified(&rules, 3);
    let mut again = resume(&r, &rules);
    for (tick, seat) in [(1, 2), (2, 0), (3, 1)] {
        let mut cmds = [Command::default(); 3];
        cmds[seat] = control(
            &r,
            seat,
            Control::Craft {
                product: 11,
                all: false,
            },
        );
        r.step(&sim, tick, &cmds).unwrap();
        again.step(&sim, tick, &cmds).unwrap();
        assert_eq!(bytes(&r), bytes(&again));
        let next = 7 + tick as ItemId;
        assert_eq!(r.game.actor.state.pending_id(), next);
        // Each guest sees the cursor up to its own turn. Only seats
        // earlier than the current crafter can still be one ID behind.
        for (i, g) in r.others.iter().enumerate() {
            assert_eq!(
                g.actor.state.pending_id(),
                next - ItemId::from(i + 1 < seat),
                "tick {tick}, guest {}",
                i + 1
            );
        }
        let actor = if seat == 0 {
            &r.game.actor
        } else {
            &r.others[seat - 1].actor
        };
        assert_eq!(actor.state.item(next - 1).unwrap().kind, 11);
        again = resume(&again, &rules);
        assert!(
            again
                .others
                .iter()
                .all(|g| g.actor.state.pending_id() == next)
        );
    }
    assert_eq!(r.game.actor.state.pending_id(), 10);
}

#[test]
fn simultaneous_container_returns_overflow_only_once_across_a_checkpoint() {
    let rules = scenario(
        json!({"schema":1,"hands":{"page":2,"size":[2,2]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":1931,"size":[2,2]},"usable":true,"equip_ticks":52,
        "action":{"consume":{"ticks":668,"effect":{"food":55,"water":55,"warmth":75},"reward":{"item":1930}}}},
        {"definition":{"id":1930,"size":[2,1]},"usable":false}],
        "items":[{"id":1,"kind":1931,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[1,null,null,null,null,null,null,null]}),
    );
    let sim = Simulator::new(2).unwrap();
    let mut r = identified(&rules, 2);
    let mut again = resume(&r, &rules);
    let mut returned = None;
    for tick in 1..=930 {
        let cmd = Command {
            slot: (tick == 1).then_some(2),
            primary: tick == 60,
            ..Default::default()
        };
        r.step(&sim, tick, &[cmd; 2]).unwrap();
        again.step(&sim, tick, &[cmd; 2]).unwrap();
        if tick == 80 {
            assert!(r.game.actor.using.is_some() && r.others[0].actor.using.is_some());
            reject_unearned_number(&r, &rules, 4);
            again = resume(&again, &rules);
        }
        let count = r.game.loose.bodies.len();
        if count != 0 && returned.is_none() {
            returned = Some(tick);
            again = resume(&again, &rules);
        }
        if returned.is_some() {
            assert_eq!(count, 2);
            assert!(
                r.game.actor.state.items().is_empty() && r.others[0].actor.state.items().is_empty()
            );
            for id in [3, 4] {
                assert_eq!(r.game.actor.state.ground_item(id).unwrap().kind, 1930);
                assert!(r.game.loose.bodies.get(id).is_some());
            }
            assert_eq!(r.game.actor.state.pending_id(), 5);
        }
        assert_eq!(bytes(&r), bytes(&again), "tick {tick}");
    }
    assert!(returned.unwrap() > 700);
    assert_eq!(r.game.loose.bodies.awake(), 0);
    resume(&r, &rules);
}

#[test]
fn a_death_after_transfer_preserves_each_player_and_one_copy_of_the_item() {
    let sim = Simulator::new(1).unwrap();
    let rules = physical_scenario(0);
    let at = |r: &Roster, seat: usize, action| Command {
        ground: Some(GroundRequest {
            id: 1,
            action,
            revision: r.snapshot(seat).unwrap().revision,
        }),
        ..Default::default()
    };
    for dead in [0, 1] {
        let mut r = identified(&rules, 2);
        for tick in 1..=91 {
            let mut c = [Command::default(); 2];
            if tick == 1 {
                c[0] = at(&r, 0, GroundAction::Drop);
            }
            if tick == 91 {
                c[1] = at(&r, 1, GroundAction::Nearby);
            }
            r.step(&sim, tick, &c).unwrap();
        }
        let carried = |r: &Roster| {
            assert!(r.game.actor.state.item(1).is_none());
            assert!(r.game.actor.state.ground_item(1).is_none());
            assert!(r.game.loose.bodies.is_empty());
            assert_eq!(r.others[0].actor.state.item(1).unwrap().kind, 13);
            assert_eq!(r.others[0].actor.state.item(2).unwrap().kind, 13);
            assert_eq!(r.others[0].actor.state.items().len(), 2);
        };
        carried(&r);
        let victim = if dead == 0 {
            &mut r.game.life
        } else {
            &mut r.others[0].life
        };
        victim.damage(100, false);
        r.step(&sim, 92, &[Command::default(); 2]).unwrap();
        let mut loaded = resume(&r, &rules);
        for tick in 93..=188 {
            let mut c = [Command::default(); 2];
            if tick == 94 {
                c[dead].respawn = true;
            }
            if tick == 97 {
                c[1] = at(&r, 1, GroundAction::Drop);
            }
            if tick == 188 {
                c[0] = at(&r, 0, GroundAction::Nearby);
            }
            for a in [&mut r, &mut loaded] {
                a.step(&sim, tick, &c).unwrap();
                if tick < 97 {
                    assert_eq!(a.game.life.alive(), dead != 0 || tick >= 94);
                    assert_eq!(a.others[0].life.alive(), dead != 1 || tick >= 94);
                    carried(a);
                } else if tick < 188 {
                    assert_eq!(a.game.loose.bodies.len(), 1);
                    assert!(a.game.loose.bodies.get(1).is_some());
                    assert!(a.others[0].actor.state.item(1).is_none());
                } else {
                    assert!(a.game.loose.bodies.is_empty());
                    assert!(a.others[0].actor.state.item(1).is_none());
                    assert_eq!(a.game.actor.state.item(1).unwrap().kind, 13);
                    assert_eq!(a.others[0].actor.state.item(2).unwrap().kind, 13);
                }
            }
            assert_eq!(bytes(&r), bytes(&loaded), "dead={dead} tick={tick}");
            if [94, 97, 188].contains(&tick) {
                loaded = resume(&loaded, &rules);
            }
        }
    }
}
