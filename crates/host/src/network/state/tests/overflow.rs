use super::*;
use native_engine::inventory::{Action, actor::Edit};

pub(super) fn physical(mut p: Value) -> Vec<u8> {
    for def in p["catalog"].as_array_mut().unwrap() {
        def["ground"] =
            json!({"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"height":0.18,"pivot":[0,0,0]});
    }
    serde_json::to_vec(&p).unwrap()
}
pub(super) fn garment(swap: bool) -> Vec<u8> {
    let mut profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3}}}},
            {"definition":{"id":43,"size":[1,1],"storage":{"page":3,"size":[2,2]}},"usable":false},
            {"definition":{"id":44,"size":[1,1],"storage":{"page":3,"size":[1,1]}},"usable":false}],
        "items":[{"id":2,"kind":43,"place":null},
            {"id":1,"kind":42,"place":{"page":3,"cell":[1,1]}},
            {"id":5,"kind":42,"place":{"page":3,"cell":[1,0]}}],
        "shortcuts":[1,null,null,null,null,null,null,null]
    });
    if swap {
        profile["items"].as_array_mut().unwrap().push(json!({
            "id":3,"kind":44,"place":{"page":2,"cell":[0,0]}
        }));
    }
    physical(profile)
}
#[test]
fn both_spilled_items_are_delivered_together_after_a_lost_part_for_remove_and_wear() {
    let sim = Simulator::new(1).unwrap();
    for swap in [false, true] {
        let source = garment(swap);
        let mut r = room(&source, 60);
        let a = Peer::join(&mut r, &source, 0);
        let mut b = Peer::join(&mut r, &source, 1);
        assert!(b.sync(&mut r).changed.is_empty());
        let action = if swap {
            Action::Wear(3)
        } else {
            Action::Remove(2)
        };
        a.play(
            &mut r,
            Command {
                inventory: Some(Edit {
                    revision: 0,
                    action,
                }),
                ..neutral()
            },
        );
        r.step(&sim).unwrap();
        let data = b.parts(&mut r);
        assert_eq!(unpack(&data)["changed"].as_array().unwrap().len(), 2);
        for p in &data[1..] {
            assert_eq!(b.receive(p), Progress::Unchanged);
            assert!(b.m.ground().is_empty());
        }
        let take = pick(&r, 0, 1, GroundAction::Nearby);
        a.play(&mut r, take);
        r.step(&sim).unwrap();
        let recovered = b.pull(&mut r, 0);
        let change = b.installed(&recovered);
        assert_eq!(
            change,
            Applied {
                tick: 1,
                full: false,
                changed: vec![1, 5],
                removed: vec![]
            }
        );
        assert_eq!(b.m.ground().len(), 2);
        assert_eq!(b.sync(&mut r).removed, [1]);
        assert_eq!(b.m.ground().keys().copied().collect::<Vec<_>>(), [5]);
        for p in data {
            assert_eq!(b.receive(&p), Progress::Unchanged);
        }
        assert_eq!(b.m.ground().len(), 1);
    }
}

pub(super) fn meal() -> Vec<u8> {
    physical(json!({
        "schema":1,"hands":{"page":2,"size":[1,1]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[{"definition":{"id":42,"size":[1,1]},"usable":true,"equip_ticks":6,
            "action":{"consume":{"ticks":12,"effect":{"food":3},"reward":{"item":45}}}},
            {"definition":{"id":45,"size":[1,1]},"usable":false}],
        "items":[{"id":1,"kind":42,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[1,null,null,null,null,null,null,null]
    }))
}

#[test]
fn an_empty_container_appears_even_without_a_ground_command() {
    let source = meal();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    assert!(a.sync(&mut r).changed.is_empty());
    assert!(b.sync(&mut r).changed.is_empty());
    for tick in 1..=31 {
        let mut cmd = input(&r, 0);
        if tick == 1 {
            cmd.slot = Some(2);
        }
        if tick == 11 {
            let press = cmd.presses.as_mut().unwrap();
            press.primary = true;
            press.primary_released = true;
        }
        a.play(&mut r, cmd);
        r.step(&sim).unwrap();
        if tick == 20 {
            assert_eq!(r.active().game().snapshot(0).unwrap().using, Some(1));
            assert!(b.sync(&mut r).changed.is_empty());
        }
    }
    for p in [&mut a, &mut b] {
        let change = p.sync(&mut r);
        assert_eq!(
            change,
            Applied {
                tick: 31,
                full: false,
                changed: vec![3],
                removed: vec![]
            }
        );
        assert_eq!(p.m.ground()[&3].pose.kind, 45);
    }
    assert!(a.m.local().unwrap().actor().state.item(1).is_none());
    assert!(b.m.local().unwrap().actor().state.item(2).is_some());
}
