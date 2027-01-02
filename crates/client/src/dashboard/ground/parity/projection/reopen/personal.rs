//! A rebuild of Nearby between mouse events must not steal a personal
//! interaction. The old ground cells themselves cannot be picked here.
use super::*;

const ORIGIN: [f32; 2] = [615., 225.];
const EMPTY: [f32; 2] = [465., 175.];

fn before_first_pass() -> Panel {
    let mut p = base();
    show_nearby(&mut p);
    click(&mut p, Left, [1960., 175.]);
    click(&mut p, Left, ORIGIN);
    commit(&mut p, 1, true);
    assert_eq!(revisions(&p), (4, 3));
    assert_eq!(p.state.item(1).unwrap().place, Some(CHOSEN));
    assert_eq!(p.state.item(2).unwrap().place, Some(SECOND));
    assert!(p.ground.as_ref().unwrap().bodies.get(1).is_none());
    cues(&p, 2, 1);
    p.sounds.events.clear();
    assert!(std::mem::take(&mut p.pickup_gesture));
    tab_twice(&mut p, false);
    p
}

fn refill(p: &mut Panel) {
    assert_eq!(project(p, true), 1);
    assert_eq!(project(p, true), 0);
    assert_eq!(revisions(p), (5, 3));
    let remaining = p.state.item(2).unwrap();
    assert_eq!((remaining.place, remaining.fill_percent), (Some(FIRST), 81));
    let carried = p.state.item(1).unwrap();
    assert_eq!((carried.place, carried.fill_percent), (Some(CHOSEN), 37));
}

#[test]
fn the_first_ground_pass_preserves_a_press_on_a_carried_item() {
    for button in [Left, Right] {
        let mut p = before_first_pass();
        p.cursor = Some(ORIGIN);
        p.mouse(button, true);
        refill(&mut p);
        p.mouse(button, false);
        if button == Right {
            assert_eq!(p.context.map(|c| c.0), Some(1));
            cues(&p, 0, 0);
        } else {
            let d = p.drag.unwrap();
            assert_eq!(
                (d.id, d.origin, d.turn, d.grab, d.revision),
                (1, CHOSEN, 0, [0.5, 0.5], 5)
            );
            cues(&p, 1, 0);
        }
        commit(&mut p, 2, false);
        assert!(!p.pickup_gesture);
    }
}

#[test]
fn the_first_pass_preserves_personal_drag_press_and_queued_placement() {
    for phase in 0..=3 {
        let mut p = before_first_pass();
        click(&mut p, Left, ORIGIN);
        assert_eq!(p.drag.unwrap().id, 1);
        p.cursor = Some(EMPTY);
        if phase == 0 {
            refill(&mut p);
            assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((1, 5)));
        }
        assert_eq!(p.target().unwrap().0, AUTO);
        p.mouse(Left, true);
        if phase == 1 {
            refill(&mut p);
        }
        p.mouse(Left, false);
        assert!(p.pending_item.is_some() && p.drag.is_none());
        if phase == 2 {
            refill(&mut p);
        }
        cues(&p, 2, 0);
        commit(&mut p, 2, true);
        let one = p.state.item(1).unwrap();
        assert_eq!((one.place, one.fill_percent), (Some(AUTO), 37), "{phase}");
        assert_eq!(revisions(&p), (if phase == 3 { 5 } else { 6 }, 4));
        assert!(p.notice.is_none() && !p.pickup_gesture);
        cues(&p, 2, 0);
    }
}

#[test]
fn a_personal_cursor_keeps_its_rotation_and_grab_point_on_reopen() {
    let mut p = before_first_pass();
    click(&mut p, Left, [605., 235.]);
    press(&mut p, KeyCode::KeyR);
    let initial = p.drag.unwrap();
    assert_eq!((initial.turn, initial.revision), (1, 4));
    assert_ne!(initial.grab, [0.5, 0.5]);
    p.cursor = Some([2010., 175.]);
    refill(&mut p);
    let d = p.drag.unwrap();
    assert_eq!(
        (d.id, d.origin, d.turn, d.grab, d.revision),
        (1, CHOSEN, 1, initial.grab, 5)
    );
    assert!(p.pending_item.is_none());
    cues(&p, 2, 0);
    press(&mut p, Escape);
    assert!(p.drag.is_none());
    assert_eq!(revisions(&p), (5, 3));
    cues(&p, 3, 0);
}

