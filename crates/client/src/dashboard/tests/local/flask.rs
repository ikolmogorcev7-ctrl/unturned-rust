use super::*;
use native_engine::{
    Aabb,
    collision::StaticTriangleScene,
    ground::DropWorld,
    life::{Effect, Life, WaterKind},
    terrain::HeightField,
};

#[test]
#[ignore = "local CONTENT-054 cases, action profile, and matching Tutorial scene"]
fn local_flask_tutorial_rays_fill_silent_drink_once_and_keep_equipped() {
    let source = std::fs::read(std::env::var_os("NATIVE_REFILL_CASES").unwrap()).unwrap();
    assert_eq!(
        native_assets::source::sha256(&source),
        "7f46033f0d23403239414179f93247a9a416fb6d337affbf2f76d520df255830"
    );
    let reference: serde_json::Value = serde_json::from_slice(&source).unwrap();
    let bytes = std::fs::read(std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap()).unwrap();
    let cache = native_assets::cache::SceneCache::from_json(&bytes).unwrap();
    let boxes: Vec<_> = cache
        .box_colliders
        .iter()
        .map(|b| Aabb {
            min: b[0],
            max: b[1],
        })
        .collect();
    let t = cache.terrain;
    let field = HeightField::new(t.origin, t.spacing, t.dimensions, t.heights).unwrap();
    let triangles = StaticTriangleScene::new(cache.triangle_colliders).unwrap();
    let world = DropWorld {
        boxes: &boxes,
        terrain: Some(&field),
        triangles: Some(&triangles),
    };
    for (profile, with_cursor) in [
        ("inventory/inventory.json", false),
        ("normal/inventory.json", false),
        ("inventory/inventory.json", true),
    ] {
        let (mut d, mut preview) = load_with_preview(profile, 42);
        d.verify_map(Some(&bytes)).unwrap();
        let p = &mut d.active.as_deref_mut().unwrap().0;
        let rays = reference["tutorial"]["rays"].as_array().unwrap();
        assert_eq!(rays.len(), 8);
        let mut shallow = None;
        let mut miss = None;
        for r in rays {
            let vec3 =
                |key: &str| Vec3::from_array(serde_json::from_value(r[key].clone()).unwrap());
            let aim = Aim {
                world,
                origin: vec3("aim_native"),
                direction: vec3("direction_native"),
            };
            let hit = aim.hit(&p.ground.as_ref().unwrap().waters);
            if let Some(distance) = r["hit"]["distance"].as_f64() {
                let hit = hit.unwrap_or_else(|| panic!("missed {}", r["key"]));
                assert!(
                    (f64::from(hit.distance) - distance).abs() < 0.0001,
                    "{}: {} vs {distance}",
                    r["key"],
                    hit.distance
                );
                assert_eq!(
                    hit.submerged as u8,
                    r["empty_secondary"].as_u64().unwrap_or(0) as u8
                );
            } else {
                assert!(hit.is_none(), "{}", r["key"]);
                miss = Some(aim);
            }
            if r["key"] == "shallow" {
                shallow = Some(aim);
            }
        }
        let mut life = Life::default();
        life.apply(Effect {
            water: -1,
            ..Default::default()
        });
        let id = p
            .state
            .items()
            .iter()
            .find(|i| i.kind == 337 && i.place.is_some_and(|s| s.page < 8))
            .unwrap()
            .id;
        p.set_mode(Mode::Closed);
        p.quick.selected = Some(id);
        d.sync_equipment(&mut preview, 0, &life).unwrap();
        assert_eq!(preview.equip_duration(), Some(28));
        d.secondary_button(true, &life);
        let mut starts = Vec::new();
        let mut previous = 0;
        let mut drinking = false;
        let mut opened = false;
        for tick in 1..=310 {
            life.begin_tick(Default::default(), Default::default());
            life.finish_tick(false, false, None);
            let f = life.input_frame();
            let aim = if f < 9 {
                miss.unwrap()
            } else {
                shallow.unwrap()
            };
            d.advance_use(&mut life, tick, false, Some(aim), Some(&mut preview))
                .unwrap();
            d.sync_equipment(&mut preview, tick, &life).unwrap();
            preview.sample_pose(tick, 0.5).unwrap();
            let p = &d.active.as_deref().unwrap().0;
            let item = p.state.item(id).unwrap();
            assert_eq!(p.quick.selected, Some(id));
            assert_eq!(p.in_hand, Some(id));
            assert_eq!(
                item.water,
                if (9..27).contains(&f) {
                    WaterKind::Salty
                } else {
                    WaterKind::Empty
                },
                "frame {f}"
            );
            assert_eq!(p.message.as_ref().unwrap().text, refill::label(item.water));
            if f >= 9 {
                assert_eq!(item.quality, 100);
            }
            let v = life.vitals();
            assert_eq!(
                (v.water, v.immunity),
                if f < 56 { (99, 100) } else { (100, 74) },
                "frame {f}"
            );
            let sounds = p
                .sounds
                .events
                .iter()
                .filter(|e| e.cue == Cue::Use { fixed_pitch: false })
                .count();
            assert_eq!(sounds, usize::from(f >= 27));
            assert_eq!(
                d.using_item(),
                (9..26).contains(&f) || (27..56).contains(&f),
                "frame {f}"
            );
            if previous != f && d.using_item() && (f == 9 || f == 27) {
                starts.push(f);
            }
            previous = f;
            if with_cursor && !opened && f == 8 {
                // Secondary has already sampled a retry after missing.
                assert!(d.active.as_deref_mut().unwrap().0.open_key(KeyG));
                d.primary.release_latches();
                opened = true;
            }
            if f == 26 && !drinking {
                d.secondary_button(false, &life);
                if with_cursor {
                    d.active.as_deref_mut().unwrap().0.key(KeyG, None, false);
                    assert!(!d.open());
                    d.resume_buttons(&life);
                }
                d.primary_button(true, &life);
                if with_cursor {
                    assert!(d.active.as_deref_mut().unwrap().0.open_key(KeyG));
                    d.primary.release_latches();
                }
                drinking = true;
            }
            if f == 27 {
                d.primary_button(false, &life);
            }
        }
        assert_eq!(starts, [9, 27]);
    }
}
