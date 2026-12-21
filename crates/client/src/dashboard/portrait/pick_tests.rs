//! Real, local profile. No GPU or window needed.
use super::super::tests::local::load_with_menu;
use super::*;
use crate::character_capture::equipment::picking::Target;
use native_engine::{life::Life, stance::PlayerStance::Stand};
use winit::event::MouseButton::{Left, Right};

fn find(p: &mut Panel, target: Target, index: Option<usize>, wanted: Option<Pick>) -> [f32; 2] {
    for step in 0..32 {
        p.yaw = step as f32 / 32.;
        let view = p.portrait.as_ref().unwrap();
        let cam = camera(p.layout.portrait(), p).unwrap();
        for (i, b) in view.body.hits.iter().enumerate() {
            let (action, center) = b.inspect_sample();
            if action != target || index.is_some_and(|n| i != n) {
                continue;
            }
            if let Some(point) = cam.project(center) {
                let c = point.pixel.to_array();
                if p.on_image(c) && view.pick(p, c) == wanted {
                    return c;
                }
            }
        }
    }
    panic!("no visible centre for {target:?} index {index:?}, wanted {wanted:?}");
}

#[test]
#[ignore = "requires full local NATIVE_INTERACTION_PROFILE with Inspect shapes"]
fn local_inspect_hits_follow_camera_and_only_act_on_click() {
    for name in ["inventory", "normal"] {
        let (mut d, mut preview, _) = load_with_menu(&format!("{name}/inventory.json"), 42);
        d.resize([3440, 1440], 1.);
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 13 && i.place.is_some_and(|s| s.page < 8))
            .unwrap()
            .id;
        p.set_mode(Mode::Inventory);
        p.motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        p.orbit(Some(Stand), 0.25);
        p.actor.inventory.fixture_select(Some(id));
        let life = Life::default();
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        // Keep the test timeline fixed even if the worker has not run yet.
        preview.wait_for_held_probe();
        for tick in 1..=60 {
            preview.sample_pose(tick, 1.).unwrap();
            d.inspect(&preview, tick, Some(Stand), 1. / 60.).unwrap();
        }
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let view = p.portrait.as_ref().unwrap();
        assert!(view.authored);
        assert_eq!(view.body.hits.len(), 11);
        assert_eq!(view.body.equipment[0].0, 13);
        let before = p.state.clone();
        let can = find(p, Target::Item, Some(8), Some(Pick::Dequip));
        p.cursor = Some(can);
        p.mouse(Right, true);
        p.mouse(Right, false);
        p.test_tick();
        assert!(p.context.is_none());
        p.mouse(Left, true);
        p.cursor = Some([440., can[1]]);
        p.mouse(Left, false);
        p.test_tick();
        assert_eq!(p.selected(), Some(id));
        let holster = find(p, Target::Item, Some(9), Some(Pick::Dequip));
        p.cursor = Some(holster);
        p.mouse(Left, true);
        assert_eq!(p.selected(), Some(id));
        p.mouse(Left, false);
        p.test_tick();
        assert_eq!(p.selected(), None);
        assert_eq!(before, p.state);
        let skull = find(p, Target::Block, None, None);
        p.cursor = Some(skull);
        p.mouse(Left, true);
        p.mouse(Left, false);
        p.test_tick();
        assert_eq!(before, p.state);
        for (kind, target) in [
            (1169, Target::Worn(1169)),
            (1185, Target::Worn(1185)),
            (184, Target::Shirt),
            (214, Target::Pants),
        ] {
            let id = p.state.worn().find(|(i, _)| i.kind == kind).unwrap().0.id;
            let c = find(p, target, None, Some(Pick::Remove(id)));
            let revision = p.state.revision();
            p.cursor = Some(c);
            p.mouse(Left, true);
            assert_eq!(revision, p.state.revision());
            p.mouse(Left, false);
            p.test_tick();
            assert_eq!(revision + 1, p.state.revision());
            assert!(p.state.worn().all(|(i, _)| i.id != id));
        }
    }
}
