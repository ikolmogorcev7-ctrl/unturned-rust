//! One participant changes the ground. The other receives real images
//! and assembles a local grid without borrowing the live game.
use super::*;
use crate::network::PanelHistory;
use native_engine::inventory::Inventory;
use std::collections::BTreeSet;

fn show(image: &SeatImage, history: &mut PanelHistory, ids: &[u32]) -> Inventory {
    let base = image.local();
    let seen: BTreeSet<_> = ids.iter().copied().collect();
    let first = history.image().is_none();
    let update = image.project_panel(history, &seen).unwrap();
    assert_eq!(update.reset, first);
    let displayed = update.actor;
    assert_eq!(base.actor().held(), displayed.held());
    assert_eq!(base.actor().selected(), displayed.selected());
    assert!(base.actor().state.ground_items().next().is_none());
    assert_eq!(
        displayed.state.gameplay_revision(),
        base.actor().state.gameplay_revision()
    );
    displayed.inventory.into_state()
}

#[test]
fn the_right_cell_stays_put_across_a_neighbors_pickup_and_detects_a_new_release() {
    let sim = Simulator::new(1).unwrap();
    let source = scene(2);
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut viewer = Peer::join(&mut r, &source, seat);
        let mut guest = Peer::join(&mut r, &source, 1 - seat);
        viewer.sync(&mut r);
        guest.sync(&mut r);
        let zero = viewer.m.snapshot().unwrap();
        let base = zero.local().actor().state.gameplay_revision();
        let mut grid = PanelHistory::default();
        let mut skipped = PanelHistory::default();
        let initial = show(&zero, &mut grid, &[1, 2]);
        let same = show(&zero, &mut skipped, &[1, 2]);
        assert_eq!(initial, same);
        assert_eq!(initial.revision(), base + 1);
        assert_eq!(initial.item(1).unwrap().place.unwrap().cell, [0, 0]);
        assert_eq!(initial.item(2).unwrap().place.unwrap().cell, [1, 0]);
        assert_eq!(initial, show(&zero, &mut grid, &[2, 1]));
        let take = request(&guest, 1, PickupTarget::Cell(RIGHT));
        guest.play(&mut r, take);
        r.step(&sim).unwrap();
        guest.sync(&mut r);
        viewer.sync(&mut r);
        let one = viewer.m.snapshot().unwrap();
        let partial = show(&one, &mut grid, &[2]);
        assert_eq!(partial.revision(), base + 2);
        assert_eq!(partial.item(2), initial.item(2));
        assert!(partial.item(1).is_none());
        assert_eq!(one.local().actor().state.gameplay_revision(), base);
        let unknown = BTreeSet::from([1, 2]);
        assert!(one.project_panel(&mut grid, &unknown).is_err());
        assert!(zero.project_panel(&mut grid, &unknown).is_err());
        assert!(
            guest
                .m
                .snapshot()
                .unwrap()
                .project_panel(&mut grid, &BTreeSet::new())
                .is_err()
        );
        assert_eq!(grid.image().unwrap().local().tick, 1);
        assert_eq!(partial, show(&one, &mut grid, &[2]));
        let drop = drop_item(&guest, 1);
        guest.play(&mut r, drop);
        r.step(&sim).unwrap();
        guest.sync(&mut r);
        viewer.sync(&mut r);
        let two = viewer.m.snapshot().unwrap();
        assert_eq!(two.ground()[&1].appeared, 2);
        assert_eq!(two.ground()[&2].appeared, 0);
        let latest = show(&two, &mut grid, &[1, 2]);
        let missed = show(&two, &mut skipped, &[1, 2]);
        for id in [1, 2] {
            assert_eq!(latest.item(id), initial.item(id));
            assert_eq!(missed.item(id), initial.item(id));
        }
        assert_eq!(latest.revision(), base + 3);
        assert_eq!(missed.revision(), base + 2);
        assert_eq!(missed, show(&two, &mut skipped, &[2, 1]));
        let empty = show(&two, &mut grid, &[]);
        assert_eq!(empty.revision(), base + 4);
        let shifted = show(&two, &mut grid, &[2]);
        assert_eq!(shifted.revision(), base + 5);
        assert_eq!(shifted.item(2).unwrap().place.unwrap().cell, [0, 0]);
        let pick = request(&viewer, 2, PickupTarget::Cell(RIGHT));
        assert_eq!(pick.ground.unwrap().revision, base);
        viewer.play(&mut r, pick);
        r.step(&sim).unwrap();
        viewer.sync(&mut r);
        let three = viewer.m.snapshot().unwrap();
        let personal = show(&three, &mut grid, &[]);
        assert_eq!(personal.gameplay_revision(), base + 1);
        assert_eq!(personal.revision(), base + 7);
        assert_eq!(personal.item(2).unwrap().place, Some(RIGHT));
        assert_eq!(initial.item(2).unwrap().place.unwrap().cell, [1, 0]);
        assert_eq!(zero.ground()[&1].appeared, 0);
        let mut again = history::restore(&r, &source);
        let mut other = Peer::join(&mut again, &source, seat);
        other.sync(&mut again);
        let rejoined = other.m.snapshot().unwrap();
        assert_ne!(three.link(), rejoined.link());
        assert_eq!(rejoined.ground()[&1].appeared, 0);
        let present = BTreeSet::from([1]);
        assert!(rejoined.project_panel(&mut grid, &present).is_err());
        assert_eq!(grid.image().unwrap().link(), three.link());
        let mut new_grid = PanelHistory::default();
        let first = rejoined.project_panel(&mut new_grid, &present).unwrap();
        assert!(first.reset);
        assert_eq!(first.actor.state.gameplay_revision(), base + 1);
        assert_eq!(first.actor.state.revision(), base + 2);
        assert!(three.project_panel(&mut new_grid, &present).is_err());
        again.finish().unwrap();
        r.finish().unwrap();
    }
}

