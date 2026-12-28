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
