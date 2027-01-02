//! A second player can change Nearby without changing our carried inventory.
use super::*;
use native_engine::simulation::{PlayerId, Roster};
use winit::event::MouseButton::Left;

mod reopen;

const FIRST: Place = Place {
    page: 8,
    cell: [0, 0],
    turn: 0,
};
const SECOND: Place = Place {
    cell: [1, 0],
    ..FIRST
};
const CHOSEN: Place = Place {
    page: 2,
    cell: [3, 1],
    turn: 0,
};
const AUTO: Place = Place { page: 2, ..FIRST };

fn revisions(p: &Panel) -> (u64, u64) {
    (p.state.revision(), p.state.gameplay_revision())
}

fn base() -> Panel {
    let (_, mut p, _) = setup(7, None, false);
    let mut second = p.actor.rules().spawns().unwrap()[0];
    second.position[0] = 0.7;
    second.quality = Some(41);
    second.fill_percent = 81;
    let g = p.ground.as_mut().unwrap();
    let body = g
        .bodies
        .place(
            &mut p.actor.inventory,
            second,
            g.shapes[&22],
            &mut quality::stream(Some(7)),
        )
        .unwrap();
    assert_eq!(body.id, 2);
    p.initialize_ground(&Player::spawn([0.; 3]), DropWorld::default())
        .unwrap();
    p.layout = Layout::new([3440, 1440], 1., &p.state);
    p.set_mode(Mode::Inventory);
    p.motion
        .advance(Instant::now() + Duration::from_secs(1), true);
    assert_eq!(revisions(&p), (2, 2));
    assert!(p.state.items().is_empty());
    p
}

// Independent authoritative pickup. Only the visible IDs are fed back into the
// panel fixture. No network driver, speculative pickup or simulated host edit.
fn remaining(taken: ItemId) -> BTreeSet<ItemId> {
    let y = Player::spawn([0.; 3]).eye_height() - 0.75;
    let profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"shortcuts":[null,null,null,null,null,null,null,null],"items":[],
        "spawns":[{"kind":22,"fill_percent":37,"yaw":0.,"position":[0.,y,-2.]},
                  {"kind":22,"fill_percent":81,"quality":41,"yaw":0.,"position":[0.7,y,-2.]}]
    });
    let sc = Scenario::load_detailed(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let ids = [1, 2].map(|n| PlayerId::new(n).unwrap());
    let mut roster = Roster::identified(empty_world(), &sc, &ids).unwrap();
    let visible = |game: &Roster| {
        let view = game.observation(ids[0]).unwrap();
        let observer = view.personal.install(&sc).unwrap();
        observer.check_ground(&view.ground).unwrap();
        assert!(observer.actor().state.items().is_empty());
        assert_eq!(observer.actor().state.gameplay_revision(), 2);
        assert_eq!(game.snapshot(0).unwrap().revision, 2);
        for (&id, item) in &view.ground {
            let pose = &item.pose;
            assert_eq!((pose.id, pose.kind), (id, 22));
            if id == 2 {
                assert_eq!((pose.quality, pose.fill_percent), (41, 81));
            } else {
                assert_eq!(pose.fill_percent, 37);
            }
        }
        view.ground.keys().copied().collect::<BTreeSet<_>>()
    };
    assert_eq!(visible(&roster), BTreeSet::from([1, 2]));
    let pick = Command {
        ground: Some(GroundRequest {
            id: taken,
            action: GroundAction::Nearby,
            revision: roster.snapshot(1).unwrap().revision,
        }),
        ..Command::default()
    };
    roster
        .step(&Simulator::new(1).unwrap(), 1, &[Command::default(), pick])
        .unwrap();
    let guest = roster
        .observation(ids[1])
        .unwrap()
        .personal
        .install(&sc)
        .unwrap();
    assert_eq!(guest.ack, Some((1, taken, true)));
    assert_eq!(guest.actor().state.item(taken).unwrap().place, Some(AUTO));
    let seen = visible(&roster);
    assert_eq!(seen, BTreeSet::from([if taken == 1 { 2 } else { 1 }]));
    seen
}

fn cues(p: &Panel, inventory: usize, world: usize) {
    let events = &p.sounds.events;
    assert_eq!(events.len(), inventory + world);
    assert!(events.iter().all(|e| e.kind == 22));
    assert!(events[..inventory].iter().all(|e| e.cue == Cue::Inventory));
    assert!(
        events[inventory..]
            .iter()
            .all(|e| matches!(e.cue, Cue::World(_)))
    );
}