use crate::network::PanelFeed;

#[test]
fn the_same_image_respects_a_different_eye_or_an_obstructed_ray() {
    let source = scene(1);
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 1);
    a.sync(&mut r);
    let img = a.m.snapshot().unwrap();
    let mut feed = PanelFeed::default();
    let closed = feed
        .present(&img, None, |_, _| panic!("closed inventory"))
        .unwrap();
    assert!(closed.reset);
    let rev = closed.actor.state.revision();
    assert!(closed.actor.state.items().is_empty());
    let body = *feed.bodies().get(1).unwrap();
    let at = |delta: f32| {
        let mut p = body.pivot.to_array();
        p[1] += delta;
        p
    };
    // F can still query physical positions while the inventory is closed.
    assert_eq!(
        feed.bodies()
            .candidates(body.pivot)
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [1]
    );
    for (dy, open, expected, extra) in [
        (4.01, true, false, 0),
        (4., true, true, 1),
        (3.99, true, true, 1),
        (3.99, false, false, 2),
        (3.99, true, true, 3),
        (4.01, true, false, 4),
    ] {
        let mut calls = 0;
        let s = feed
            .present(&img, Some(at(dy)), |from, to| {
                calls += 1;
                assert_eq!(from, at(dy));
                assert_eq!(to, body.visual.to_array());
                open
            })
            .unwrap();
        assert_eq!(calls, usize::from(dy <= 4.));
        assert!(!s.reset);
        assert_eq!(s.actor.state.revision(), rev + extra);
        assert_eq!(s.actor.state.gameplay_revision(), rev);
        assert_eq!(s.actor.state.item(1).is_some(), expected);
    }
    assert!(
        feed.present(&img, Some([f32::NAN; 3]), |_, _| panic!())
            .is_err()
    );
    assert_eq!(feed.image().unwrap().local().tick, 0);
    assert_eq!(feed.bodies().get(1).unwrap().base, body.base);
    r.finish().unwrap();
}

