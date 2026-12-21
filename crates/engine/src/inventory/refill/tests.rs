use super::*;
use crate::inventory::{Definition, Grid, Place, Slot};
use crate::life::WaterKind::*;

fn flask(water: WaterKind) -> Inventory {
    let grid = |page| Grid { page, size: [2, 1] };
    Inventory::new(
        grid(2),
        grid(8),
        [Definition {
            id: 21,
            size: [1, 1],
            storage: None,
            slot: Slot::None,
            flask: Some(Flask { clean_water: 35 }),
            initial_state: Default::default(),
        }],
        vec![Item {
            id: 7,
            kind: 21,
            water,
            quality: 49,
            fill_percent: 30,
            place: Some(Place {
                page: 2,
                cell: [0, 0],
                turn: 0,
            }),
        }],
    )
    .unwrap()
}

fn contact(store: &mut Reserve) -> Hit<'_> {
    Hit {
        distance: REACH,
        submerged: Empty,
        reserve: Some(store),
    }
}

#[test]
fn both_endpoints_are_untouched_until_commit_and_quality_is_separate() {
    let mut inv = flask(Salty);
    let mut well = Reserve::new(Store::Object { intact: true }, 5, 1).unwrap();
    let before = inv.clone();
    {
        let Attempt::Start(p) = inv
            .plan_refill(7, Button::Secondary, Some(contact(&mut well)))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(p.action(), Action::Transfer);
        // Missing animation or denied start: discard the plan.
    }
    assert_eq!(inv, before);
    assert_eq!(well.amount(), 1);
    let Attempt::Start(p) = inv
        .plan_refill(7, Button::Secondary, Some(contact(&mut well)))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(p.commit(), Dirty);
    assert_eq!((well.amount(), inv.revision()), (0, 1));
    let item = inv.item(7).unwrap();
    assert_eq!(
        (item.water, item.quality, item.fill_percent),
        (Dirty, 0, 30)
    );
    let Attempt::Start(p) = inv.plan_refill(7, Button::Primary, None).unwrap() else {
        panic!()
    };
    let Action::Drink { saved, effect } = p.action() else {
        panic!()
    };
    assert_eq!((saved, effect.water, effect.immunity), (Dirty, 21, -14));
    assert_eq!(p.commit(), Empty);
    assert_eq!(inv.item(7).unwrap().quality, 100);
    assert!(matches!(
        inv.plan_refill(7, Button::Primary, None),
        Ok(Attempt::Empty)
    ));
    assert_eq!(inv.revision(), 2);
    assert_eq!(inv.consume(7, 21), Err(Reject::InvalidData));
}

#[test]
fn input_priority_distance_and_immutable_submerged_store() {
    let mut inv = flask(Empty);
    let mut tank = Reserve::new(Store::Tank, 5, 2).unwrap();
    for distance in [3.001, -0.01, f32::INFINITY, f32::NAN] {
        let hit = Hit {
            distance,
            ..contact(&mut tank)
        };
        assert!(matches!(
            inv.plan_refill(7, Button::Secondary, Some(hit)),
            Ok(Attempt::Rejected)
        ));
    }
    assert!(matches!(
        inv.plan_refill(7, Button::Primary, Some(contact(&mut tank))),
        Ok(Attempt::Empty)
    ));
    let hit = Hit {
        submerged: Salty,
        ..contact(&mut tank)
    };
    let Attempt::Start(p) = inv.plan_refill(7, Button::Secondary, Some(hit)).unwrap() else {
        panic!()
    };
    assert_eq!(p.commit(), Salty);
    assert_eq!(tank.amount(), 2);
    let Attempt::Start(p) = inv
        .plan_refill(7, Button::Secondary, Some(contact(&mut tank)))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(p.commit(), Clean);
    assert_eq!(tank.amount(), 1);
    let Attempt::Start(p) = inv
        .plan_refill(7, Button::Primary, Some(contact(&mut tank)))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(p.commit(), Empty);
    assert_eq!(tank.amount(), 2);
}

#[test]
fn new_world_instances_are_empty_admin_grants_are_clean_and_contents_survive_pickup() {
    use crate::inventory::Action as Move;
    let mut inv = flask(Dirty);
    let spawn = inv.spawn_ground(0, 21, 49, 100).unwrap();
    assert_eq!(inv.ground_item(spawn).unwrap().water, Empty);
    let grant = inv.give_or_drop(1, 21, 1).unwrap();
    assert_eq!(inv.item(grant.first_id).unwrap().water, Clean);
    inv.apply(inv.revision(), Move::Transfer(7, 8)).unwrap();
    assert!(inv.plan_refill(7, Button::Primary, None).is_err());
    inv.apply(inv.revision(), Move::Pickup(7)).unwrap();
    assert_eq!(inv.item(7).unwrap().water, Dirty);
}

#[test]
fn validate_content_byte_and_reservoir_boundaries() {
    for value in 0..=u8::MAX {
        let decoded = serde_json::from_str::<WaterKind>(&value.to_string());
        assert_eq!(decoded.is_ok(), value <= 3);
        if let Ok(kind) = decoded {
            assert_eq!(kind as u8, value);
        }
    }
    assert!(Reserve::new(Store::Object { intact: true }, 256, 3).is_err());
    assert!(Reserve::new(Store::Barrel, 2, 1).is_err());
    assert!(Reserve::new(Store::Tank, 0, 0).is_err());
    assert!(Reserve::new(Store::Tank, 1, 2).is_err());
}
