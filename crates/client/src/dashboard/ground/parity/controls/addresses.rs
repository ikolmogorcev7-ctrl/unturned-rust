//! PlayerEquipment.cs 1986–2022, 3044–3050 resolves the remembered
//! address on input. PlayerLifeUI.cs 459–474 hides a mismatched kind.
//! PlayerDashboardInventoryUI.cs 1954–1963 clears it on a menu refresh.
use super::*;
use native_engine::inventory::refill::Button;

fn pair(width: u8) -> Panel {
    let kind = |id: u16| {
        json!({
            "definition":{"id":id,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3}}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}
        })
    };
    from_ground_profile(json!({
        "schema":1,"hands":{"page":2,"size":[width,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[kind(22),kind(23)],"spawns":[],
        "items":[{"kind":22,"id":1,"place":{"page":2,"cell":[0,0]}},
                 {"kind":22,"id":2,"place":{"page":2,"cell":[1,0]}}],
        "shortcuts":[1,2,null,null,null,null,null,null]
    }))
    .1
}

#[test]
fn the_previous_cell_can_be_empty_refilled_or_checked_by_tab() {
    let sim = Simulator::new(1).unwrap();
    let sight = DropWorld::default();
    let mut wrong = vec![];
    for open in [None, Some(30), Some(38)] {
        for refill in [None, Some(22), Some(23)] {
            let mut p = pair(2);
            let mut world = empty_world();
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            p.initialize_ground(&player, sight).unwrap();
            let press = if refill.is_some() { 60 } else { 40 };
            for tick in 1..=press + 12 {
                if tick == 1 {
                    assert!(p.select_key(Digit3));
                }
                if tick == 11 {
                    p.button(Button::Primary, true, &life);
                    p.button(Button::Primary, false, &life);
                }
                if tick == 32
                    && let Some(kind) = refill
                {
                    let revision = p.state.revision();
                    let grant = p.actor.inventory.grant(revision, kind, 1).unwrap();
                    assert_eq!((grant.first_id, grant.carried), (3, 1));
                    assert_eq!(p.state.item(3).unwrap().place.unwrap().cell, [1, 0]);
                }
                if Some(tick) == open {
                    assert!(p.open_key(Tab));
                    assert!(p.mode == Mode::Inventory);
                }
                if Some(tick - 1) == open {
                    p.key(Tab, None, false);
                    assert!(p.mode == Mode::Closed);
                }
                if tick == press {
                    assert_eq!(p.actor.ready_target(&life), Some(2));
                    assert_eq!(p.visible_keys().key(2), Some("3"));
                    assert_eq!(
                        p.visible_keys().key(3),
                        (refill == Some(22) && open != Some(30)).then_some("4")
                    );
                    assert_eq!(p.quick().key(3), None);
                    assert!(p.select_key(Digit4));
                }
                p.commit_item_input(tick, true, &player, sight);
                move_local(
                    &mut p,
                    &mut player,
                    &mut life,
                    &mut gestures,
                    (&sim, &mut world, sight),
                    tick,
                    Command::default(),
                );
                if tick == 29 {
                    assert!(p.state.item(1).is_none());
                    assert_eq!(p.state.item(2).unwrap().place.unwrap().cell, [0, 0]);
                    assert_eq!(p.quick().key(2), Some("3"));
                }
            }
            let expected = match (open, refill) {
                (None, None) => Some(2),
                (Some(30), _) | (Some(_), None | Some(23)) => None,
                _ => Some(3),
            };
            if p.actor.selected() != expected || p.actor.held() != expected {
                wrong.push((open, refill, expected, p.actor.selected(), p.actor.held()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_new_occupant_of_the_old_address_is_also_subject_to_the_draw_time() {
    let sim = Simulator::new(1).unwrap();
    let sight = DropWorld::default();
    let mut wrong = vec![];
    for press in [49, 57, 67] {
        let mut p = pair(3);
        let mut world = empty_world();
        let mut player = Player::spawn([0.; 3]);
        let mut life = Life::default();
        let mut gestures = Default::default();
        p.initialize_ground(&player, sight).unwrap();
        for t in 1..=81 {
            if t == 1 {
                assert!(p.select_key(Digit3));
            }
            if t == 11 {
                p.button(Button::Primary, true, &life);
                p.button(Button::Primary, false, &life);
            }
            if t == 32 {
                let revision = p.state.revision();
                let grant = p.actor.inventory.grant(revision, 23, 2).unwrap();
                assert_eq!((grant.first_id, grant.carried), (3, 2));
                assert_eq!(p.state.item(3).unwrap().place.unwrap().cell, [1, 0]);
            }
            if t == 40 {
                assert_eq!(p.actor.ready_target(&life), Some(2));
                p.queue_control(Control::Activate(4));
            }
            if t == press {
                assert_eq!(p.actor.changing, t == 49);
                assert_eq!(p.actor.held(), Some(if t == 49 { 2 } else { 4 }));
                assert_eq!(p.actor.equip_complete, t != 57);
                assert_eq!(p.visible_keys().key(3), None);
                assert!(p.select_key(Digit4));
            }
            p.commit_item_input(t, true, &player, sight);
            move_local(
                &mut p,
                &mut player,
                &mut life,
                &mut gestures,
                (&sim, &mut world, sight),
                t,
                Command::default(),
            );
        }
        let expected = Some(if press == 57 { 4 } else { 3 });
        if p.actor.held() != expected || p.selected() != expected {
            wrong.push((press, p.selected(), p.actor.held()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
