//! Probe the regular panel with the temporary catalog used by imported_save.
#[path = "../../../../tests/imported_save/extended_inventory.rs"]
mod fixture;
use super::*;
use native_engine::{
    Player, Simulator, World,
    ground::DropWorld,
    life::Life,
    simulation::{PlayerTick, Scene},
};
use winit::keyboard::KeyCode;

#[test]
#[ignore = "requires NATIVE_INTERACTION_PROFILE with the tutorial inventory"]
fn local_extended_definition_is_preserved_through_drop_and_pickup() {
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let path = fixture::extend(&root, dir.path());
    let (mut dashboard, mut preview) = load_with_preview(path.to_str().unwrap(), 42);
    let mut gestures =
        crate::held_actions::bind(dashboard.gesture_rules(), Some(&mut preview)).unwrap();
    let map = dashboard.geometry.take().unwrap().build().unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut world = World::demo(42, 0);
    world.obstacles = map.boxes.clone();
    let mut player = Player::spawn_on_terrain(map.spawn, &map.terrain);
    let mut life = Life::default();
    let mut vision = crate::vision::VisionInput::new(Some(42));
    let sight = DropWorld {
        boxes: &map.boxes,
        terrain: Some(&map.terrain),
        triangles: Some(&map.triangles),
    };
    dashboard.initialize_ground(&player, sight).unwrap();
    let panel = &mut dashboard.active.as_deref_mut().unwrap().0;
    panel.set_mode(Mode::Closed);
    assert!(panel.state.item(21).is_none());
    assert!(panel.open_key(KeyCode::Enter));
    panel.chat.append("/i 61089");
    panel.key(KeyCode::Enter, None, false);
    assert!(panel.state.item(21).is_none());
    let count = dashboard.drops().count();
    let mut original = None;
    for tick in 1..=92 {
        if tick == 90 {
            dashboard
                .active
                .as_deref_mut()
                .unwrap()
                .0
                .set_mode(Mode::Inventory);
            dashboard.project_nearby(&player, sight).unwrap();
        }
        let panel = &mut dashboard.active.as_deref_mut().unwrap().0;
        if tick == 2 || tick == 90 {
            let item = panel.state.item(21).unwrap();
            assert_eq!(item.kind, 61089);
            assert_eq!(item.place.unwrap().page == 8, tick == 90);
            panel.apply(panel.state.revision(), panel.quick_transfer(21));
        }
        assert_eq!(
            panel.commit_item_input(tick, true, &player, sight),
            matches!(tick, 1 | 2 | 90)
        );
        let input = PlayerTick {
            lean: None,
            tick,
            input: Default::default(),
            ladder: Default::default(),
            desired: Default::default(),
            direction: Vec3::NEG_Z,
            world: &mut world,
            simulator: &sim,
            attached: false,
            scene: Scene {
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
                ladders: &map.ladders,
                ..Default::default()
            },
        };
        dashboard
            .advance_player(
                input,
                &mut player,
                &mut life,
                &mut gestures,
                0.,
                &mut vision,
            )
            .unwrap();
        dashboard.present_bodies().unwrap();
        let bag = &dashboard.active.as_deref().unwrap().0.state;
        let item = bag.item(21).or_else(|| bag.ground_item(21)).unwrap();
        let identity = (
            item.id,
            item.kind,
            item.quality,
            item.fill_percent,
            item.water,
        );
        if tick == 1 {
            assert_eq!(
                (item.kind, item.quality, item.fill_percent),
                (61089, 100, 100)
            );
            original = Some(identity);
        }
        assert_eq!(Some(identity), original);
        let dropped = (2..90).contains(&tick);
        assert_eq!(dashboard.ground_item(21).is_some(), dropped, "at {tick}");
        assert_eq!(dashboard.drops().count(), count + usize::from(dropped));
        assert_eq!(dashboard.drop_body(21).is_some(), dropped);
        let art = dashboard
            .ground_instances()
            .iter()
            .filter(|i| i.id == 21)
            .map(|i| i.kind)
            .collect::<Vec<_>>();
        assert_eq!(art, if dropped { vec![69] } else { vec![] });
    }
}
