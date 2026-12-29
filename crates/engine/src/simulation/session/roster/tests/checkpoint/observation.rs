use super::*;
use crate::simulation::{LocalSeat, Personal, VisibleItem};

fn read_view(
    game: &Roster,
    seat: usize,
    scenario: &Scenario,
) -> (LocalSeat, BTreeMap<ItemId, VisibleItem>) {
    let before = bytes(game);
    let id = game.player_ids().unwrap()[seat];
    let obs = game.observation(id).unwrap();
    let data = serde_json::to_vec(&obs.personal).unwrap();
    let local = serde_json::from_slice::<Personal>(&data)
        .unwrap()
        .install(scenario)
        .unwrap();
    assert_eq!(local.tick, game.tick());
    assert_eq!(local.id, id);
    let original = game.snapshot(seat).unwrap();
    assert_eq!(local.player.position, original.position);
    assert_eq!(local.life.vitals(), original.vitals);
    assert_eq!(local.actor().held(), original.held);
    assert_eq!(local.actor().state.gameplay_revision(), original.revision);
    assert_eq!(
        local.view().yaw,
        game.missing_input(seat, MissingInput::Gap).unwrap().yaw
    );
    local.check_ground(&obs.ground).unwrap();
    for (&id, sample) in &obs.ground {
        let body = sample.body(scenario.rules()).unwrap();
        let original = game.game.loose.bodies.get(id).unwrap();
        assert_eq!(body.base, original.base);
        assert_eq!(body.anchor, original.anchor);
        assert_eq!(body.published_center(), original.published_center());
    }
    assert_eq!(before, bytes(game));
    (local, obs.ground)
}

fn map_across_seam(mut source: Value) -> Scenario {
    // The small demo floor would clamp the second player back to the first region.
    source["geometry"] = json!({"spawn":[0.,0.,0.],
        "terrain":{"origin":[-64.,-64.],"spacing":64.,"dimensions":[7,3],"heights":vec![0.;21]},
        "box_colliders":[],"triangle_colliders":[],"ladders":[]});
    Scenario::load_detailed(&serde_json::to_vec(&source).unwrap()).unwrap()
}

#[test]
fn the_two_sides_of_a_seam_follow_the_moving_center_then_pick_up_once() {
    let scenario = map_across_seam(json!({
        "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,
          "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "items":[{"id":1,"kind":13,"place":{"page":2,"cell":[0,0]}}],
        "shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[{"kind":13,"position":[127.9,0.,0.],"yaw":0.,"quality":80,"fill_percent":100}]
    }));
    let sim = Simulator::new(1).unwrap();
    let mut group = identified(&scenario, 2);
    group.game.player = Player::spawn([-1., 0., 0.]);
    group.others[0].player = Player::spawn([256., 0., 0.]);
    let neutral = [Command::default(); 2];
    group.step(&sim, 1, &neutral).unwrap();
    // Isolate translation: give the existing free-falling body a lateral
    // velocity in the fixture. The real physics step updates the index.
    let mut copy: Value = serde_json::from_slice(&bytes(&group)).unwrap();
    let velocity = &mut copy["game"]["physics"]["active"][0]["fall"]["velocity"];
    assert_eq!(velocity[0], json!(0.0));
    velocity[0] = json!(12.);
    let mut r = serde_json::from_value::<RosterSave>(copy)
        .unwrap()
        .restore(&scenario)
        .unwrap();
    let (a, left) = read_view(&r, 0, &scenario);
    let (b, right) = read_view(&r, 1, &scenario);
    assert!(a.peers.is_empty() && b.peers.is_empty());
    assert_eq!(left.keys().copied().collect::<Vec<_>>(), [2]);
    assert!(right.is_empty());
    assert_ne!(left[&2].anchor, left[&2].pose.base);
    let before = r.game.loose.bodies.get(2).unwrap().published_center();
    assert!((before[0] - 127.9).abs() < 0.001);
    r.step(&sim, 2, &neutral).unwrap();
    let after = r.game.loose.bodies.get(2).unwrap().published_center();
    assert!((after[0] - 128.1).abs() < 0.005);
    assert!(read_view(&r, 0, &scenario).1.is_empty());
    let right = read_view(&r, 1, &scenario).1;
    assert_eq!(right.keys().copied().collect::<Vec<_>>(), [2]);
    assert_eq!(left[&2].anchor, right[&2].anchor);
    assert!(right[&2].anchor[0] < 128.);
    assert_eq!(read_view(&resume(&r, &scenario), 1, &scenario).1, right);
    r.game.player = Player::spawn([127., 0., 0.]);
    assert_eq!(read_view(&r, 0, &scenario).1, right);
    let pick = Command {
        ground: Some(GroundRequest {
            id: 2,
            revision: r.snapshot(0).unwrap().revision,
            action: GroundAction::Nearby,
        }),
        ..Command::default()
    };
    r.step(&sim, 3, &[pick, neutral[1]]).unwrap();
    for seat in 0..2 {
        let (p, bodies) = read_view(&r, seat, &scenario);
        assert!(bodies.is_empty());
        assert_eq!(p.actor().state.item(2).is_some(), seat == 0);
    }
    let restored = resume(&r, &scenario);
    assert_eq!(read_view(&restored, 0, &scenario).0.ack, Some((3, 2, true)));
}

