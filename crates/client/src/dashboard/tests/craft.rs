use super::click_before_tick as click;
use super::*;
use crate::dashboard::craft::Preference;
use native_engine::inventory::actor::Operation;
use serde_json::json;

fn make(n: u32) -> Panel {
    let mut items: Vec<_> = (0..n)
        .map(|i| json!({"id":i+1,"kind":21,"place":{"page":2,"cell":[i,0]}}))
        .collect();
    items.push(json!({"id":15,"kind":22,"quality":37,"place":{"page":2,"cell":[4,2]}}));
    let raw = json!({"schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":21,"size":[1,2]},"usable":false},
                   {"definition":{"id":22,"size":[1,1]},"usable":true,"equip_ticks":18}],
        "items":items, "shortcuts":[null,null,null,null,null,null,null,null],
        "recipes":[{"product":22,"material":21,"count":1,"operation":"purify"}]});
    let (mut p, actor) = (
        panel(),
        Scenario::load(&serde_json::to_vec(&raw).unwrap())
            .unwrap()
            .spawn()
            .unwrap(),
    );
    p.actor = actor.into();
    p.layout = Layout::new([1440, 810], 1., &p.state);
    p.cursor = Some([665., 275.]);
    right_click(&mut p);
    assert_eq!(p.context.unwrap().0, 15);
    assert!(
        matches!(p.actions(15)[2],Some(details::CardAction::Recipe(r)) if r.operation==Operation::Purify)
    );
    p
}

fn press_action(p: &mut Panel) {
    let (id, origin) = p.context.unwrap();
    let b = p.selection_card(id, origin).buttons[2];
    click(p, b.x + 6., b.y + 6.);
}

#[test]
fn card_link_has_no_side_effect_until_confirmed_and_committed_on_tick() {
    for count in 0..=2 {
        let mut p = make(count);
        press_action(&mut p);
        assert!(p.context.is_none());
        assert_eq!(p.motion.selected, 1);
        p.motion
            .advance(Instant::now() + Duration::from_secs(2), true);
        click(&mut p, 840., 160.);
        assert_eq!(p.craft.selected, Some(22));
        click(&mut p, 1305., 735.);
        assert_eq!(p.state.revision(), 0);
        p.test_tick();
        p.test_tick();
        assert_eq!(p.state.revision(), u64::from(count > 0));
        assert_eq!(p.sounds.events.len(), usize::from(count > 0));
        assert_eq!(
            p.state.item(15).unwrap().quality,
            if count > 0 { 100 } else { 37 }
        );
        if count > 0 {
            assert!(p.craft.rows().is_empty());
        }
    }
}
#[test]
fn shift_uses_the_same_command_and_late_death_or_another_edit_cannot_spend() {
    for case in 0..3 {
        let mut p = make(2);
        p.shift = true;
        p.control = true;
        press_action(&mut p);
        assert!(p.context.is_none());
        assert_eq!(p.motion.selected, 0);
        if case == 1 {
            p.actor.inventory.grant(0, 21, 1).unwrap();
        }
        let before = p.state.clone();
        p.commit_item_input(
            1,
            case != 2,
            &native_engine::Player::spawn([0.; 3]),
            Default::default(),
        );
        if case == 0 {
            assert_eq!(p.sounds.events.len(), 1);
            assert_eq!(p.sounds.events[0].cue, Cue::Wrench);
            assert_eq!(p.state.items().len(), 2);
        } else {
            assert_eq!(before, p.state);
            assert!(p.sounds.events.is_empty());
        }
    }
}

fn open_craft(count: u32) -> Panel {
    let mut p = make(count);
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.select(1);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    p
}

#[test]
fn category_search_and_details_use_the_same_wide_coordinates_as_paint() {
    let mut p = open_craft(2);
    let b = p.craft_layout().row(0);
    assert_eq!([b.x, b.y, b.width, b.height], [260., 80., 3160., 160.]);
    click(&mut p, 110., 335.);
    assert_eq!(p.craft.categories, 1 << 5);
    let l = p.craft_layout();
    assert_eq!([l.row(0).y, l.row(1).y], [130., 290.]);
    click(&mut p, 1840., 210.);
    let l = p.craft_layout();
    assert_eq!(p.craft.selected, Some(22));
    assert_eq!(
        [l.row(0).width, l.side.x, l.confirm.y, l.preference.y],
        [2920., 3190., 1340., 1390.]
    );
    click(&mut p, 285., 105.);
    assert!(!p.craft.filtered());
    click(&mut p, 60., 385.);
    assert!(p.craft.rows().is_empty());
    p.shift = true;
    click(&mut p, 110., 335.);
    p.shift = false;
    assert_eq!(p.craft.rows().len(), 1);
    click(&mut p, 130., 95.);
    p.key(KeyG, Some("boX"), false);
    p.key(Enter, None, false);
    assert_eq!(p.motion.selected, 1);
    assert_eq!(p.craft.categories, 0);
    assert_eq!(p.craft.rows().len(), 1);
    assert_eq!(p.craft.query, "boX");
    click(&mut p, 130., 95.);
    p.key(KeyY, Some("y"), false);
    click(&mut p, 130., 125.);
    assert!(p.craft.rows().is_empty());
    assert_eq!(p.craft.selected, None);
    assert_eq!(p.state.revision(), 0);
}

