//! PlayerInventory.cs 703–711, PlayerDashboardInventoryUI.cs 1248–1260.
//! Moving the held ID out of its cell and requesting it again are two actions.
use super::*;
use std::time::{Duration, Instant};
use winit::{event::MouseButton::Left, keyboard::KeyCode};

#[test]
fn moving_the_same_hand_to_a_free_slot_obeys_the_screen_and_restarts_a_real_draw() {
    let sim = Simulator::new(1).unwrap();
    let mut bad = vec![];
    for pocket in [false, true] {
        let mut profile = weapons();
        let (initial, destination, fresh) = if pocket {
            profile["catalog"][1]["definition"]["slot"] = json!("any");
            profile["items"][1]["place"] = json!({"page":2,"cell":[2,0]});
            profile["shortcuts"][0] = json!(2);
            (KeyCode::Digit3, 1, KeyCode::Digit2)
        } else {
            profile["items"][0]["place"] = json!({"page":2,"cell":[4,0]});
            (KeyCode::Digit2, 0, KeyCode::Digit1)
        };
        for at in [28, 29, 30] {
            let (_, mut p, _) = from_ground_profile(profile.clone());
            p.layout = Layout::new([3440, 1440], 1., &p.state);
            let mut player = Player::spawn([0.; 3]);
            let mut life = Life::default();
            let mut gestures = Default::default();
            let mut world = empty_world();
            let sight = DropWorld::default();
            p.initialize_ground(&player, sight).unwrap();
            let mut mismatch = None;
            for t in 1..=97 {
                if t == 1 {
                    assert!(p.select_key(initial));
                }
                if t == at {
                    assert_eq!(p.actor.held(), Some(2));
                    assert_eq!(p.actor.ready_target(&life), (at == 30).then_some(2));
                    assert!(p.open_key(KeyCode::KeyG));
                    p.motion
                        .advance(Instant::now() + Duration::from_secs(1), true);
                    let source = if pocket {
                        p.layout.item(p.state.item(2).unwrap(), &p.catalog).unwrap()
                    } else {
                        p.layout.slots()[1]
                    };
                    p.cursor = Some([
                        source.x + source.width * 0.5,
                        source.y + source.height * 0.5,
                    ]);
                    assert_eq!(p.hover(), Some(2));
                    p.mouse(Left, true);
                    p.mouse(Left, false);
                    assert_eq!(p.drag.unwrap().id, 2);
                    let slot = p.layout.slots()[usize::from(destination)];
                    p.cursor = Some([slot.x + 10., slot.y + 10.]);
                    p.mouse(Left, true);
                    p.mouse(Left, false);
                    assert!(p.drag.is_none());
                }
                if t == 65 && at != 30 {
                    assert!(p.select_key(fresh));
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
                if t < at {
                    continue;
                }
                assert_eq!(p.mode, Mode::Closed);
                assert_eq!(p.state.weapon(destination).unwrap().id, 2);
                assert_eq!(p.state.gameplay_revision(), 1);
                let wanted = (at == 30 || t >= 65).then_some(2);
                let ready = (t >= if at == 30 { 58 } else { 92 }).then_some(2);
                let got = (
                    p.actor.selected(),
                    p.actor.held(),
                    p.actor.ready_target(&life),
                );
                if got != (wanted, wanted, ready) && mismatch.is_none() {
                    mismatch = Some((t, got));
                }
            }
            if let Some(first) = mismatch {
                bad.push((pocket, at, first));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