fn grab(p: &mut Panel, place: Place) {
    let item = p.state.item(2).unwrap();
    assert_eq!(item.place, Some(place));
    let rect = p.layout.item(item, &p.catalog).unwrap();
    let center = [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5];
    assert_eq!(center, [if place == SECOND { 2010. } else { 1960. }, 175.]);
    p.cursor = Some(center);
    assert_eq!(p.hover(), Some(2));
    p.mouse(Left, true);
    assert!(p.drag.is_none());
    p.mouse(Left, false);
    assert_eq!(
        p.drag.map(|d| (d.id, d.revision)),
        Some((2, p.state.revision()))
    );
    cues(p, 1, 0);
}

fn start() -> Panel {
    let mut p = base();
    show_nearby(&mut p);
    assert_eq!(revisions(&p), (3, 2));
    assert_eq!(p.state.item(1).unwrap().place, Some(FIRST));
    assert_eq!(p.state.item(1).unwrap().fill_percent, 37);
    grab(&mut p, SECOND);
    p
}

// Change the view either between the two clicks or during the destination click.
fn release(p: &mut Panel, target: Place, already_pressed: bool, update: impl FnOnce(&mut Panel)) {
    p.cursor = Some(if target == CHOSEN {
        [615., 225.]
    } else {
        [225., 680.]
    });
    if target == CHOSEN {
        assert_eq!(p.target().unwrap().0, CHOSEN);
    } else {
        assert!(p.on_image(p.cursor.unwrap()));
    }
    if already_pressed {
        p.mouse(Left, true);
    }
    update(p);
    if !already_pressed {
        p.mouse(Left, true);
    }
    assert!(p.pending_item.is_none());
    p.mouse(Left, false);
}

fn commit(p: &mut Panel, tick: u64, expected: bool) {
    let player = Player::spawn([0.; 3]);
    assert_eq!(
        p.commit_item_input(tick, true, &player, DropWorld::default()),
        expected
    );
    assert!(!p.commit_item_input(tick + 1, true, &player, DropWorld::default()));
}

fn picked(p: &mut Panel, target: Place, tick: u64) {
    let revision = p.state.revision();
    assert!(p.drag.is_none());
    assert_eq!(p.state.ground_item(2).unwrap().fill_percent, 81);
    cues(p, 2, 0);
    let anchor = p.ground.as_ref().unwrap().bodies.get(2).unwrap().anchor;
    commit(p, tick, true);
    let item = p.state.item(2).unwrap();
    assert_eq!(
        (item.id, item.kind, item.quality, item.fill_percent),
        (2, 22, 41, 81)
    );
    assert_eq!(item.place, Some(target));
    assert_eq!(revisions(p), (revision + 1, 3));
    assert!(p.ground.as_ref().unwrap().bodies.get(2).is_none());
    assert!(p.pickup_gesture);
    cues(p, 2, 1);
    assert_eq!(p.sounds.events[2].cue, Cue::World(anchor));
}

fn refresh(p: &mut Panel, visible: &BTreeSet<ItemId>) {
    // Force a real visibility pass even with stationary eyes. The two
    // original bodies remain in this offline scene, unlike the host above.
    let g = p.ground.as_mut().unwrap();
    g.eyes = None;
    let centers: Vec<_> = visible
        .iter()
        .map(|&id| g.bodies.get(id).unwrap().visual)
        .collect();
    let eyes = Vec3::Y * Player::spawn([0.; 3]).eye_height();
    p.project_nearby(eyes, |_, to| centers.contains(&to))
        .unwrap();
}

#[test]
fn unchanged_nearby_preserves_the_drag_and_exact_destination() {
    for update in [refresh, rebuild] {
        for target in [CHOSEN, AUTO] {
            for down in [false, true] {
                let mut p = start();
                release(&mut p, target, down, |p| {
                    for _ in 0..2 {
                        update(p, &BTreeSet::from([1, 2]));
                        assert_eq!(revisions(p), (3, 2));
                        assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((2, 3)));
                        assert_eq!(p.state.item(2).unwrap().place, Some(SECOND));
                        cues(p, 1, 0);
                    }
                });
                picked(&mut p, target, 2);
                assert_eq!(p.state.item(1).unwrap().place, Some(FIRST));
            }
        }
    }
}

