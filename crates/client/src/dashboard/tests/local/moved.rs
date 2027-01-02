//! Actual hand clips in both camera tracks. The 48-tick secondary uses
//! unmodified imported rules. The 28-tick control is an inert test item
//! which borrows the template in the original slot, not a weapon in the kit.
use super::*;
use native_engine::{
    PlayerInput, PlayerStance, Simulator, World,
    simulation::{PlayerTick, Scene, Session, vision::VisionInput},
};
use native_host::{
    save::Writer,
    session_save::imported::{Binding, View},
};
use sha2::{Digest, Sha256};
use winit::keyboard::KeyCode;

fn profile(short: bool) -> Vec<u8> {
    let bytes = std::fs::read(std::env::var_os("NATIVE_GAMEPLAY_RULES").unwrap()).unwrap();
    if !short {
        return bytes;
    }
    let mut profile: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let item = profile["catalog"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|it| it["definition"]["id"] == 337)
        .unwrap();
    item.as_object_mut().unwrap().remove("action").unwrap();
    item["definition"]
        .as_object_mut()
        .unwrap()
        .remove("flask")
        .unwrap();
    item["definition"]["slot"] = serde_json::json!("any");
    // Purification recipes require a flask. They are outside this inert fixture.
    profile["recipes"] = serde_json::json!([]);
    serde_json::to_vec(&profile).unwrap()
}

fn camera(vision: VisionInput) -> View {
    View {
        desired: PlayerStance::Stand,
        yaw: 0.,
        pitch: 0.,
        loot_seed: Some(42),
        third_person: false,
        left_shoulder: false,
        vision,
        motion: None,
    }
}