#[test]
fn filters_and_preference_do_not_modify_the_authoritative_inventory() {
    let mut p = open_craft(0);
    click(&mut p, 40., 160.);
    assert!(p.craft.rows().is_empty());
    click(&mut p, 40., 160.);
    click(&mut p, 1840., 160.);
    click(&mut p, 3300., 1405.);
    assert!(p.craft.preference(22) == Preference::Ignored);
    click(&mut p, 110., 335.);
    assert!(p.craft.rows().is_empty());
    click(&mut p, 40., 200.);
    assert_eq!(p.craft.rows().len(), 1);
    click(&mut p, 1840., 210.);
    click(&mut p, 3300., 1405.);
    assert!(p.craft.preference(22) == Preference::Favorited);
    click(&mut p, 130., 245.);
    assert!(p.craft.favorites);
    assert_eq!(p.craft.rows().len(), 1);
    click(&mut p, 3300., 1405.);
    assert!(p.craft.preference(22) == Preference::Default);
    assert!(!p.craft.has_favorites());
    assert_eq!(p.state.revision(), 0);
}

#[test]
fn every_category_can_be_set_removed_combined_and_reset_from_an_empty_list() {
    let mut p = open_craft(2);
    for i in 0..11 {
        let x = 60. + 50. * (i % 4) as f32;
        let y = 285. + 50. * (i / 4) as f32;
        click(&mut p, x, y);
        assert_eq!(p.craft.categories, 1 << i);
        assert_eq!(p.craft.rows().len(), usize::from(i == 5));
        if i == 5 {
            click(&mut p, x, y);
        } else {
            click(&mut p, 1840., 205.);
        }
        assert!(!p.craft.filtered());
        assert_eq!(p.craft.rows().len(), 1);
    }
    p.shift = true;
    for i in 0..11 {
        click(
            &mut p,
            60. + 50. * (i % 4) as f32,
            285. + 50. * (i / 4) as f32,
        );
    }
    assert_eq!(p.craft.categories, 2047);
    click(&mut p, 285., 105.);
    assert_eq!(p.craft.categories, 0);
    assert_eq!(p.state.revision(), 0);
}

#[test]
fn preference_reverses_on_right_click_and_disabled_or_cancelled_clicks_never_spend() {
    let mut p = open_craft(2);
    click(&mut p, 1840., 160.);
    assert_eq!(p.craft.selected, Some(22));
    click(&mut p, 1840., 160.);
    assert_eq!(p.craft.selected, None);
    click(&mut p, 1840., 160.);
    p.cursor = Some([3300., 1405.]);
    for pref in [
        Preference::Favorited,
        Preference::Ignored,
        Preference::Default,
    ] {
        right_click(&mut p);
        assert!(p.craft.preference(22) == pref);
        if pref == Preference::Ignored {
            click(&mut p, 3300., 1365.);
            p.test_tick();
            assert_eq!(p.state.revision(), 0);
            p.cursor = Some([3300., 1405.]);
        }
    }
    down(&mut p, 3300., 1365.);
    p.cursor = Some([3300., 1405.]);
    p.mouse(Left, false);
    p.test_tick();
    assert_eq!(p.state.revision(), 0);
    assert!(p.craft.preference(22) == Preference::Default);
    click(&mut p, 3300., 1365.);
    click(&mut p, 3300., 1365.);
    p.test_tick();
    assert_eq!(p.state.revision(), 1);
    assert_eq!(p.sounds.events.len(), 1);
}

