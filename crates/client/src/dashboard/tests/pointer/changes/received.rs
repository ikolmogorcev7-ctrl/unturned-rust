//! Same observed hand and selection can still mean a different action.
//! Only the artwork and the pointer device are fixtures. The two players,
//! equipment clocks, host steps and pictures run on the multiplayer path.
use super::*;
use crate::dashboard::tests::peer::{Pair, neutral};
use native_host::network::{PanelFeed, SeatImage};
use serde_json::json;

fn pictures(seat: usize) -> Vec<SeatImage> {
    let source = serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}}],
        "items":[{"id":1,"kind":22,"water":1,"place":{"page":2,"cell":[3,0]}},
            {"id":2,"kind":22,"water":2,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[1,2,null,null,null,null,null,null]
    }))
    .unwrap();
    let mut group = Pair::new(&source);
    let mut views = vec![group.receive(seat)];
    let a = views[0]
        .local()
        .actor()
        .quick()
        .iter()
        .nth(2)
        .unwrap()
        .unwrap();
    let b = views[0]
        .local()
        .actor()
        .quick()
        .iter()
        .nth(3)
        .unwrap()
        .unwrap();
    assert_ne!(a, b);
    for tick in 1..=42 {
        let mut cmd = neutral();
        cmd.slot = match tick {
            1 | 31 => Some(2),
            30 => Some(3),
            _ => None,
        };
        cmd.presses.as_mut().unwrap().hand = views.last().unwrap().local().actor().held();
        group.play(seat, cmd);
        group.step();
        let image = group.receive(seat);
        let actor = image.local().actor();
        assert_eq!(actor.selected(), Some(if tick == 30 { b } else { a }));
        assert_eq!(actor.held(), Some(a));
        assert_eq!(actor.equip_complete, tick >= 29);
        assert_eq!(actor.changing, (30..42).contains(&tick));
        assert_eq!(actor.holster_target(), matches!(tick, 29 | 42).then_some(a));
        assert_eq!(actor.equipped_target(), (tick != 30).then_some(a));
        assert_eq!(
            actor.state.gameplay_revision(),
            views[0].local().actor().state.gameplay_revision()
        );
        views.push(image);
    }
    views
}

fn show(p: &mut Panel, feed: &mut PanelFeed, image: &SeatImage) {
    let state = feed
        .present(image, Some([0., 1.75, 0.]), |_, _| true)
        .unwrap();
    state.update_shortcuts(&mut p.addresses);
    p.actor = state.actor;
    p.layout.refresh_open(&p.actor.state);
    p.cancel_obsolete_drag();
}

fn gesture(views: &[SeatImage], target: Target, from: usize, to: usize) -> bool {
    let mut feed = PanelFeed::default();
    let mut p = panel();
    show(&mut p, &mut feed, &views[from]);
    let a = p.held().unwrap();
    assert_eq!(p.selected(), Some(a));
    let point = match target {
        Target::Card => {
            open_card(&mut p, a, BOTTLE);
            assert_eq!(p.actions(a)[0], Some(CardAction::Dequip));
            assert!(p.selection_card(a, BOTTLE).buttons[0].contains(BUTTON));
            BUTTON
        }
        Target::Hands => HEADER,
        Target::Drag => {
            click_before_tick(&mut p, BOTTLE[0], BOTTLE[1]);
            assert_eq!(p.drag.unwrap().id, a);
            IMAGE
        }
        Target::Blank => unreachable!(),
    };
    down(&mut p, point[0], point[1]);
    assert!(p.pending_item.is_none());
    show(&mut p, &mut feed, &views[to]);
    let prior = hand(&p);
    p.mouse(Left, false);
    let used = tick(&mut p, to as u64 + 1);
    let changed =
        views[from].local().actor().holster_target() != views[to].local().actor().holster_target();
    if used == changed {
        return false;
    }
    if changed {
        assert_eq!(hand(&p), prior);
        assert_eq!(p.mode, Mode::Inventory);
        down(&mut p, point[0], point[1]);
        p.mouse(Left, false);
        assert!(tick(&mut p, to as u64 + 2));
    }
    let ready = views[to].local().actor().holster_target().is_some();
    assert_eq!(p.selected(), (!ready).then_some(a));
    assert_eq!(p.held(), Some(a));
    p.mouse(Left, false);
    assert!(!tick(&mut p, to as u64 + 3));
    assert_eq!(views[to].local().actor().selected(), Some(a));
    true
}

#[test]
fn the_draw_and_reselection_boundaries_use_the_action_seen_on_mouse_down() {
    let mut mismatches = vec![];
    for seat in 0..2 {
        let views = pictures(seat);
        for target in [Target::Card, Target::Hands, Target::Drag] {
            for (from, to) in [
                (15, 28),
                (28, 29),
                (29, 31),
                (31, 41),
                (31, 42),
                (41, 42),
                (42, 42),
            ] {
                if !gesture(&views, target, from, to) {
                    mismatches.push((seat, target, from, to));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "wrong click after update {mismatches:?}"
    );
}

#[test]
fn the_modifier_at_release_can_open_a_card_but_cannot_revive_an_old_activation() {
    for seat in 0..2 {
        let views = pictures(seat);
        for (start, via, end) in [(41, 41, 42), (29, 31, 42)] {
            for held in [false, true] {
                for released in [false, true] {
                    let mut feed = PanelFeed::default();
                    let mut p = panel();
                    show(&mut p, &mut feed, &views[start]);
                    let id = p.held().unwrap();
                    p.control = held;
                    p.cursor = Some(BOTTLE);
                    p.mouse(Right, true);
                    show(&mut p, &mut feed, &views[via]);
                    show(&mut p, &mut feed, &views[end]);
                    p.control = released;
                    p.mouse(Right, false);
                    assert!(
                        !tick(&mut p, 43),
                        "seat={seat} {start}..{end} ctrl={held}/{released}"
                    );
                    assert_eq!(p.context, (!released).then_some((id, BOTTLE)));
                    assert_eq!(p.selected(), Some(id));
                    assert_eq!(p.held(), Some(id));
                    if released {
                        p.mouse(Right, true);
                        p.mouse(Right, false);
                        assert!(tick(&mut p, 44));
                        assert_eq!(p.selected(), None);
                    }
                }
            }
        }
    }
}