#[test]
fn observation_has_no_global_loot_or_other_players_private_fields() {
    let scene = scenario_at(vec![
        [0., 0., 0.],
        [256., 0., 0.],
        [-128.1, 0., 0.],
        [127., 0., -127.],
    ]);
    let mut game = identified(&scene, MAX_PLAYERS);
    let ids = ids(MAX_PLAYERS);
    assert!(game.observation(PlayerId::new(1).unwrap()).is_err());
    let sim = Simulator::new(2).unwrap();
    let cmds = [Command {
        yaw: 777,
        presses: Some(Presses::default()),
        ..Default::default()
    }; MAX_PLAYERS];
    game.step(&sim, 1, &cmds).unwrap();
    for (i, &id) in ids.iter().enumerate() {
        let (seat, items) = read_view(&game, i, &scene);
        assert_eq!(seat.peers.len(), MAX_PLAYERS - 1);
        assert_eq!(items.keys().copied().collect::<Vec<_>>(), [2, 5]);
        assert_eq!(seat.actor().state.items().len(), 1);
        let wire = serde_json::to_value(game.observation(id).unwrap().personal).unwrap();
        assert_eq!(wire["kit"]["distant"], json!([]));
        assert_eq!(wire["kit"]["items"].as_array().unwrap().len(), 1);
        for peer in wire["peers"].as_array().unwrap() {
            assert_ne!(peer["id"], json!(id));
            assert_eq!(peer["yaw"], 777);
            let mut keys = peer
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>();
            keys.sort_unstable();
            assert_eq!(
                keys,
                [
                    "alive",
                    "climbing",
                    "feet",
                    "gesture",
                    "held_kind",
                    "id",
                    "lean",
                    "pitch",
                    "stance",
                    "velocity",
                    "yaw"
                ]
            );
        }
    }
}

