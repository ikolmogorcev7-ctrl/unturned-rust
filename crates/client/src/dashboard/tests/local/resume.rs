//! CPU-only projection of an in-memory actor. No session files, game or sound.
use super::*;
use native_engine::inventory::use_action::{Completion, Use};

#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE with both clothing and action clips"]
fn local_resume_presentation_preserves_instances_and_flask_actions() {
    for profile in ["inventory/inventory.json", "normal/inventory.json"] {
        let (mut d, mut view) = load_with_preview(profile, 42);
        let gestures = crate::held_actions::bind(d.gesture_rules(), Some(&mut view)).unwrap();
        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.pickup_gesture = true;
        let weapons = [0, 1].map(|i| p.state.weapon(i).map(|w| (w.id, w.kind)));
        let rifle = weapons[0].unwrap();
        let pistol = weapons[1].unwrap();
        let flask = *p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 337 && i.place.is_some_and(|s| s.page < 8))
            .unwrap();
        let clothes = p.equipped();
        assert!(clothes.shirt && clothes.pants && clothes.vest && clothes.pack);
        let state = p.state.clone();
        let sounds = p.sounds.events.len();
        let hand = |d: &mut Dashboard, id| {
            let actor = &mut d.active.as_deref_mut().unwrap().0.actor.inventory;
            actor.fixture_select(id);
            actor.fixture_hand(id);
        };
        for held in [
            None,
            Some(rifle),
            Some(pistol),
            Some((flask.id, flask.kind)),
        ] {
            hand(&mut d, held.map(|(id, _)| id));
            d.resume_presentation(Some(&mut view), &gestures, None, None, None)
                .unwrap();
            view.wait_for_held_probe();
            view.sample_pose(0, 0.).unwrap();
            assert!(view.check_held_frame(held));
            view.check_restored_outfit(clothes, weapons, [None; 3]);
            if held.is_some() {
                let end = u64::from(view.equip_duration().unwrap());
                assert_eq!(view.held_pose(0).map(|(_, t)| t), [end; 2]);
            }
        }

        // Test a page-backed skin without reading a GPU page. The old hand
        // is still displayed even though the next selection is a weapon.
        let p = &mut d.active.as_deref_mut().unwrap().0;
        for kind in [flask.kind, rifle.1, pistol.1] {
            p.catalog.get_mut(&kind).unwrap().paged = true;
        }
        p.actor.inventory.fixture_select(Some(rifle.0));
        p.actor.inventory.fixture_mut().changing = true;
        d.resume_presentation(Some(&mut view), &gestures, Some(9), Some(3), None)
            .unwrap();
        view.check_restored_outfit(
            clothes,
            weapons,
            [Some(flask.kind), Some(rifle.1), Some(pistol.1)],
        );
        assert_eq!(view.held_pose(0).map(|(_, t)| t), [9; 2]);
        assert_eq!(view.held_pose(1).map(|(_, t)| t), [10; 2]);
        assert_eq!(d.hand_instance(), Some(flask.id));

        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.actor.inventory.fixture_select(Some(flask.id));
        p.actor.inventory.fixture_mut().changing = false;
        p.catalog.get_mut(&flask.kind).unwrap().paged = false;
        for (completion, duration) in [
            (Completion::Transfer, 78),
            (Completion::Drink(Default::default()), 138),
        ] {
            let actor = &mut d.active.as_deref_mut().unwrap().0.actor.inventory;
            actor.fixture_mut().using = Some(Use::new(flask, 20, duration, completion));
            d.resume_presentation(Some(&mut view), &gestures, None, None, Some(17))
                .unwrap();
            assert_eq!(view.equip_duration(), Some(duration));
            assert_eq!(view.held_pose(0).map(|(_, t)| t), [17; 2]);
            view.wait_for_held_probe();
            view.sample_pose(0, 1.).unwrap();
            assert!(view.check_held_frame(Some((flask.id, flask.kind))));
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(p.state, state);
            assert_eq!(p.sounds.events.len(), sounds);
            assert!(p.pickup_gesture && p.message.is_none());
            assert_eq!(p.using.as_ref().unwrap().id(), flask.id);

            // The input clock has finished the action. Its final pose is
            // still sampled until another action changes the held layer.
            let tick = u64::from(duration) + 1 - 17;
            let finished = view.held_vertices(tick);
            let actor = &mut d.active.as_deref_mut().unwrap().0.actor.inventory;
            actor.fixture_mut().using = None;
            d.resume_presentation(Some(&mut view), &gestures, None, None, None)
                .unwrap();
            view.wait_for_held_probe();
            let holding = view.held_vertices(tick);
            for (cam, (left, right)) in finished.iter().zip(&holding).enumerate() {
                assert_eq!(left.len(), right.len());
                let peak = left
                    .iter()
                    .flatten()
                    .zip(right.iter().flatten())
                    .map(|(a, b)| (a - b).abs())
                    .fold(0f32, f32::max);
                println!(
                    "flask end duration={duration}, camera={cam}, vertices={}, peak={peak}",
                    left.len()
                );
                assert!(
                    peak < 1e-5,
                    "duration={duration}, camera={cam}, deviation={peak}"
                );
            }
        }
        let p = &mut d.active.as_deref_mut().unwrap().0;
        // The clip and kind match, but the actor owns a different instance.
        let mut other = flask;
        other.id += 1;
        p.actor.inventory.fixture_mut().using = Some(Use::new(other, 20, 78, Completion::Transfer));
        assert!(
            d.resume_presentation(Some(&mut view), &gestures, None, None, Some(17))
                .is_err()
        );

        let p = &mut d.active.as_deref_mut().unwrap().0;
        p.actor.inventory.fixture_mut().using = None;
        p.actor.inventory.fixture_mut().changing = true;
        assert!(
            d.resume_presentation(Some(&mut view), &gestures, None, Some(12), None)
                .is_err()
        );
    }
}

