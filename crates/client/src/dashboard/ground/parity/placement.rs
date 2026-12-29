use super::*;

fn crowded(n: u32) -> Panel {
    let y = Player::spawn([0.; 3]).eye_height() - 0.75;
    let items: Vec<_> = (0..n)
        .map(|i| {
            json!({
                "kind":22,"id":i+1,"place":{"page":2,"cell":[i%16,i/16]}
            })
        })
        .collect();
    let (_, mut p, _) = from_ground_profile(json!({
        "schema":1,"hands":{"page":2,"size":[16,16]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"shortcuts":[null,null,null,null,null,null,null,null],"items":items,
        "spawns":[{"kind":22,"fill_percent":37,"quality":41,"yaw":0.,"position":[0.,y,-2.]}]
    }));
    p.initialize_ground(&Player::spawn([0.; 3]), DropWorld::default())
        .unwrap();
    p
}

#[test]
fn the_aimed_key_and_ground_drag_preview_agree_on_the_last_available_entry() {
    let player = Player::spawn([0.; 3]);
    let world = DropWorld::default();
    let life = Life::default();
    for n in [199, 200] {
        let mut p = crowded(n);
        let id = n + 1;
        p.set_mode(Mode::Inventory);
        show_nearby(&mut p);
        let cell = Place {
            page: 2,
            cell: [15, 15],
            turn: 1,
        };
        let item = p.state.ground_item(id).unwrap();
        assert_eq!(p.state.item(id), Some(item));
        let before = p.state.clone();
        let initial = p.state.revision();
        let preview = p.state.drag_action(id, cell).is_ok();
        p.set_mode(Mode::Closed);
        let view = ItemView::aimed(
            &player,
            native_engine::simulation::TurnInput::looking(0., 0.).aiming(&life, None, None, world),
            &[],
            world,
        );
        p.pick_at_tick(item, view);
        let picked = p.state.ground_item(id).is_none();
        assert_eq!((preview, picked), (n == 199, n == 199), "at {n} entries");
        if n == 199 {
            assert_eq!(p.state.revision(), initial + 1);
            assert_eq!(p.state.item(id).unwrap().place.unwrap().cell, [7, 12]);
            assert!(p.state.ground_item(id).is_none());
        } else {
            assert_eq!(p.state, before);
            assert_eq!(p.state.ground_item(id), Some(item));
        }
    }
}
