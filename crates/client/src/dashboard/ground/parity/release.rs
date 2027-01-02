//! Legacy inventory without a world, the same inventory with a separately
//! loaded collider and a complete rules profile use the same mouse actions.
use super::*;
use winit::event::MouseButton::Left;

fn inventory(size: [u8; 2], source: u8) -> Panel {
    let presentation = json!({
        "schema":1,"font_sha256":"test",
        "hands":{"page":2,"size":size},"nearby":{"page":8,"size":[1,3]},
        "catalog":[{"name":"Box","icon":"milk","definition":{"id":22,"size":size}}],
        "items":[{"id":1,"kind":22,"quality":47,"fill_percent":62,"place":{"page":2,"cell":[0,0]}}]
    });
    let profile: crate::dashboard::Profile = serde_json::from_value(presentation.clone()).unwrap();
    let (state, catalog) = profile.build().unwrap();
    let mut p = Panel::new(state, catalog);
    if source != 0 {
        let rules = json!({
            "schema":1,"hands":presentation["hands"],"nearby":presentation["nearby"],
            "catalog":[{"definition":presentation["catalog"][0]["definition"],"usable":false,
                "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
            "loot_seed":7,"spawns":[],"items":presentation["items"],"shortcuts":[null,null,null,null,null,null,null,null]
        });
        let (scenario, world, _) = from_ground_profile(rules);
        if source == 2 {
            p = Panel::with_actor(scenario.spawn().unwrap(), p.catalog);
        }
        p.ground = world.ground;
        p.initialize_ground(&Player::spawn([0.; 3]), DropWorld::default())
            .unwrap();
    }
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    p
}

fn click(p: &mut Panel, pos: [f32; 2]) {
    p.cursor = Some(pos);
    p.mouse(Left, true);
    p.mouse(Left, false);
}

#[derive(Copy, Clone, Debug)]
enum Target {
    Control,
    Background,
    Area,
}

fn area(p: &Panel) -> [f32; 2] {
    let section = p
        .layout
        .sections
        .iter()
        .find(|s| s.grid.page == p.state.nearby().page)
        .unwrap();
    [section.body.x + 20., section.body.y + 20.]
}

#[test]
fn three_mouse_actions_drop_outside_the_list_only_in_a_physical_world() {
    let mut failures = Vec::new();
    for source in 0..=2 {
        for target in [Target::Control, Target::Background, Target::Area] {
            for size in [[1, 1], [2, 2], [1, 4]] {
                let mut p = inventory(size, source);
                let before = p.state.clone();
                let rect = p.layout.item(p.state.item(1).unwrap(), &p.catalog).unwrap();
                let pos = [rect.x + 20., rect.y + 20.];
                p.control = matches!(target, Target::Control);
                click(&mut p, pos);
                if !p.control {
                    assert_eq!(p.drag.map(|d| d.id), Some(1));
                    let cursor = if matches!(target, Target::Area) {
                        area(&p)
                    } else {
                        [850., 175.]
                    };
                    click(&mut p, cursor);
                }
                p.control = false;
                assert_eq!(p.state, before);
                p.test_tick();
                let eyes = Vec3::Y * Player::spawn([0.; 3]).eye_height();
                let world = DropWorld::default();
                let sync = |p: &mut Panel| {
                    p.sync_ground(
                        Vec3::ZERO,
                        eyes,
                        0.,
                        |a, b, r| world.settle(a, b, r),
                        |a, b| world.visible(a, b),
                    )
                    .unwrap()
                };
                sync(&mut p);
                let fits = size[0] == 1;
                let dropped = source != 0 || fits;
                if p.state.ground_item(1).is_some() != dropped || p.drag.is_some() {
                    failures.push((source, target, size, p.drag.is_some(), p.state.revision()));
                    continue;
                }
                for _ in 0..2 {
                    p.set_mode(Mode::Closed);
                    p.set_mode(Mode::Inventory);
                    sync(&mut p);
                    if !dropped {
                        assert_eq!(p.state, before);
                    } else {
                        let item = p.state.ground_item(1).unwrap();
                        assert_eq!((item.quality, item.fill_percent), (47, 62));
                        assert_eq!(p.state.gameplay_revision(), 1);
                        assert_eq!(p.state.item(1).is_some(), fits);
                    }
                    if let Some(g) = &p.ground {
                        assert_eq!(g.bodies.len(), 1);
                        assert_eq!(g.render.len(), 1);
                        let anchor = g.bodies.get(1).unwrap().anchor;
                        assert!(anchor.z <= -0.375);
                        let cues = p
                            .sounds
                            .events
                            .iter()
                            .filter(|e| matches!(e.cue, Cue::World(_)))
                            .collect::<Vec<_>>();
                        assert_eq!(cues.len(), 1);
                        assert_eq!(cues[0].cue, Cue::World(anchor));
                    } else {
                        assert!(
                            !p.sounds
                                .events
                                .iter()
                                .any(|e| matches!(e.cue, Cue::World(_)))
                        );
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn a_drop_over_another_ground_item_never_swaps_or_picks_it_up() {
    let mut p = inventory([1, 1], 0);
    p.actor
        .inventory
        .fixture_mut()
        .state
        .give_or_drop(0, 22, 1)
        .unwrap();
    p.layout.rebuild(&p.actor.state);
    let at = area(&p);
    let other = p.state.ground_item(2).unwrap();
    assert_eq!(other.place.unwrap().cell, [0, 0]);
    click(&mut p, [465., 175.]);
    click(&mut p, at);
    assert!(p.drag.is_none());
    p.test_tick();
    assert_eq!(p.state.ground_item(2), Some(other));
    assert_eq!(p.state.ground_item(1).unwrap().place.unwrap().cell, [0, 1]);
    let before = p.state.clone();
    click(&mut p, at);
    assert_eq!(p.drag.map(|d| d.id), Some(2));
    click(&mut p, [at[0], at[1] + 50.]);
    assert!(p.drag.is_none());
    assert!(!p.commit_item_input(1, true, &Player::spawn([0.; 3]), Default::default()));
    assert_eq!(p.state, before);
}

#[test]
fn a_rotated_item_that_exceeds_the_personal_grid_stays_on_the_cursor() {
    let mut p = inventory([2, 1], 2);
    let before = p.state.clone();
    click(&mut p, [465., 175.]);
    p.key(winit::keyboard::KeyCode::KeyR, None, false);
    click(&mut p, [465., 175.]);
    assert_eq!(p.drag.map(|d| (d.id, d.turn)), Some((1, 1)));
    p.test_tick();
    assert_eq!(p.state, before);
    assert_eq!(p.ground.unwrap().bodies.len(), 0);
}
