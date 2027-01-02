use super::*;
mod local;
use crate::{KeyCode, PlayerStance, Simulator, StanceControls, camera::third::Start};
use native_engine::{
    gestures,
    ground::InteractionRay,
    inventory::actor::Scenario,
    simulation::{Command, OfflineSeat, Scene, Session},
};
use serde_json::json;
use std::time::Duration;

fn rules() -> Vec<u8> {
    let y = native_engine::Player::spawn([0.; 3]).eye_height() - 0.75;
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1],"flask":{"clean_water":35}},
            "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,
        "shortcuts":[null,null,null,null,null,null,null,null],"items":[],
        "spawns":[{"kind":22,"fill_percent":37,"yaw":0.0,"position":[0.,y,-5.]},
                  {"kind":22,"fill_percent":37,"yaw":0.0,"position":[0.84,1.13,-3.]},
                  {"kind":22,"fill_percent":37,"yaw":0.0,"position":[-0.84,1.13,-3.]}],
        "gestures":[{"id":"hold","hold":{"stance":"stand"}}],
        "geometry":{"spawn":[0.,0.,0.],
            "terrain":{"origin":[-8.,-8.],"spacing":1.,"dimensions":[17,17],"heights":vec![0.;289]},
            "box_colliders":[],"triangle_colliders":[],"ladders":[]}
    })).unwrap()
}

fn source() -> Binding {
    Binding::new([1; 32], [2; 32], rules())
}

