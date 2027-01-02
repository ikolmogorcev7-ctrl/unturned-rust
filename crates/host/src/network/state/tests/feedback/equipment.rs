use super::*;

fn loadout(occupied: bool) -> Vec<u8> {
    let mut scene: Value = serde_json::from_slice(&two_items()).unwrap();
    scene["spawns"] = json!([]);
    for (i, slot) in ["primary", "secondary"].into_iter().enumerate() {
        let rule = &mut scene["catalog"][i];
        rule["definition"]["slot"] = json!(slot);
        rule["usable"] = json!(true);
        rule["equip_ticks"] = json!(28);
    }
    scene["items"] = json!([
        {"id":1,"kind":13,"place":{"page":0,"cell":[0,0]}},
        {"id":2,"kind":45,"place":{"page":2,"cell":[2,0]}}
    ]);
    if occupied {
        scene["items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":3,"kind":45,"place":{"page":1,"cell":[0,0]}}));
    }
    serde_json::to_vec(&scene).unwrap()
}

#[test]
fn closing_the_inventory_after_placement_does_not_imply_a_finished_draw() {
    use native_engine::inventory::{
        Action, Place,
        actor::{Control, Edit},
    };
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        // Empty-slot drag, early screen without an equip request,
        // occupied-slot swap, and automatic placement in either slot.
        for (occupied, automatic, store_only) in [
            (false, false, false),
            (false, false, true),
            (true, false, false),
            (false, true, false),
            (true, true, false),
        ] {
            for at in [29, 30] {
                let profile = loadout(occupied);
                let mut r = room(&profile, 90);
                let mut peer = Peer::join(&mut r, &profile, seat);
                let mut feed = PanelFeed::default();
                peer.sync(&mut r);
                show(&mut feed, &peer);
                let inv = &peer.m.local().unwrap().actor().state;
                let rev = inv.gameplay_revision();
                let first = inv.weapon(0).unwrap().id;
                let spare = inv
                    .items()
                    .iter()
                    .find(|it| it.place.is_some_and(|p| p.page == 2))
                    .unwrap()
                    .id;
                let action = if automatic {
                    Command {
                        control: Some((rev, Control::Activate(spare))),
                        ..neutral()
                    }
                } else {
                    let action = match inv.weapon(1) {
                        None => Action::Move(
                            spare,
                            Place {
                                page: 1,
                                cell: [0, 0],
                                turn: 0,
                            },
                        ),
                        Some(other) => Action::Swap {
                            moving: spare,
                            other: other.id,
                            turn: 0,
                        },
                    };
                    Command {
                        inventory: Some(Edit {
                            revision: rev,
                            action,
                        }),
                        store_only,
                        ..neutral()
                    }
                };
                for tick in 1..=at {
                    if tick == 1 {
                        peer.play(
                            &mut r,
                            Command {
                                control: Some((rev, Control::Draw(first))),
                                ..neutral()
                            },
                        );
                    } else if tick == at {
                        peer.play(&mut r, action);
                    }
                    r.step(&sim).unwrap();
                }
                let parts = peer.parts(&mut r);
                if validation::accepts_copy(&mut peer, &parts, |v| {
                    let changed = &mut v["effects"]["entries"][1]["effect"]["changed"];
                    assert_eq!(changed["id"], json!(spare));
                    changed["id"] = json!(999);
                }) {
                    accepted.push((seat, occupied, automatic, store_only, at));
                    continue;
                }
                assert_eq!(show(&mut feed, &peer).notices().len(), 0);
                peer.sync(&mut r);
                let view = show(&mut feed, &peer);
                assert_eq!(view.actor.state.gameplay_revision(), rev + 1);
                assert_eq!(view.actor.state.weapon(1).unwrap().id, spare);
                assert_eq!(
                    view.actor.selected(),
                    Some(if at == 30 && !store_only {
                        spare
                    } else {
                        first
                    })
                );
                assert_eq!(
                    view.notices().copied().collect::<Vec<_>>(),
                    [
                        Notice {
                            tick: 1,
                            effect: Effect::Draw(first)
                        },
                        Notice {
                            tick: at,
                            effect: Effect::Changed {
                                id: spare,
                                wear: None,
                                draw_requested: true
                            }
                        }
                    ],
                    "{seat} {occupied} {automatic} {store_only} {at}"
                );
                assert_eq!(show(&mut feed, &peer).notices().len(), 0);
            }
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn a_failed_holster_does_not_close_a_screen_waiting_for_a_later_action() {
    use native_engine::inventory::actor::Control;
    let sim = Simulator::new(1).unwrap();
    let source = loadout(false);
    for seat in 0..2 {
        for cancel in [false, true] {
            let mut r = room(&source, 90);
            let mut peer = Peer::join(&mut r, &source, seat);
            let mut feed = PanelFeed::default();
            peer.sync(&mut r);
            show(&mut feed, &peer);
            let inv = &peer.m.local().unwrap().actor().state;
            let rev = inv.gameplay_revision();
            let id = inv.weapon(0).unwrap().id;
            let end = if cancel { 3 } else { 30 };
            for tick in 1..=end {
                let action = if tick == 1 {
                    Some(Control::Draw(id))
                } else if tick == 2 || tick == 30 {
                    Some(Control::Holster(id))
                } else if tick == 3 && cancel {
                    Some(Control::CancelDraw(id))
                } else {
                    None
                };
                if let Some(cmd) = action {
                    peer.play(
                        &mut r,
                        Command {
                            control: Some((rev, cmd)),
                            ..neutral()
                        },
                    );
                }
                r.step(&sim).unwrap();
            }
            peer.sync(&mut r);
            let picture = show(&mut feed, &peer);
            assert_eq!(picture.actor.selected(), None);
            assert_eq!(
                picture.notices().copied().collect::<Vec<_>>(),
                [
                    Notice {
                        tick: 1,
                        effect: Effect::Draw(id)
                    },
                    Notice {
                        tick: end,
                        effect: Effect::Stowed(id)
                    }
                ]
            );
            assert_eq!(show(&mut feed, &peer).notices().len(), 0);
        }
    }
}

#[test]
fn a_bound_key_cannot_be_substituted_by_an_edit_without_an_inventory_change() {
    use native_engine::inventory::{
        Action,
        actor::{Control, Edit},
    };
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for (seat, valid_id) in [(0, false), (0, true), (1, false), (1, true)] {
        let source = loadout(false);
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut feed = PanelFeed::default();
        p.sync(&mut r);
        show(&mut feed, &p);
        let inv = &p.m.local().unwrap().actor().state;
        let rev = inv.gameplay_revision();
        let spare = inv
            .items()
            .iter()
            .find(|it| it.place.is_some_and(|p| p.page == 2))
            .copied()
            .unwrap();
        for action in [
            Action::Move(spare.id, spare.place.unwrap()),
            Action::Transfer(spare.id, 2),
        ] {
            p.play(
                &mut r,
                Command {
                    inventory: Some(Edit {
                        revision: rev,
                        action,
                    }),
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
        }
        for item in [Some(999), None] {
            p.play(
                &mut r,
                Command {
                    control: Some((rev, Control::Bind { index: 0, item })),
                    ..neutral()
                },
            );
            r.step(&sim).unwrap();
        }
        let parts = p.parts(&mut r);
        let id = if valid_id { spare.id } else { 999 };
        {
            if crate::network::state::tests::validation::accepts_copy(&mut p, &parts, |v| {
                let event = v
                    .pointer_mut("/effects/entries")
                    .unwrap()
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|v| v["tick"] == 3)
                    .unwrap();
                assert_eq!(event["effect"]["binding"]["error"], json!("UnknownItem"));
                event["effect"] = json!({"changed":{"id":id,"wear":null,"draw_requested":false}});
            }) {
                accepted.push((seat, id));
                continue;
            }
        }
        p.sync(&mut r);
        let shown = show(&mut feed, &p);
        assert_eq!(shown.actor.state.gameplay_revision(), rev);
        assert_eq!(
            shown
                .notices()
                .take(2)
                .map(|n| n.effect)
                .collect::<Vec<_>>(),
            [Effect::Unchanged(spare.id); 2]
        );
        assert_eq!(
            shown
                .notices()
                .filter(|n| matches!(n.effect, Effect::Binding { .. }))
                .count(),
            2
        );
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn a_hand_result_requires_the_right_action_on_an_available_item() {
    use native_engine::inventory::actor::Control;
    let sim = Simulator::new(1).unwrap();
    let source = loadout(false);
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for cancel in [false, true] {
            for gap in [false, true] {
                for change in 0..if gap { 2 } else { 3 } {
                    let mut r = room(&source, 60);
                    let mut p = Peer::join(&mut r, &source, seat);
                    let mut feed = PanelFeed::default();
                    p.sync(&mut r);
                    let inv = &p.m.local().unwrap().actor().state;
                    let id = inv.weapon(0).unwrap().id;
                    let stored = inv
                        .items()
                        .iter()
                        .find(|i| i.place.is_some_and(|p| p.page == 2))
                        .unwrap()
                        .id;
                    let rev = inv.gameplay_revision();
                    let cmd = |c| Command {
                        control: Some((rev, c)),
                        ..neutral()
                    };
                    if cancel {
                        p.play(&mut r, cmd(Control::Draw(id)));
                        r.step(&sim).unwrap();
                        p.sync(&mut r);
                    }
                    show(&mut feed, &p);
                    if gap {
                        r.step(&sim).unwrap();
                    }
                    let (key, other, action) = if cancel {
                        ("stowed", "draw", Control::CancelDraw(id))
                    } else {
                        ("draw", "stowed", Control::Draw(id))
                    };
                    p.play(&mut r, cmd(action));
                    r.step(&sim).unwrap();
                    let parts = p.parts(&mut r);
                    if validation::accepts_copy(&mut p, &parts, |v| {
                        let effect = &mut v["effects"]["entries"][0]["effect"];
                        assert_eq!(*effect, json!({(key):id}));
                        *effect = match change {
                            0 => json!({(key):999}),
                            1 => json!({(key):stored}),
                            _ => json!({(other):id}),
                        };
                    }) {
                        accepted.push((seat, key, gap, change));
                        continue;
                    }
                    assert_eq!(show(&mut feed, &p).notices().len(), 0);
                    p.sync(&mut r);
                    let delivered = show(&mut feed, &p);
                    assert_eq!(
                        delivered.notices().map(|n| n.effect).collect::<Vec<_>>(),
                        [if cancel {
                            Effect::Stowed(id)
                        } else {
                            Effect::Draw(id)
                        }]
                    );
                }
            }
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn swapping_out_a_weapon_reports_the_moving_id_even_when_the_other_one_is_drawn() {
    use native_engine::inventory::{Action, actor::Edit};
    let sim = Simulator::new(1).unwrap();
    let source = loadout(true);
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut p = Peer::join(&mut r, &source, seat);
        let mut feed = PanelFeed::default();
        p.sync(&mut r);
        let old = show(&mut feed, &p);
        let state = &old.actor.state;
        let moving = state.weapon(1).unwrap().id;
        let other = state
            .items()
            .iter()
            .find(|i| i.place.is_some_and(|p| p.page == 2))
            .unwrap()
            .id;
        p.play(
            &mut r,
            Command {
                inventory: Some(Edit {
                    revision: state.gameplay_revision(),
                    action: Action::Swap {
                        moving,
                        other,
                        turn: 0,
                    },
                }),
                ..neutral()
            },
        );
        r.step(&sim).unwrap();
        p.sync(&mut r);
        let new = show(&mut feed, &p);
        assert_eq!(new.actor.selected(), Some(other));
        assert_eq!(new.actor.state.item(moving).unwrap().place.unwrap().page, 2);
        assert_eq!(
            new.notices().copied().collect::<Vec<_>>(),
            [Notice {
                tick: 1,
                effect: Effect::Changed {
                    id: moving,
                    wear: None,
                    draw_requested: true
                }
            }]
        );
    }
}
