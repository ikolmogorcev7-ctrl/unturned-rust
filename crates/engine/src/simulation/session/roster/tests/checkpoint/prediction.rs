use super::*;
use crate::{
    life::Effect,
    simulation::{MotionInput, PredictedMotion},
};

fn sample(cmd: Command) -> Option<MotionInput> {
    MotionInput::from_command(cmd).unwrap()
}

fn movement(r: &Roster, rules: &Scenario) -> PredictedMotion {
    let v = r.observation(ids(2)[0]).unwrap();
    let local = v.personal.install(rules).unwrap();
    local.motion()
}

fn explicit() -> Command {
    Command {
        presses: Some(Presses::default()),
        ..Command::default()
    }
}

#[test]
fn healing_or_energy_can_enable_a_jump_only_after_confirming_the_consumption() {
    // Synthetic 6 / 12 tick definitions. Only the relevant effects come
    // from Splint.dat (96, heal bones) and Canned_Soda.dat (465, energy 25).
    let sim = Simulator::new(1).unwrap();
    for kind in [96, 465] {
        let effect = if kind == 96 {
            json!({"broken":false})
        } else {
            json!({"energy":25})
        };
        let rules = scenario(json!({
            "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[{"definition":{"id":kind,"size":[1,1]},"usable":true,
                "equip_ticks":6,"action":{"consume":{"ticks":12,"effect":effect}}}],
            "items":[{"kind":kind,"id":1,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[1,null,null,null,null,null,null,null],"spawns":[]
        }));
        let mut r = identified(&rules, 2);
        r.game.life.apply(if kind == 96 {
            Effect {
                broken: Some(true),
                ..Default::default()
            }
        } else {
            Effect {
                stamina: -91,
                ..Default::default()
            }
        });
        for tick in 1..=28 {
            let mut cmd = Command {
                slot: (tick == 1).then_some(2),
                ..explicit()
            };
            let edges = cmd.presses.as_mut().unwrap();
            edges.hand = r.snapshot(0).unwrap().held;
            if tick == 11 {
                edges.primary = true;
                edges.primary_released = true;
            }
            r.step(&sim, tick, &[cmd, explicit()]).unwrap();
            assert_eq!(r.snapshot(0).unwrap().using, (tick >= 15).then_some(1));
        }
        let mut pose = movement(&r, &rules);
        let before = bytes(&r);
        let jump = Command {
            jump: true,
            ..explicit()
        };
        let base = crate::Obstacles::default();
        pose.advance(29, sample(jump), &base, None, None).unwrap();
        assert_eq!(pose.tick(), 29);
        assert!(pose.waiting_for_inventory());
        assert_eq!(pose.player().position[1], 0.);
        assert!(pose.advance(30, sample(jump), &base, None, None).is_err());
        assert_eq!(pose.tick(), 29);
        assert_eq!(before, bytes(&r));
        r.step(&sim, 29, &[jump, explicit()]).unwrap();
        let finished = r.snapshot(0).unwrap();
        assert_eq!(finished.using, None);
        assert_eq!(finished.position[1], 0.);
        assert_eq!(finished.position, pose.player().position);
        assert!(!finished.vitals.broken);
        assert_eq!(finished.vitals.stamina, if kind == 96 { 100 } else { 34 });
        assert!(r.game.actor.state.item(1).is_none());
        assert!(r.others[0].actor.state.item(2).is_some());
        // Consume is not performed by prediction. Only this confirmed
        // replacement supplies the healed leg or the restored stamina.
        let mut corrected = movement(&r, &rules);
        assert!(!corrected.waiting_for_inventory());
        let before = bytes(&r);
        corrected
            .advance(30, sample(jump), &base, None, None)
            .unwrap();
        assert_eq!(bytes(&r), before);
        r.step(&sim, 30, &[jump, explicit()]).unwrap();
        assert!(corrected.player().position[1] > 0.);
        assert_eq!(corrected.player().position, r.game.player.position);
        assert_eq!(corrected.player().velocity, r.game.player.velocity);
        assert_eq!(corrected.life(), &r.game.life);
        assert_eq!(
            r.snapshot(0).unwrap().vitals.stamina,
            finished.vitals.stamina - 10
        );
        println!(
            "kind {kind}: consumed on 29, jump on 30, stamina {}",
            corrected.life().vitals().stamina
        );
    }
}

#[test]
fn a_respawn_waits_for_the_host_and_skips_one_ladder_turn_only() {
    let rules = scenario(json!({
        "schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],"spawns":[],
        "geometry":{"spawn":[0.,0.,0.65],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]}
    }));
    let sim = Simulator::new(1).unwrap();
    let mut group = identified(&rules, 2);
    let enter = Command {
        respawn: true,
        ..Command::default()
    };
    let map = rules.geometry().unwrap().clone().build().unwrap();
    group.game.life.damage(100, false);
    let mut predicted = movement(&group, &rules);
    assert!(!predicted.life().alive());
    assert_eq!(sample(enter), None);
    predicted
        .advance(1, None, &map.boxes, Some(&map), None)
        .unwrap();
    assert!(!predicted.life().alive() && !predicted.player().is_climbing());
    group.step(&sim, 1, &[enter, explicit()]).unwrap();
    assert!(group.game.life.alive() && !group.game.player.is_climbing());
    let mut respawn = movement(&group, &rules);
    respawn
        .advance(2, None, &map.boxes, Some(&map), None)
        .unwrap();
    let gap = group.connected_input(0, None).unwrap();
    group.step(&sim, 2, &[gap, explicit()]).unwrap();
    assert!(respawn.player().is_climbing() && group.game.player.is_climbing());
    assert_eq!(respawn.player().position, group.game.player.position);
    assert_eq!(respawn.life(), &group.game.life);
}