#[test]
fn removing_either_item_cancels_the_drag_and_leaves_existing_cells_in_place() {
    for (taken, kept, place) in [(1, 2, SECOND), (2, 1, FIRST)] {
        let seen = remaining(taken);
        for target in [CHOSEN, AUTO] {
            for down in [false, true] {
                let mut p = start();
                release(&mut p, target, down, |p| {
                    for _ in 0..2 {
                        refresh(p, &seen);
                        assert_eq!(revisions(p), (4, 2));
                        assert!(p.drag.is_none());
                        assert!(p.state.item(taken).is_none());
                        assert_eq!(p.state.item(kept).unwrap().place, Some(place));
                        cues(p, 2, 0);
                    }
                });
                commit(&mut p, 2, false);
                assert_eq!(revisions(&p), (4, 2));
                assert!(!p.pickup_gesture);
                cues(&p, 2, 0);
            }
        }
    }
}

#[test]
fn rebuilding_in_place_cancels_the_drag_then_accepts_the_shifted_cell() {
    let seen = remaining(1);
    for target in [CHOSEN, AUTO] {
        for down in [false, true] {
            let mut p = start();
            release(&mut p, target, down, |p| {
                refresh(p, &BTreeSet::new());
                assert_eq!(revisions(p), (4, 2));
                assert!(p.state.items().is_empty());
                refresh(p, &seen);
                assert_eq!(revisions(p), (5, 2));
                assert!(p.drag.is_none());
                cues(p, 2, 0);
            });
            commit(&mut p, 2, false);
            assert_eq!(p.state.item(2).unwrap().place, Some(FIRST));
            assert_eq!(revisions(&p), (5, 2));
            assert!(!p.pickup_gesture);
            cues(&p, 2, 0);
            p.sounds.events.clear();
            grab(&mut p, FIRST);
            release(&mut p, target, true, |_| {});
            picked(&mut p, target, 4);
        }
    }
}

// A separately rebuilt view can have the same revision even when its
// cells have moved. Both bodies are still present in this offline scene.
fn rebuild(p: &mut Panel, seen: &BTreeSet<ItemId>) {
    let mut next = base();
    refresh(&mut next, seen);
    p.actor = next.actor;
    p.ground = next.ground;
    p.layout.refresh_open(&p.actor.state);
    p.cancel_obsolete_drag();
    assert_eq!(revisions(p), (3, 2));
}

fn check_replacement(taken: ItemId) {
    let seen = remaining(taken);
    let mut stale = Vec::new();
    for target in [CHOSEN, AUTO] {
        for down in [false, true] {
            let mut p = start();
            let mut cancelled = false;
            release(&mut p, target, down, |p| {
                rebuild(p, &seen);
                cancelled = p.drag.is_none();
                assert!(p.state.item(taken).is_none());
                assert_eq!(p.state.item(3 - taken).unwrap().place, Some(FIRST));
            });
            if !cancelled || p.pending_item.is_some() {
                stale.push((target, down, cancelled, p.pending_item.is_some()));
                continue;
            }
            commit(&mut p, 2, false);
            assert!(p.drag.is_none());
            assert!(p.notice.is_none());
            assert!(!p.pickup_gesture);
            assert_eq!(revisions(&p), (3, 2));
            assert_eq!(p.state.items().len(), 1);
            assert_eq!(p.state.item(3 - taken).unwrap().place, Some(FIRST));
            // No world sound or removal from the physical scene.
            cues(&p, 2, 0);
            assert!(p.ground.as_ref().unwrap().bodies.get(2).is_some());
            p.mouse(Left, false);
            assert!(p.pending_item.is_none());
            if taken == 1 {
                p.sounds.events.clear();
                grab(&mut p, FIRST);
                release(&mut p, target, true, |_| {});
                picked(&mut p, target, 4);
                assert_eq!(revisions(&p), (4, 3));
            }
        }
    }
    assert!(
        stale.is_empty(),
        "drag survived or sent a stale command {stale:?}"
    );
}

#[test]
fn a_rebuilt_grid_with_the_same_revision_keeps_only_the_original_drag_address() {
    check_replacement(1);
}

#[test]
fn a_rebuilt_grid_with_the_same_revision_drops_a_missing_drag_without_a_pickup() {
    check_replacement(2);
}
