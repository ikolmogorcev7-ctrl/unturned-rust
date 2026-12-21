//! The input side consumes a release on the same boundary as the host.
//! No window or render frame is needed to exercise the real pending slot.
use super::*;
use native_engine::{
    Simulator, World,
    ground::{GroundAction, GroundRequest},
    inventory::actor::Scenario,
    simulation::{Command, Scene as HostScene, Session},
};
use serde_json::json;

fn exercise(ladder: bool) {
    let mut profile = json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":11,
            "action":{"consume":{"ticks":60,"effect":{"food":55}}},
            "ground":{"half":[0.36,0.36,0.36],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.36}}],
        "loot_seed":7,
        "shortcuts":[1,null,null,null,null,null,null,null],
        "items":[{"kind":13,"id":1,"place":{"page":2,"cell":[0,0]}}],
        "spawns":[]
    });
    if !ladder {
        profile["spawns"] =
            json!([{"kind":13,"position":[0.,0.,-2.],"yaw":0.,"quality":47,"fill_percent":62}]);
    }
    let rules = Scenario::load_detailed(&serde_json::to_vec(&profile).unwrap()).unwrap();
    let game = || {
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        Session::new(world, &rules).unwrap()
    };
    let (mut local, mut host) = (game(), game());
    let sim = Simulator::new(1).unwrap();
    let terrain = HeightField::new([-5.; 2], 1., [11; 2], vec![0.; 121]).unwrap();
    let triangles = StaticTriangleScene::new(vec![]).unwrap();
    let ladders = [LadderVolume::new(
        [0., 2., -3.],
        [0., 2., -3.],
        [0.575, 0.075, 2.],
        [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
    )
    .unwrap()];
    let scene = HostScene {
        terrain: Some(&terrain),
        triangles: Some(&triangles),
        ladders: &ladders,
        ..Default::default()
    };
    let mut interaction = Interaction::default();
    let mut started = false;
    for tick in 1..=121 {
        let base = Command {
            slot: (tick == 1).then_some(2),
            primary: tick == 30,
            pitch: if ladder { 0 } else { -3100 },
            ..Default::default()
        };
        let busy = local.actor().using.is_some();
        let release = matches!(tick, 35 | 120);
        let mut direct = base;
        if release {
            assert!(started);
            assert_eq!(busy, tick == 35);
            interaction.focus = Some(if ladder {
                direct.ladder_target = Some(0);
                Choice::Ladder(Focus {
                    view: InteractionRay::from_player(&Player::spawn([0.; 3]), Vec3::NEG_Z, false),
                    index: 0,
                })
            } else {
                let item = local.actor().state.ground_item(2).unwrap();
                direct.ground = Some(GroundRequest {
                    id: item.id,
                    revision: host.snapshot().revision,
                    action: GroundAction::Pick,
                });
                Choice::Item { item }
            });
            let now = native_engine::simulation::clock::deadline(tick);
            interaction.key_at(true, now);
            interaction.key_at(false, now);
        }
        let mut window = base;
        match interaction.take_at_tick(true, busy) {
            Some(Choice::Item { item }) => {
                window.ground = Some(GroundRequest {
                    id: item.id,
                    revision: local.snapshot().revision,
                    action: GroundAction::Pick,
                })
            }
            Some(Choice::Ladder(focus)) => window.ladder_target = Some(focus.index as u16),
            None => {}
        }
        let expected = host.step(&sim, tick, direct, &scene).unwrap();
        let actual = local.step(&sim, tick, window, &scene).unwrap();
        started |= expected.started;
        if tick == 35 && !ladder {
            assert!(matches!(
                expected.inventory,
                Some(Err(native_engine::inventory::Reject::InvalidData))
            ));
        }
        let picked = tick == 120 && !ladder;
        assert_eq!(actual.pickup.is_some(), picked, "pickup on tick {tick}");
        assert_eq!(expected.pickup.is_some(), picked);
        let mut a = local.snapshot();
        let mut b = host.snapshot();
        // Only the wire side receives an acknowledgement for a refused pick.
        if !ladder && (35..120).contains(&tick) {
            assert_eq!(
                b.ground.as_mut().unwrap().last_request.take(),
                Some((35, 2, false))
            );
            assert_eq!(a.ground.as_mut().unwrap().last_request.take(), None);
        }
        assert_eq!(a, b, "release on tick {tick}");
        if tick <= 120 {
            assert_eq!(local.snapshot().climbing, ladder && tick == 120);
        }
    }
}

#[test]
fn busy_item_release_does_not_wait_for_idle_hands() {
    exercise(false);
}

#[test]
fn busy_ladder_release_does_not_wait_for_idle_hands() {
    exercise(true);
}
