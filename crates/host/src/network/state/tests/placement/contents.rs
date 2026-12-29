use super::*;
use native_engine::{Player, life::WaterKind};

#[test]
fn the_aimed_key_requires_the_same_target_and_differs_from_inventory_reach() {
    let mut profile: Value = serde_json::from_slice(&long_item(1)).unwrap();
    profile["spawns"][0]["position"] = json!([0., Player::spawn([0.; 3]).eye_height() - 0.75, -2.]);
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        for target in [PickupTarget::Aim, PickupTarget::Nearby] {
            let mut r = room(&source, 60);
            let mut a = Peer::join(&mut r, &source, seat);
            a.sync(&mut r);
            let facing = request(&a, 1, target);
            let away = Command {
                yaw: 9000,
                ..facing
            };
            a.play(&mut r, away);
            r.step(&sim).unwrap();
            let update = a.sync(&mut r);
            if target == PickupTarget::Aim {
                assert!(update.removed.is_empty());
                assert_eq!(a.m.local().unwrap().ack, Some((1, 1, false)));
                assert!(a.m.ground().contains_key(&1));
                a.play(&mut r, facing);
                r.step(&sim).unwrap();
                assert_eq!(a.sync(&mut r).removed, [1]);
                assert_eq!(a.m.local().unwrap().ack, Some((2, 1, true)));
            } else {
                assert_eq!(update.removed, [1]);
                assert_eq!(a.m.local().unwrap().ack, Some((1, 1, true)));
            }
            assert_eq!(
                a.m.local()
                    .unwrap()
                    .actor()
                    .state
                    .item(1)
                    .unwrap()
                    .place
                    .unwrap()
                    .cell,
                [0, 0]
            );
            r.finish().unwrap();
        }
    }
}

#[test]
fn a_flask_can_be_drunk_and_returned_while_a_neighbor_misses_the_intermediate_images() {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["items"][0]["quality"] = json!(41);
    profile["items"][0]["fill_percent"] = json!(81);
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 400);
        let mut user = Peer::join(&mut r, &source, seat);
        let mut viewer = Peer::join(&mut r, &source, 1 - seat);
        user.sync(&mut r);
        viewer.sync(&mut r);
        let id = user.m.local().unwrap().actor().state.items()[0].id;
        let release = drop_item(&user, id);
        user.play(&mut r, release);
        r.step(&sim).unwrap();
        viewer.sync(&mut r);
        user.sync(&mut r);
        let first = viewer.m.ground()[&id];
        assert_eq!(
            (
                first.appeared,
                first.pose.water,
                first.pose.quality,
                first.pose.fill_percent
            ),
            (1, WaterKind::Salty, 41, 81)
        );
        let take = request(&user, id, PickupTarget::Nearby);
        user.play(&mut r, take);
        r.step(&sim).unwrap();
        assert_eq!(user.sync(&mut r).removed, [id]);
        assert_eq!(user.m.local().unwrap().actor().selected(), Some(id));
        for tick in 3..=180 {
            let mut cmd = neutral();
            let press = cmd.presses.as_mut().unwrap();
            press.hand = user.m.local().unwrap().actor().held();
            if tick == 35 {
                assert_eq!(press.hand, Some(id));
                press.primary = true;
                press.primary_released = true;
            }
            user.play(&mut r, cmd);
            r.step(&sim).unwrap();
            if matches!(tick, 15 | 34 | 39 | 180) {
                user.sync(&mut r);
            }
        }
        let spent = user.m.local().unwrap().actor().state.item(id).unwrap();
        assert_eq!(
            (spent.water, spent.quality, spent.fill_percent),
            (WaterKind::Empty, 100, 81)
        );
        let release = drop_item(&user, id);
        user.play(&mut r, release);
        r.step(&sim).unwrap();
        assert_eq!(user.sync(&mut r).changed, [id]);
        let parts = viewer.parts(&mut r);
        assert!(!super::super::validation::accepts_copy(
            &mut viewer,
            &parts,
            |d| d["changed"][0]["pose"]["fill_percent"] = json!(80)
        ));
        let delta = viewer.sync(&mut r);
        assert_eq!(delta.changed, [id]);
        assert!(delta.removed.is_empty() && !delta.full);
        let last = viewer.m.ground()[&id];
        assert_eq!(
            (
                last.appeared,
                last.pose.water,
                last.pose.quality,
                last.pose.fill_percent
            ),
            (181, WaterKind::Empty, 100, 81)
        );
        r.finish().unwrap();
    }
}

#[test]
fn missing_images_after_the_drop_do_not_extend_the_time_the_flask_was_carried() {
    use super::super::validation::accepts_copy;

    let mut profile: Value = serde_json::from_slice(&long_item(1)).unwrap();
    profile["spawns"][0]["kind"] = json!(337);
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut accepted = Vec::new();
    for seat in 0..2 {
        for to in [2, 5] {
            for (field, replacement) in [("quality", 40), ("water", 2)] {
                let mut r = room(&source, 60);
                let mut user = Peer::join(&mut r, &source, seat);
                let mut viewer = Peer::join(&mut r, &source, 1 - seat);
                user.sync(&mut r);
                viewer.sync(&mut r);
                let first = viewer.m.ground()[&1].pose;
                let take = request(&user, 1, PickupTarget::Cell(RIGHT));
                user.play(&mut r, take);
                r.step(&sim).unwrap();
                assert_eq!(user.sync(&mut r).removed, [1]);
                let drop = drop_item(&user, 1);
                user.play(&mut r, drop);
                for _ in 2..=to {
                    r.step(&sim).unwrap();
                }
                // The user saw the pickup at 1. The viewer last saw the item
                // on the ground at 0. Both first see the new release at 'to'.
                for (from, peer) in [(0, &mut viewer), (1, &mut user)] {
                    assert_eq!(peer.m.local().unwrap().tick, from);
                    let parts = peer.parts(&mut r);
                    if accepts_copy(peer, &parts, |doc| {
                        let drop = &mut doc["changed"][0];
                        assert_eq!(drop["appeared"], 2);
                        assert_eq!(drop["pose"]["id"], 1);
                        drop["pose"][field] = json!(replacement);
                    }) {
                        accepted.push((seat, from, to, field));
                        continue;
                    }
                    assert_eq!(peer.sync(&mut r).tick, to);
                    let last = peer.m.ground()[&1];
                    assert_eq!(last.appeared, 2);
                    assert_eq!(
                        (last.pose.quality, last.pose.water),
                        (first.quality, first.water)
                    );
                    assert!(peer.m.local().unwrap().actor().state.item(1).is_none());
                }
                r.finish().unwrap();
            }
        }
    }
    assert!(accepted.is_empty(), "accepted {accepted:?}");
}