#[test]
fn a_visible_body_can_start_above_the_highest_feet_but_not_above_the_world_envelope() {
    let scenario = scenario_at(vec![[1., crate::POSITION_LIMITS[1], 1.]]);
    let r = identified(&scenario, 2);
    let (seat, ground) = read_view(&r, 0, &scenario);
    assert!(ground[&2].pose.base[1] > crate::POSITION_LIMITS[1]);
    for corrupt in 0..7 {
        let mut subset = ground.clone();
        let item = subset.get_mut(&2).unwrap();
        match corrupt {
            0 => item.pose.base[1] = 1e6,
            1 => item.pose.base[1] = -1e6,
            2 => item.anchor[1] = 1e6,
            3 => item.pose.rotation = [0.; 4],
            4 => item.pose.base[0] = 256.,
            5 => item.pose.id = 999,
            _ => {
                let mut dup = subset.remove(&2).unwrap();
                dup.pose.id = 1;
                subset.insert(1, dup);
            }
        }
        assert!(seat.check_ground(&subset).is_err(), "{corrupt}");
    }
    let source = serde_json::to_value(r.observation(ids(2)[0]).unwrap().personal).unwrap();
    for corrupt in 0..6 {
        let mut copy = source.clone();
        let peer = &mut copy["peers"][0];
        match corrupt {
            0 => peer["feet"][1] = json!(1e6),
            1 => peer["velocity"][0] = json!(101.),
            2 => peer["held_kind"] = json!(13),
            3 => peer["feet"][0] = json!(256.),
            4 => peer["id"] = json!(ids(2)[0]),
            _ => peer["gesture"] = json!(1),
        }
        assert!(
            serde_json::from_value::<Personal>(copy)
                .unwrap()
                .install(&scenario)
                .is_err(),
            "{corrupt}"
        );
    }
}

#[test]
fn dense_observation_skips_the_personal_scan_for_each_visible_instance() {
    use crate::inventory::restore_work as work;
    let items = (0..256)
        .map(|k| {
            json!({"id":k+1,"kind":13,
        "place":{"page":2,"cell":[k%16,k/16]}})
        })
        .collect::<Vec<_>>();
    let spawns = vec![
        json!({"kind":13,"position":[64.,0.,32.],"yaw":0.,"quality":80,"fill_percent":100});
        10_000
    ];
    let scene = scenario(json!({
        "schema":1,"hands":{"page":2,"size":[16,16]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
        "items":items,"shortcuts":[null,null,null,null,null,null,null,null],"spawns":spawns
    }));
    let group = identified(&scene, 2);
    for id in ids(2) {
        work::take();
        let image = group.observation(id).unwrap();
        let encoded = work::take();
        let local = image.personal.install(&scene).unwrap();
        assert_eq!(local.actor().state.items().len(), 256);
        assert_eq!(image.ground.len(), 10_000);
        work::take();
        local.check_ground(&image.ground).unwrap();
        let decoded = work::take();
        println!(
            "visible 10000, carried 256, linear item comparisons before/after install {} / {}",
            encoded[work::ITEM],
            decoded[work::ITEM]
        );
        assert_eq!((encoded[work::ITEM], decoded[work::ITEM]), (0, 0));
    }
}

#[test]
fn each_player_sees_only_centers_on_their_own_side_of_an_offset_pivot() {
    let ground = |x: f32| json!({"half":[0.05,0.05,0.05],"center":[x,0.,0.],"height":0.18,"pivot":[0.,0.,0.]});
    let source = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,"ground":ground(-0.25)},
            {"definition":{"id":14,"size":[1,1]},"usable":false,"ground":ground(0.25)}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[{"kind":13,"position":[128.05,4.,1.],"yaw":0.,"quality":80,"fill_percent":90},
            {"kind":14,"position":[127.95,4.,1.],"yaw":0.,"quality":42,"fill_percent":32}]
    });
    let scenario = map_across_seam(source);
    let mut group = identified(&scenario, 2);
    group.game.player = Player::spawn([-1., 0., 0.]);
    group.others[0].player = Player::spawn([256., 0., 0.]);
    let sim = Simulator::new(1).unwrap();
    for tick in 0..=2 {
        if tick > 0 {
            group.step(&sim, tick, &[Command::default(); 2]).unwrap();
        }
        for i in 0..2 {
            let (_, ground) = read_view(&group, i, &scenario);
            assert_eq!(ground.keys().copied().collect::<Vec<_>>(), [1 + i as u32]);
            let sample = ground.values().next().unwrap();
            assert_eq!(sample.anchor[0] > 128., i == 0);
            let center = sample.body(scenario.rules()).unwrap().published_center();
            assert_eq!(center[0] < 128., i == 0);
        }
        group = resume(&group, &scenario);
    }
}