#[test]
fn a_skipped_falling_pose_keeps_the_drag_token_during_a_full_index_refresh() {
    let sim = Simulator::new(1).unwrap();
    let mut profile: Value = serde_json::from_slice(&scene(2)).unwrap();
    profile["spawns"][1]["position"] = json!([1., 3., -1.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut p = Peer::join(&mut r, &source, 0);
    p.sync(&mut r);
    let mut frames = Vec::new();
    for _ in 1..=3 {
        r.step(&sim).unwrap();
        p.sync(&mut r);
        frames.push(p.m.snapshot().unwrap());
    }
    let mut slow = PanelFeed::default();
    let mut smooth = PanelFeed::default();
    let eyes = Some([0., 1.5, 0.]);
    let first = slow.present(&frames[0], eyes, |_, _| true).unwrap();
    let layout = &first.actor.state;
    assert_eq!(layout.items().len(), 2);
    assert_eq!(layout.item(2).unwrap().place.unwrap().cell, [1, 0]);
    let mut height = 4.;
    for f in &frames {
        let presented = smooth.present(f, eyes, |_, _| true).unwrap();
        assert_eq!(&presented.actor.state, layout);
        let b = smooth.bodies().get(2).unwrap();
        assert!(b.base.y < height, "previous={height} now={}", b.base.y);
        assert_eq!(f.ground()[&2].pose.base, b.base.to_array());
        height = b.base.y;
    }
    assert!(frames[2].ground_changes_since(&frames[0]).is_none());
    let still = slow.present(&frames[2], eyes, |_, _| true).unwrap();
    assert!(!still.reset);
    assert_eq!(&still.actor.state, layout);
    assert_eq!(slow.bodies().get(2).unwrap().base.y, height);
    assert!(slow.present(&frames[1], eyes, |_, _| true).is_err());
    assert_eq!(slow.bodies().get(2).unwrap().base.y, height);
    assert_eq!(slow.image().unwrap().local().tick, 3);
    r.finish().unwrap();
}

#[test]
fn a_new_release_of_the_right_item_invalidates_the_drag_at_the_same_address() {
    let sim = Simulator::new(1).unwrap();
    let source = scene(2);
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        let mut b = Peer::join(&mut r, &source, 1 - seat);
        a.sync(&mut r);
        b.sync(&mut r);
        let mut panel = PanelFeed::default();
        let eyes = Some([0., 1.5, 0.]);
        let old = a.m.snapshot().unwrap();
        let start = panel.present(&old, eyes, |_, _| true).unwrap();
        let grab = request(&b, 2, PickupTarget::Cell(RIGHT));
        b.play(&mut r, grab);
        r.step(&sim).unwrap();
        b.sync(&mut r);
        a.sync(&mut r);
        assert!(!a.m.ground().contains_key(&2));
        let drop = drop_item(&b, 2);
        b.play(&mut r, drop);
        r.step(&sim).unwrap();
        b.sync(&mut r);
        a.sync(&mut r);
        let current = a.m.snapshot().unwrap();
        assert!(current.ground_changes_since(&old).is_none());
        let next = panel.present(&current, eyes, |_, _| true).unwrap();
        assert_eq!(start.actor.state.items(), next.actor.state.items());
        assert_eq!(
            start.actor.state.gameplay_revision(),
            next.actor.state.gameplay_revision()
        );
        assert_eq!(
            next.actor.state.revision(),
            start.actor.state.revision() + 1
        );
        assert_eq!(current.ground()[&2].appeared, 2);
        assert_eq!(panel.image().unwrap().local().tick, 2);
        let same = panel.present(&current, eyes, |_, _| true).unwrap();
        assert_eq!(same.actor.state, next.actor.state);
        r.finish().unwrap();
    }
}

// This scrolling ground page is an intentional extension. It is not a
// 201st slot on a personal page. The ray depends on the visual position,
// so coincident goals can share one query for this particular eye.
fn coincident(count: usize, height: f32) {
    use std::time::Instant;
    let mut profile: Value = serde_json::from_slice(&scene(count)).unwrap();
    profile["catalog"][1]["ground"]["height"] = json!(height);
    for entry in profile["spawns"].as_array_mut().unwrap() {
        entry["position"] = json!([0., 0., -1.]);
    }
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 1);
    a.sync(&mut r);
    let img = a.m.snapshot().unwrap();
    let world = frozen(&r);
    let rev = img.local().actor().state.gameplay_revision();
    let mut feed = PanelFeed::default();
    // Equal bases need not have equal targets. Each physical spin
    // can put the visual point on a different side of a wall.
    let goals: BTreeSet<_> = img
        .ground()
        .values()
        .map(|v| {
            let b = v.body(img.local().actor().rules()).unwrap();
            assert_eq!(b.base.to_array(), [0., 0.75, -1.]);
            b.visual.to_array().map(f32::to_bits)
        })
        .collect();
    if height == 0. {
        assert_eq!(goals.len(), 1);
    } else {
        assert!(goals.len() > 1);
    }
    let mut rays = vec![];
    let eyes = Some([0., 1.5, 0.]);
    let read = |rays: &mut Vec<_>, from, to: [f32; 3]| {
        assert_eq!(Some(from), eyes);
        rays.push(to.map(f32::to_bits));
        true
    };
    let start = Instant::now();
    let closed = feed
        .present(&img, None, |_, _| panic!("closed inventory"))
        .unwrap();
    let init = start.elapsed();
    assert_eq!(feed.bodies().values().len(), count);
    assert_eq!(closed.actor.state.revision(), rev);
    assert!(closed.actor.state.items().is_empty());
    assert_eq!(
        feed.bodies().candidates([0., 1.5, 0.].into()).count(),
        count
    );
    let open = Instant::now();
    let first = feed
        .present(&img, eyes, |a, b| read(&mut rays, a, b))
        .unwrap();
    let opened = open.elapsed();
    assert_eq!(first.actor.state.items().len(), count);
    assert_eq!(first.actor.state.gameplay_revision(), rev);
    assert_eq!(first.actor.state.revision(), rev + 1);
    let last = first.actor.state.item(count as u32).unwrap();
    assert_eq!(
        last.place.unwrap().cell,
        [((count - 1) % 8) as u32, ((count - 1) / 8) as u32]
    );
    let repeat = Instant::now();
    let second = feed
        .present(&img, eyes, |a, b| read(&mut rays, a, b))
        .unwrap();
    let repeated = repeat.elapsed();
    assert_eq!(first.actor.state, second.actor.state);
    let closed_again = feed
        .present(&img, None, |_, _| panic!("closed inventory"))
        .unwrap();
    assert_eq!(closed_again.actor.state.revision(), rev + 2);
    assert_eq!(closed_again.actor.state.gameplay_revision(), rev);
    assert!(closed_again.actor.state.items().is_empty());
    assert_eq!(feed.bodies().values().len(), count);
    assert!(feed.bodies().get(count as u32).is_some());
    assert_eq!(rays.len(), goals.len() * 2);
    for pass in rays.chunks_exact(goals.len()) {
        assert_eq!(pass.iter().copied().collect::<BTreeSet<_>>(), goals);
    }
    let rays = rays.len();
    if height > 0. {
        let cut = feed.present(&img, eyes, |_, to| to[2] < -1.).unwrap();
        let actual: BTreeSet<_> = cut.actor.state.ground_items().map(|item| item.id).collect();
        let expected: BTreeSet<_> = img
            .ground()
            .iter()
            .filter_map(|(&id, v)| {
                let b = v.body(img.local().actor().rules()).unwrap();
                (b.visual.z < -1.).then_some(id)
            })
            .collect();
        assert!(!expected.is_empty() && expected.len() < count);
        assert!(actual == expected);
    }
    assert!(world == frozen(&r));
    assert_eq!(img.ground().len(), count);
    eprintln!(
        "nearby count={count} height={height} last={:?} first={init:?} open={opened:?} repeat={repeated:?} rays={rays}",
        last.place.unwrap().cell
    );
    r.finish().unwrap();
}