#[test]
fn a_personal_drop_during_refill_cannot_take_or_swap_a_ground_item() {
    for phase in 0..=2 {
        for x in [1960., 2010.] {
            let mut p = before_first_pass();
            if phase == 2 {
                p.control = true;
                click(&mut p, Left, ORIGIN);
                p.control = false;
            } else {
                click(&mut p, Left, ORIGIN);
                p.cursor = Some([x, 175.]);
                p.mouse(Left, true);
                if phase == 0 {
                    refill(&mut p);
                }
                p.mouse(Left, false);
            }
            if phase != 0 {
                refill(&mut p);
            }
            assert!(p.pending_item.is_some() && p.drag.is_none());
            let n = if phase == 2 { 0 } else { 2 };
            cues(&p, n, 0);
            commit(&mut p, 2, true);
            assert_eq!(p.state.gameplay_revision(), 4);
            assert_eq!(p.state.ground_item(1).unwrap().fill_percent, 37);
            assert_eq!(p.state.ground_item(2).unwrap().fill_percent, 81);
            assert!(!p.pickup_gesture);
            assert!(p.notice.is_none());
            let world = DropWorld::default();
            let eyes = Vec3::Y * Player::spawn([0.; 3]).eye_height();
            for _ in 0..2 {
                p.sync_ground(
                    Vec3::ZERO,
                    eyes,
                    0.,
                    |a, b, r| world.settle(a, b, r),
                    |a, b| world.visible(a, b),
                )
                .unwrap();
                let g = p.ground.as_ref().unwrap();
                assert_eq!(g.bodies.len(), 2);
                cues(&p, n, 1);
                assert_eq!(
                    p.sounds.events[n].cue,
                    Cue::World(g.bodies.get(1).unwrap().anchor)
                );
            }
        }
    }
}

#[test]
fn a_refill_does_not_restore_an_already_obsolete_personal_edit() {
    let mut p = before_first_pass();
    click(&mut p, Left, ORIGIN);
    click(&mut p, Left, EMPTY);
    assert!(p.pending_item.is_some());
    let rev = p.state.revision();
    p.actor
        .inventory
        .fixture_mut()
        .state
        .give_or_drop(rev, 22, 1)
        .unwrap();
    assert_ne!(p.state.gameplay_revision(), 3);
    assert_eq!(project(&mut p, true), 1);
    commit(&mut p, 2, true);
    assert_eq!(p.state.item(1).unwrap().place, Some(CHOSEN));
    assert_eq!(p.state.gameplay_revision(), 4);
    assert!(p.notice.is_some());
    cues(&p, 2, 0);
}

#[test]
fn losing_sight_of_another_item_does_not_cancel_a_personal_move() {
    for phase in 0..3 {
        let mut p = before_first_pass();
        refill(&mut p);
        click(&mut p, Left, ORIGIN);
        p.cursor = Some(EMPTY);
        if phase > 0 {
            p.mouse(Left, true);
        }
        if phase == 2 {
            p.mouse(Left, false);
        }
        p.project_nearby(Vec3::new(0.1, 1.75, 0.), |_, _| false)
            .unwrap();
        assert_eq!(revisions(&p), (6, 3));
        if phase == 0 {
            p.mouse(Left, true);
        }
        if phase != 2 {
            p.mouse(Left, false);
        }
        commit(&mut p, 2, true);
        assert_eq!(p.state.item(1).unwrap().place, Some(AUTO));
        assert_eq!(p.state.ground_item(2).unwrap().fill_percent, 81);
        assert_eq!(revisions(&p), (7, 4));
        cues(&p, 2, 0);
        assert!(p.notice.is_none());
    }
}