fn setup(gesture: bool) -> OfflineSeat {
    let rules = Scenario::load(&rules()).unwrap();
    let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
    if gesture {
        game.step(
            &Simulator::new(1).unwrap(),
            1,
            Command {
                gesture: Some(gestures::Command::Select(0)),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
    }
    let seat = game.completed();
    CompletedSeat::offline(
        seat.world(),
        seat.player(),
        seat.life(),
        seat.gestures(),
        seat.actor(),
        seat.ground(),
    )
    .unwrap()
    .freeze()
    .restore_offline(&rules)
    .unwrap()
}

fn completed(seat: &OfflineSeat) -> CompletedSeat<'_> {
    CompletedSeat::offline(
        &seat.world,
        &seat.player,
        &seat.life,
        &seat.gestures,
        &seat.actor,
        seat.ground.as_ref(),
    )
    .unwrap()
}

fn reopen(mark: Boundary, seat: &OfflineSeat) -> (OfflineSeat, View) {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("slot.json");
    let mut writer = Writer::default();
    mark.finish(source(), completed(seat))
        .unwrap()
        .submit(&mut writer, path.clone())
        .unwrap();
    writer.finish().unwrap();
    source().open(&path).unwrap()
}

#[test]
fn exit_after_a_partial_batch_keeps_the_committed_gesture_and_stance() {
    for key in [KeyCode::KeyX, KeyCode::KeyZ] {
        for focus_lost in [false, true] {
            let mut seat = setup(true);
            assert!(seat.gestures.constrained());
            let mut stance = StanceControls::default();
            let mut aim = Follow::new(Start::Left);
            let mark = Boundary::capture(
                completed(&seat),
                stance.desired(),
                [1., 0.],
                &aim,
                Some(7),
                &VisionInput::new(Some(7)),
            );
            crate::platform_input::stance_event(
                &mut seat.gestures,
                &mut stance,
                key,
                true,
                Duration::ZERO,
            );
            aim.press(KeyCode::KeyH);
            assert_ne!(stance.desired(), PlayerStance::Stand);
            assert!(!completed(&seat).valid_controller(0));
            if focus_lost {
                seat.gestures.cancel();
                seat.actor.buttons.cancel();
                stance.cancel_keys();
            }
            // Escape (or close after focus loss) prevents the clock advancing.
            let (loaded, view) = reopen(mark, &seat);
            assert_eq!(view.desired, PlayerStance::Stand);
            assert!(view.third_person && view.left_shoulder);
            assert_eq!(loaded.gestures.active_slot(), Some(0));
            assert!(completed(&loaded).valid_controller(0));
            assert_eq!(loaded.world.tick, 1);
        }
    }
}

#[test]
fn first_person_side_selection_survives_reload_before_return_to_the_shoulder() {
    use native_engine::camera::Shoulder::{Left, Right};
    for (start, key, expected) in [
        (Start::Left, KeyCode::KeyE, Right),
        (Start::Right, KeyCode::KeyQ, Left),
    ] {
        let seat = setup(false);
        let mut aim = Follow::new(start);
        aim.press(KeyCode::KeyH);
        aim.press(key);
        assert!(aim.shoulder().is_none());
        let mark = Boundary::capture(
            completed(&seat),
            PlayerStance::Stand,
            [0., 0.],
            &aim,
            Some(7),
            &VisionInput::new(Some(7)),
        );
        let (_, view) = reopen(mark, &seat);
        assert!(!view.third_person);
        assert_eq!(view.left_shoulder, expected == Left);
        let mut restored = Follow::resume(view.third_person, view.left_shoulder);
        for camera in [&mut aim, &mut restored] {
            camera.press(KeyCode::KeyH);
            assert_eq!(camera.shoulder(), Some(expected));
        }
    }
}

#[test]
fn saved_camera_controls_reach_even_when_the_selected_shoulder_is_hidden() {
    for start in [Start::First, Start::Left, Start::Right] {
        let seat = setup(false);
        let mut aim = Follow::new(start);
        aim.press(KeyCode::KeyH);
        let mark = Boundary::capture(
            completed(&seat),
            PlayerStance::Stand,
            [0., 0.],
            &aim,
            Some(7),
            &VisionInput::new(Some(7)),
        );
        let (loaded, view) = reopen(mark, &seat);
        let mut restored = Follow::resume(view.third_person, view.left_shoulder);
        let old_query = |follow: &Follow| {
            let ray =
                InteractionRay::from_player(&loaded.player, -glam::Vec3::Z, follow.third_person());
            ray.item(loaded.ground.as_ref().unwrap().get(1), None, |_, _| true)
        };
        assert_eq!(old_query(&restored), (start == Start::First).then_some(1));
        assert_eq!(old_query(&aim), old_query(&restored));
        let current = |follow: &Follow| {
            let ray = native_engine::simulation::TurnInput::looking(0., 0.)
                .sight(
                    &loaded.player,
                    &loaded.life,
                    follow.shoulder(),
                    None,
                    Default::default(),
                )
                .view;
            ray.item(
                loaded.ground.as_ref().unwrap().candidates(ray.eye),
                None,
                |_, _| true,
            )
        };
        assert_eq!(current(&restored), (start == Start::First).then_some(2));
        assert_eq!(current(&aim), current(&restored));
        restored.press(KeyCode::KeyH);
        assert_eq!(restored.left_shoulder(), start == Start::Left);
        assert_eq!(old_query(&restored), (start != Start::First).then_some(1));
        assert_eq!(
            current(&restored),
            match start {
                Start::First => None,
                Start::Left => Some(3),
                Start::Right => Some(2),
            }
        );
    }
}

#[test]
fn disk_resume_preserves_active_vision_expiry_and_next_dose() {
    use native_engine::{
        life::Consumable,
        simulation::{GroundTick, PlayerTick},
    };
    let mut live = setup(false);
    let dose = Consumable {
        vision: 1,
        ..Default::default()
    };
    live.life.consume(dose, 100);
    let mut vision = VisionInput::new(Some(7));
    vision.update(live.life.vision());
    let sim = Simulator::new(1).unwrap();
    let step = |seat: &mut OfflineSeat, controls: &mut VisionInput| {
        let map = seat.map.as_ref().unwrap();
        let step = PlayerTick {
            lean: None,
            tick: seat.world.tick + 1,
            input: Default::default(),
            ladder: Default::default(),
            desired: PlayerStance::Stand,
            direction: glam::Vec3::NEG_Z,
            world: &mut seat.world,
            simulator: &sim,
            scene: Scene {
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
                ladders: &map.ladders,
                ..Default::default()
            },
            attached: false,
        };
        let ground = GroundTick {
            yaw: 0.,
            bodies: seat.ground.as_mut().unwrap(),
            legacy: None,
            updates: None,
        };
        let result = Session::advance_player(
            step,
            &mut seat.player,
            &mut seat.life,
            &mut seat.gestures,
            Some(seat.actor.hands(&[], true)),
            Some(ground),
        )
        .unwrap();
        controls.finish_tick(result.before_dose, seat.life.vision());
    };
    for _ in 0..27 {
        step(&mut live, &mut vision);
    }
    assert_ne!(live.life.vision().remaining, 0);
    let mark = Boundary::capture(
        completed(&live),
        PlayerStance::Stand,
        [0., 0.],
        &Follow::new(Start::First),
        Some(7),
        &vision,
    );
    let (mut resumed, mut view) = reopen(mark, &live);
    for tick in 28..=150 {
        if tick == 77 {
            assert_eq!(live.life.vision().remaining, 0);
            live.life.consume(dose, 100);
            resumed.life.consume(dose, 100);
        }
        step(&mut live, &mut vision);
        step(&mut resumed, &mut view.vision);
        assert_eq!(view.vision, vision, "tick {tick}");
        assert_eq!(
            serde_json::to_vec(&completed(&live).freeze()).unwrap(),
            serde_json::to_vec(&completed(&resumed).freeze()).unwrap(),
            "tick {tick}"
        );
    }
}

#[test]
fn diagonal_sprint_after_camera_rotation_saves_the_last_three_hand_samples() {
    use crate::{
        animation_set::{HandBase, OverlayRole},
        pose_layer::PoseLayer,
    };
    use native_host::session_save::imported::{BlendPhase, MotionPhase};
    use std::collections::HashSet;
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["items"] = json!([{"id":1,"kind":22,"place":{"page":2,"cell":[0,0],"turn":0}}]);
    profile["shortcuts"][0] = json!(1);
    let bytes = serde_json::to_vec(&profile).unwrap();
    let binding = || Binding::new([1; 32], [2; 32], bytes.clone());
    let mut game = Session::new(World::demo(42, 0), &Scenario::load(&bytes).unwrap()).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut layer = PoseLayer::new(
        vec![OverlayRole::Action {
            hands: None,
            base: HandBase::Idle,
        }],
        vec![28],
    )
    .unwrap();
    layer.equip(Some(0), 1, 29, None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let vision = VisionInput::new(Some(7));
    let yaw = std::f32::consts::FRAC_PI_4;
    let mut saved = Vec::new();
    for tick in 1..=34 {
        let mut keys = HashSet::new();
        if tick >= 31 {
            keys.insert(KeyCode::ShiftLeft);
        }
        if tick == 31 {
            keys.extend([KeyCode::KeyD, KeyCode::KeyW]);
        }
        let input =
            crate::player_tick::keyboard(&keys, vision.controls, &mut false, yaw, 0., false);
        game.step(
            &sim,
            tick,
            Command {
                slot: (tick == 1).then_some(2),
                yaw: 4500,
                axes: if tick == 31 { [1000, 1000] } else { [0, 0] },
                sprint: input.movement.sprint,
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        let seat = game.completed();
        let motion = seat.player().motion_state(input.movement);
        layer.hand_motion(motion, input.movement.wish_direction, tick);
        if tick < 31 {
            continue;
        }
        let id = seat.actor().held().unwrap();
        let held = layer.held_phase(tick, id);
        assert_eq!(held.is_some(), tick <= 33);
        if let Some(h) = held {
            let stride = h.stride.unwrap();
            assert_eq!(u64::from(stride.age), tick - 31);
            assert!(stride.direction[0] > 1.41 && stride.direction[1].abs() < 1e-5);
        }
        let seat = CompletedSeat::offline(
            seat.world(),
            seat.player(),
            seat.life(),
            seat.gestures(),
            seat.actor(),
            seat.ground(),
        )
        .unwrap();
        let mut mark = Boundary::capture(
            seat,
            PlayerStance::Stand,
            [yaw, 0.],
            &Follow::new(Start::First),
            Some(7),
            &vision,
        );
        mark.view.motion = Some(MotionPhase {
            preview: None,
            body: BlendPhase {
                slots: 1,
                start: [0; 32],
                target: 0,
                duration: 0,
                remaining: 0,
            },
            hands: None,
            sway: None,
            held,
        });
        let path = dir.path().join(format!("diagonal-{tick}"));
        let mut writer = Writer::default();
        mark.finish(binding(), seat)
            .unwrap()
            .submit(&mut writer, path.clone())
            .unwrap();
        let result = writer.finish().and_then(|_| binding().open(&path));
        saved.push(result.is_ok_and(|(_, v)| v.motion.unwrap().held == held));
    }
    assert_eq!(saved, [true; 4]);
}