#[test]
fn a_closed_grid_does_no_rays_and_the_scrollable_ground_keeps_the_201st_entry() {
    for count in [20, 200, 201] {
        coincident(count, 0.18);
        coincident(count, 0.);
    }
}

#[test]
#[ignore = "10,000 coincident visible instances and one complete state transfer"]
fn ten_thousand_coincident_instances_keep_the_same_address_across_repeated_presentations() {
    coincident(10_000, 0.18);
    coincident(10_000, 0.);
}

#[test]
fn a_drop_wider_than_the_grid_remains_aimable_without_hiding_its_neighbour() {
    use native_engine::{Player, ground::InteractionRay};
    let mut profile: Value = serde_json::from_slice(&scene(2)).unwrap();
    // Changing the grid width affects the list, not the physical drop
    // or the space available on a separate personal page.
    profile["nearby"]["size"] = json!([1, 16]);
    profile["spawns"][0]["kind"] = json!(337);
    let eye = Player::spawn([0.; 3]).eye_height();
    profile["spawns"][0]["position"] = json!([0., eye - 0.75, -2.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        a.sync(&mut r);
        let old = a.m.snapshot().unwrap();
        let base = old.local().actor().state.gameplay_revision();
        let mut feed = PanelFeed::default();
        let eyes = [0., eye, 0.];
        let ray = InteractionRay {
            eye: eyes.into(),
            direction: [0., 0., -1.].into(),
            third_person: false,
        };
        for open in [true, false] {
            let view = feed
                .present(&old, open.then_some(eyes), |_, _| true)
                .unwrap();
            assert!(view.actor.state.item(1).is_none());
            assert_eq!(view.actor.state.item(2).is_some(), open);
            assert_eq!(view.actor.state.gameplay_revision(), base);
            assert_eq!(feed.bodies().values().len(), 2);
            assert_eq!(
                ray.item(feed.bodies().candidates(ray.eye), None, |_, _| true),
                Some(1)
            );
        }
        let take = request(&a, 1, PickupTarget::Aim);
        a.play(&mut r, take);
        r.step(&sim).unwrap();
        assert_eq!(a.sync(&mut r).removed, [1]);
        let now = a.m.snapshot().unwrap();
        assert_eq!(now.local().ack, Some((1, 1, true)));
        let opened = feed.present(&now, Some(eyes), |_, _| true).unwrap();
        assert_eq!(opened.actor.state.item(1).unwrap().place.unwrap().page, 2);
        assert_eq!(opened.actor.state.item(2).unwrap().place.unwrap().page, 8);
        assert_eq!(opened.actor.state.gameplay_revision(), base + 1);
        assert!(feed.bodies().get(1).is_none());
        assert_eq!(feed.bodies().values().len(), 1);
        assert_eq!(old.ground().len(), 2);
        r.finish().unwrap();
    }
}

#[test]
fn coincident_bases_do_not_share_visibility_behind_the_edge_of_a_wall() {
    use native_engine::{Aabb, ground::DropWorld};
    let mut profile: Value = serde_json::from_slice(&scene(20)).unwrap();
    for entry in profile["spawns"].as_array_mut().unwrap() {
        entry["position"] = json!([0., 0., -1.]);
    }
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    a.sync(&mut r);
    let img = a.m.snapshot().unwrap();
    let rev = img.local().actor().state.gameplay_revision();
    let mut feed = PanelFeed::default();
    let boxes = [Aabb {
        min: [-0.15, 0., -0.51],
        max: [0.15, 1.2105, -0.49],
    }];
    let wall = DropWorld {
        boxes: &boxes,
        ..Default::default()
    };
    let eye = [0., 1.5, 0.];
    for (blocked, increment) in [(false, 1), (true, 2), (true, 2), (false, 3)] {
        let scene = if blocked { wall } else { DropWorld::default() };
        let result = feed
            .present(&img, Some(eye), |p, q| scene.visible(p.into(), q.into()))
            .unwrap();
        let visible: BTreeSet<_> = result.actor.state.ground_items().map(|it| it.id).collect();
        if blocked {
            assert_eq!(visible, BTreeSet::from([7, 10, 17, 18]));
        } else {
            assert_eq!(visible, (1..=20).collect());
        }
        assert_eq!(result.actor.state.revision(), rev + increment);
        assert_eq!(result.actor.state.gameplay_revision(), rev);
        assert_eq!(feed.bodies().values().len(), 20);
    }
    // Linear interpolation at the middle of the wall, measured from
    // the same eye. Check both sides well outside numerical noise.
    for (id, expected) in [(1, 1.1978573), (17, 1.223874)] {
        let target = feed.bodies().get(id).unwrap().visual;
        let y = eye[1] + (target.y - eye[1]) * (-0.5 / target.z);
        eprintln!("target {id} y={y}");
        assert!((y - expected).abs() < 0.00001);
    }
    r.finish().unwrap();
}