#[test]
#[ignore = "uses the local hand clips and bindings, without a device"]
fn local_reselect_during_release_matches_reopened_draw_and_the_same_click() {
    use native_engine::{
        Player, Simulator, World,
        inventory::refill::{Attempt, Button, Hit},
        life::{Effect, Life, WaterKind},
        simulation::{PlayerTick, Scene},
    };
    use winit::keyboard::KeyCode::Digit6;
    let sim = Simulator::new(1).unwrap();
    let mut failures = Vec::new();
    for click in [false, true] {
        let (mut d, mut live) = load_with_preview("inventory/inventory.json", 42);
        let mut loaded = held_test_preview();
        let mut gestures = crate::held_actions::bind(d.gesture_rules(), Some(&mut live)).unwrap();
        let mut life = Life::default();
        life.apply(Effect {
            water: -1,
            ..Default::default()
        });
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let mut player = Player::spawn([0.; 3]);
        let panel = &mut d.active.as_deref_mut().unwrap().0;
        panel.set_mode(Mode::Closed);
        let id = panel
            .state
            .items()
            .iter()
            .find(|i| i.kind == 337 && i.place.is_some_and(|p| p.page < 8))
            .unwrap()
            .id;
        let inv = &mut panel.actor.inventory.fixture_mut().state;
        let Attempt::Start(plan) = inv
            .plan_refill(
                id,
                Button::Secondary,
                Some(Hit {
                    distance: 1.,
                    submerged: WaterKind::Clean,
                    reserve: None,
                }),
            )
            .unwrap()
        else {
            panic!("expected a refill")
        };
        plan.commit();
        let mut vision = native_engine::simulation::vision::VisionInput::new(Some(42));
        let mut starts = Vec::new();
        for tick in 1..=48 {
            let p = &mut d.active.as_deref_mut().unwrap().0;
            if matches!(tick, 2 | 30 | 42) {
                assert!(p.select_key(Digit6));
            }
            if click && tick == 42 {
                p.button(Button::Primary, true, &life);
                p.button(Button::Primary, false, &life);
            }
            p.commit_item_input(tick, life.alive(), &player, Default::default());
            let input = PlayerTick {
                lean: None,
                tick,
                input: Default::default(),
                ladder: Default::default(),
                desired: Default::default(),
                direction: Vec3::NEG_Z,
                world: &mut world,
                simulator: &sim,
                scene: Scene::default(),
                attached: false,
            };
            let result = d
                .advance_player(
                    input,
                    &mut player,
                    &mut life,
                    &mut gestures,
                    0.,
                    &mut vision,
                )
                .unwrap();
            d.present_bodies().unwrap();
            let events = result.hands.unwrap();
            if events.action.started {
                starts.push(tick);
            }
            d.present_inventory(tick, events, Some(&mut live)).unwrap();
            live.resolve_pose(
                &result.movement.motion,
                tick,
                result.input.wish_direction,
                0.,
            )
            .unwrap();
            if tick < 42 {
                continue;
            }
            let p = &d.active.as_deref().unwrap().0;
            assert_eq!(p.held(), Some(id));
            let age = p.actor.inventory.equipment_ages(tick, &life).unwrap();
            assert!(age.draw.is_none() && age.release.is_none());
            d.resume_presentation(
                Some(&mut loaded),
                &gestures,
                age.draw,
                age.release,
                age.using,
            )
            .unwrap();
            let a = (live.held_pose(tick), live.arm_weight_at(tick));
            let b = (loaded.held_pose(0), loaded.arm_weight_at(0));
            if a != b {
                failures.push((click, tick, a, b));
            }
            assert_eq!(b.1, 1.);
            assert_eq!(
                b.0.map(|(_, t)| t),
                [if click && tick >= 44 { tick - 44 } else { 28 }; 2]
            );
        }
        assert_eq!(starts, if click { vec![44] } else { vec![] });
    }
    assert!(failures.is_empty(), "{failures:?}");
}
