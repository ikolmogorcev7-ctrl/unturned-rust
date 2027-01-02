//! Generate the variant from the same signed gameplay and presentation profiles.
//! See PERFORMANCE.md for fixture construction. No GPU or audio device required.
use super::*;
use native_engine::life::{Effect, Life};

#[test]
#[ignore = "NATIVE_LARGE_PROFILE points to a 4096-ID variant of NATIVE_INTERACTION_PROFILE"]
fn local_last_catalog_item_uses_its_own_rules_with_or_without_pose_updates() {
    let path = std::env::var("NATIVE_LARGE_PROFILE").unwrap();
    verify(path, 4096, false)
}
#[test]
#[ignore = "NATIVE_PAGED_PROFILE points to the stress profile with independent 3D assets"]
fn local_last_paged_definition_keeps_its_ground_identity_and_action_without_rendering() {
    verify(std::env::var("NATIVE_PAGED_PROFILE").unwrap(), 10183, true);
}
fn verify(path: String, count: usize, paged: bool) {
    let run = |draw: bool| {
        let (mut d, mut preview, _) = local::load_with_menu(&path, 42);
        let mut life = Life::default();
        life.apply(Effect {
            food: -90,
            water: -90,
            ..Default::default()
        });
        let p = &mut d.active.as_deref_mut().unwrap().0;
        assert_eq!(p.catalog.len(), count);
        let kind = *p.catalog.keys().max().unwrap();
        assert_eq!(p.catalog[&kind].art_id(), 13);
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == kind && i.place.is_some_and(|place| place.page < 8))
            .unwrap()
            .id;
        let floor = p.state.ground_items().find(|i| i.kind == kind).unwrap().id;
        p.set_mode(Mode::Closed);
        p.actor.inventory.fixture_select(Some(id));
        assert!(
            d.ground_instances()
                .iter()
                .any(|g| g.id == floor && g.kind == if paged { kind } else { 13 })
        );
        assert_eq!(d.ground_item(floor).unwrap().kind, kind);
        d.step_equipment(draw.then_some(&mut preview), 0, &life)
            .unwrap();
        d.primary_button(true, &life);
        let mut history = vec![];
        for tick in 1..=480 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            d.advance_use(&mut life, tick, false, None, draw.then_some(&mut preview))
                .unwrap();
            if d.using_item() {
                d.primary_button(false, &life);
            }
            d.step_equipment(draw.then_some(&mut preview), tick, &life)
                .unwrap();
            if draw && tick % 3 == 0 {
                preview.sample_pose(tick, 0.5).unwrap();
            }
            let p = &d.active.as_deref().unwrap().0;
            history.push((
                p.state.item(id).map(|i| i.kind),
                p.held(),
                d.using_item(),
                life.vitals(),
            ));
        }
        assert!(history.iter().any(|entry| entry.2));
        assert_eq!(history.last().unwrap().0, None);
        assert!(life.vitals().food > 10);
        history
    };
    assert_eq!(run(false), run(true));
}