fn replay(short: bool, at: u64, run_end: u64, scene: [u8; 32], inventory: [u8; 32]) {
    let bytes = profile(short);
    let bind = || Binding::new(scene, inventory, bytes.clone());
    let rules = Scenario::load_detailed(&bytes).unwrap();
    let start = Session::new(World::demo(42, 0), &rules).unwrap();
    let v = start.completed();
    let seat = native_engine::simulation::CompletedSeat::offline(
        v.world(),
        v.player(),
        v.life(),
        v.gestures(),
        v.actor(),
        v.ground(),
    )
    .unwrap()
    .freeze()
    .restore_offline(&rules)
    .unwrap();
    let (mut d, mut live) = load_with_preview("inventory/inventory.json", 42);
    let mut context = crate::scene_slot::install(
        seat,
        camera(VisionInput::new(Some(42))),
        Some(42),
        &mut d,
        Some(&mut live),
    )
    .unwrap();
    d.active.as_deref_mut().unwrap().0.set_mode(Mode::Closed);
    let (id, kind, key, duration) = if short {
        (14, 337, KeyCode::Digit6, 28)
    } else {
        (10, 97, KeyCode::Digit2, 48)
    };
    let store = at <= if short { 29 } else { 48 };
    let sim = Simulator::new(1).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut comparison = None;
    let mut first_wrong = None;
    let mut checked = 0;
    for tick in 1..=at + duration {
        let local = &mut context.player;
        let map = &context.map;
        let p = &mut d.active.as_deref_mut().unwrap().0;
        if tick == 1 {
            assert!(p.select_key(key));
        }
        let movement = if tick == 2 {
            // The unrelated move must keep the original draw clock.
            Some((9, 4))
        } else if tick == at {
            assert_eq!(p.actor.held(), Some(id));
            assert_eq!(p.actor.equip_complete, !store);
            Some((id, 0))
        } else {
            None
        };
        if let Some((moving, page)) = movement {
            p.submit_grid(GridCommand::Drag(Edit {
                revision: p.state.revision(),
                action: Action::Move(
                    moving,
                    Place {
                        page,
                        cell: [0, 0],
                        turn: 0,
                    },
                ),
            }));
        }
        let world = &mut context.world;
        p.commit_item_input(
            tick,
            true,
            &local.player,
            native_engine::ground::DropWorld {
                boxes: &world.obstacles,
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
            },
        );
        let sprint = tick <= run_end;
        let input = PlayerTick {
            tick,
            lean: None,
            ladder: Default::default(),
            desired: PlayerStance::Stand,
            direction: Vec3::NEG_Z,
            world,
            simulator: &sim,
            attached: false,
            input: PlayerInput {
                wish_direction: [0., if sprint { -1. } else { 0. }],
                sprint,
                jump: false,
            },
            scene: Scene {
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
                ladders: &map.ladders,
                ..Default::default()
            },
        };
        let result = d
            .advance_player(
                input,
                &mut local.player,
                &mut local.life,
                &mut local.gestures,
                0.,
                &mut context.vision,
            )
            .unwrap();
        d.present_bodies().unwrap();
        d.present_inventory(tick, result.hands.unwrap(), Some(&mut live))
            .unwrap();
        live.resolve_pose(
            &result.movement.motion,
            tick,
            result.input.wish_direction,
            0.,
        )
        .unwrap();
        let phase = live.motion_phase(tick, d.hand_instance()).unwrap();
        if tick + 1 == at && run_end != 0 {
            assert_eq!(
                phase.held.and_then(|h| h.sprint).map(|s| s.running),
                Some(run_end >= at)
            );
        }
        if tick < at {
            if run_end == 0 {
                assert_eq!(
                    live.held_pose(tick).map(|p| p.1),
                    [(tick - 1).min(duration); 2]
                );
            }
            continue;
        }
        let p = &d.active.as_deref().unwrap().0;
        assert_eq!(p.state.weapon(0).unwrap().id, id);
        assert_eq!(p.actor.held(), (!store).then_some(id));
        if store {
            assert_eq!(live.equip_duration(), None);
            assert!(phase.held.is_none());
            continue;
        }
        // Readiness follows equipment polls. Clip time follows the 60 Hz clock.
        let usable = match at {
            30 => 58,
            49 => 96,
            60 => 106,
            _ => unreachable!(),
        };
        assert_eq!(
            p.actor.equip_complete,
            tick >= usable,
            "draw {at} at {tick}"
        );
        let age = tick - at;
        let seen = live.held_pose(tick);
        let ages = p.actor.inventory.equipment_ages(tick, &local.life).unwrap();
        assert_eq!(ages.draw, (age < duration).then_some(age as u32));
        if seen.map(|v| v.1) != [age; 2] && first_wrong.is_none() {
            first_wrong = Some((tick, age, seen));
        }
        if age == 0 || age == duration / 2 {
            let seat = d
                .completed(world, &local.player, &local.life, &local.gestures)
                .unwrap()
                .unwrap();
            let state = seat.freeze_offline(seat.committed_input()).unwrap();
            let path = dir.path().join(format!("again-{tick}.json"));
            let mut view = camera(context.vision.clone());
            view.motion = Some(phase);
            let mut writer = Writer::default();
            bind()
                .submit(&mut writer, path.clone(), state, view)
                .unwrap();
            writer.finish().unwrap();
            let (mut panel, mut loaded) = load_with_preview("inventory/inventory.json", 42);
            let restored =
                crate::scene_slot::load(&bind(), &path, Some(42), &mut panel, Some(&mut loaded))
                    .unwrap();
            assert_eq!(restored.world.tick, tick);
            assert_eq!(panel.hand_instance(), Some(id));
            for (v, t) in [(&mut live, tick), (&mut loaded, 0)] {
                v.wait_for_held_probe();
                v.sample_pose(t, 0.).unwrap();
                assert!(v.check_held_frame(Some((id, kind))));
            }
            comparison = Some((tick, loaded));
        }
        let (start, loaded) = comparison.as_ref().unwrap();
        let restored = loaded.held_pose(tick - start);
        if seen != restored && first_wrong.is_none() {
            first_wrong = Some((tick, age, restored));
        }
        if age < duration {
            assert!(phase.held.and_then(|h| h.sprint).is_none());
        }
        checked += 1;
    }
    eprintln!(
        "re-equip #{id} at {at}, run through {run_end}, first mismatch {first_wrong:?}, checked {checked}"
    );
    assert!(first_wrong.is_none());
}

fn run(cases: &[(bool, u64, u64)]) {
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let scene = std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap();
    let scene = Sha256::digest(std::fs::read(scene).unwrap()).into();
    let inventory =
        Sha256::digest(std::fs::read(root.join("inventory/inventory.json")).unwrap()).into();
    for &(short, at, until) in cases {
        replay(short, at, until, scene, inventory);
    }
}

#[test]
#[ignore = "uses the pinned profile, two real hand tracks and temporary scene slots"]
fn local_same_id_restarts_both_draw_tracks_even_before_a_mid_draw_load() {
    run(&[(true, 29, 0), (true, 30, 0), (false, 48, 0), (false, 49, 0)]);
}

#[test]
#[ignore = "uses the pinned pistol clips and temporary scene slots"]
fn local_same_id_does_not_save_the_previous_sprint_over_a_new_draw() {
    run(&[(false, 60, 66), (false, 60, 56)]);
}