#[test]
fn top_tabs_move_focus_and_search_never_triggers_shortcuts() {
    let mut p = open_craft(1);
    click(&mut p, 110., 95.);
    for (key, t) in [
        (KeyG, "g"),
        (KeyY, "y"),
        (KeyM, "m"),
        (KeyU, "u"),
        (Digit1, "1"),
    ] {
        p.key(key, Some(t), false);
    }
    p.key(Backspace, None, false);
    assert_eq!(p.craft.search, "gymu");
    assert_eq!(p.motion.selected, 1);
    p.key(Escape, None, false);
    assert!(!p.craft.editing && p.mode == Mode::Inventory);
    for (x, page) in [
        (430., 0),
        (1315., 1),
        (2150., 2),
        (1315., 1),
        (3000., 3),
        (1315., 1),
    ] {
        click(&mut p, x, 35.);
        assert_eq!(p.motion.selected, page);
        p.motion
            .advance(Instant::now() + Duration::from_secs(2), true);
    }
    click(&mut p, 1315., 35.);
    assert!(p.mode == Mode::Closed);
}

#[test]
#[ignore = "local NATIVE_INTERACTION_PROFILE with 18 recipes"]
fn local_all_recipe_controls() {
    use winit::event::MouseScrollDelta;
    let (mut d, _, _) = local::load_with_menu("inventory/inventory.json", 42);
    let p = &mut d.active.as_deref_mut().unwrap().0;
    let path = std::path::PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let mut raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path.join("inventory/rules.json")).unwrap()).unwrap();
    raw["shortcuts"] = json!([null, null, null, null, null, null, null, null]);
    let mut kinds = vec![66; 4];
    kinds.extend([393, 393]);
    for r in raw["recipes"].as_array().unwrap() {
        if r["operation"] == "purify" {
            kinds.push(r["product"].as_u64().unwrap());
        }
    }
    kinds.extend([392; 16]);
    raw["hands"]["size"] = json!([16, 16]);
    raw["items"]=serde_json::Value::Array(kinds.iter().enumerate().map(|(i,k)|
        json!({"id":i+1,"kind":k,"quality":37,"place":{"page":2,"cell":[(i%5)*3,(i/5)*2]}})).collect());
    let scenario = Scenario::load(&serde_json::to_vec(&raw).unwrap()).unwrap();
    for mode in 0..4 {
        p.actor = scenario.spawn().unwrap().into();
        p.craft = Default::default();
        p.layout = Layout::new([3440, 1440], 1., &p.state);
        p.set_mode(Mode::Closed);
        assert!(p.open_key(KeyY));
        p.motion
            .advance(Instant::now() + Duration::from_secs(2), true);
        assert_eq!(p.craft.rows().len(), 18);
        click(p, 190., 1395.);
        assert_eq!(p.craft.first, 1);
        click(p, 65., 1395.);
        assert_eq!(p.craft.first, 0);
        p.cursor = Some([1100., 320.]);
        for _ in 0..25 {
            p.wheel(MouseScrollDelta::LineDelta(0., -1.));
        }
        assert_eq!(p.craft.first, 10);
        click(p, 110., 335.);
        assert_eq!(p.craft.first, 0);
        assert_eq!(p.craft.rows().len(), 16);
        click(p, 60., 385.);
        assert_eq!(p.craft.rows().len(), 2);
        click(p, 135., 95.);
        p.key(KeyC, Some("ClOtH"), false);
        click(p, 135., 125.);
        assert_eq!(p.craft.rows().len(), 1);
        assert_eq!(p.craft.rows()[0].recipe.product, 393);
        p.control = mode == 1;
        p.shift = mode == 2;
        click(p, 1840., 210.);
        if mode == 0 || mode == 3 {
            p.control = mode == 3;
            click(p, 3300., 1365.);
        }
        p.control = false;
        p.shift = false;
        assert_eq!(p.state.revision(), 0);
        p.test_tick();
        assert_eq!(p.state.revision(), 1);
        let all = matches!(mode, 1 | 3);
        assert_eq!(
            p.state.items().iter().filter(|i| i.kind == 66).count(),
            if all { 0 } else { 2 }
        );
        assert_eq!(
            p.state.items().iter().filter(|i| i.kind == 393).count(),
            if all { 4 } else { 3 }
        );
    }
}

#[test]
fn shortcut_and_recipe_cannot_displace_each_other_or_repeat_next_tick() {
    for first in [true, false] {
        let mut p = make(2);
        p.shift = true;
        if first {
            p.select_key(Digit3);
        }
        press_action(&mut p);
        if !first {
            p.select_key(Digit3);
        }
        assert_eq!(p.state.revision(), 0);
        p.test_tick();
        p.test_tick();
        assert_eq!(p.state.revision(), u64::from(!first));
        assert_eq!(p.sounds.events.len(), usize::from(!first));
        assert_eq!(
            p.state.item(15).unwrap().quality,
            if first { 37 } else { 100 }
        );
    }
}

#[test]
fn recipe_card_row_and_confirm_show_the_same_conflict_in_both_orders() {
    for entry in 0..3 {
        for slot_first in [true, false] {
            let mut p = if entry == 0 { make(2) } else { open_craft(2) };
            if entry == 2 {
                click(&mut p, 1840., 160.);
            }
            if slot_first {
                p.select_key(Digit3);
            }
            p.shift = true;
            match entry {
                0 => press_action(&mut p),
                1 => click(&mut p, 1840., 160.),
                _ => click(&mut p, 3300., 1360.),
            }
            if !slot_first {
                p.select_key(Digit3);
            }
            p.test_tick();
            p.prepare_overlay(Instant::now());
            assert_eq!(
                p.overlay_message(false),
                Some("Another item action is pending")
            );
            assert_eq!(p.motion.selected, usize::from(entry != 0));
            p.test_tick();
            assert_eq!(p.sounds.events.len(), usize::from(!slot_first));
            assert_eq!(p.state.revision(), u64::from(!slot_first));
        }
    }
}

#[test]
fn repeated_quick_recipe_is_one_request_without_conflict() {
    let mut p = open_craft(2);
    p.shift = true;
    for _ in 0..2 {
        click(&mut p, 1840., 160.);
    }
    p.test_tick();
    p.test_tick();
    assert!(p.message.is_none());
    assert_eq!(p.sounds.events.len(), 1);
    assert_eq!(p.state.revision(), 1);
}

#[test]
fn the_applied_search_and_unsubmitted_text_survive_another_visit() {
    for exit in [Tab, KeyY, KeyG, Enter, Escape] {
        let mut p = open_craft(2);
        click(&mut p, 130., 95.);
        for (k, c) in [(KeyB, "b"), (KeyO, "o"), (KeyX, "x")] {
            p.key(k, Some(c), false);
        }
        p.key(Enter, None, false);
        click(&mut p, 130., 95.);
        p.key(KeyY, Some("y"), false);
        p.key(Tab, None, false);
        assert_eq!((&*p.craft.query, &*p.craft.search), ("box", "boxy"));
        assert!(!p.craft.editing);
        if exit == KeyG {
            p.key(KeyG, None, false);
            p.key(KeyY, None, false);
        } else {
            p.key(Tab, None, false);
            if matches!(exit, Enter | Escape) {
                assert!(p.open_key(Enter));
                p.key(exit, None, false);
            }
            assert_eq!(p.mode, Mode::Closed);
            assert!(p.open_key(if exit == KeyY { KeyY } else { Tab }));
        }
        assert_eq!(p.motion.selected, 1);
        assert!(!p.craft.editing);
        assert_eq!(
            (&*p.craft.query, &*p.craft.search),
            ("box", "boxy"),
            "{exit:?}"
        );
        assert_eq!(p.craft.rows().len(), 1);
        assert!(p.pending_item.is_none());
        assert_eq!(p.state.revision(), 0);
    }
}

#[test]
fn a_recipe_card_overrides_search_only_until_craft_is_closed() {
    let mut p = make(2);
    p.key(KeyY, None, false);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    click(&mut p, 130., 95.);
    p.key(KeyZ, Some("zzz"), false);
    p.key(Enter, None, false);
    assert_eq!(p.craft.query, "zzz");
    assert!(p.craft.rows().is_empty());
    p.key(KeyG, None, false);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    p.cursor = Some([665., 275.]);
    right_click(&mut p);
    press_action(&mut p);
    assert_eq!(p.motion.selected, 1);
    assert_eq!(p.craft.rows().len(), 1);
    assert_eq!(p.craft.rows()[0].recipe.product, 22);
    assert_eq!(p.craft.query, "zzz");
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    click(&mut p, 840., 160.);
    assert_eq!(p.craft.selected, Some(22));
    p.key(KeyG, None, false);
    p.motion
        .advance(Instant::now() + Duration::from_secs(2), true);
    p.cursor = Some([665., 275.]);
    right_click(&mut p);
    press_action(&mut p);
    assert_eq!(p.motion.selected, 1);
    assert_eq!(p.craft.rows().len(), 1);
    assert_eq!(p.craft.selected, Some(22));
    p.key(Tab, None, false);
    assert!(p.open_key(Tab));
    assert_eq!(p.motion.selected, 1);
    assert!(p.craft.rows().is_empty());
    assert_eq!(p.craft.selected, None);
    assert_eq!((&*p.craft.query, &*p.craft.search), ("zzz", "zzz"));
    p.craft_click(crate::dashboard::craft::Button::Clear);
    assert_eq!(p.craft.rows().len(), 1);
    assert!(p.pending_item.is_none());
    assert_eq!(p.state.revision(), 0);
}
