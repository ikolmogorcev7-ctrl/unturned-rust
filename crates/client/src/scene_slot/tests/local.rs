//! Restore a real profile before either camera samples the arms. The wound
//! is synthetic. All definitions, clips and colliders come from the bound kit.
use super::*;
use native_engine::{ground::DropWorld, simulation::PlayerTick};
use native_host::save::read_bounded;
use sha2::{Digest, Sha256};

fn observation(game: &Session) -> CompletedSeat<'_> {
    let v = game.completed();
    CompletedSeat::offline(
        v.world(),
        v.player(),
        v.life(),
        v.gestures(),
        v.actor(),
        v.ground(),
    )
    .unwrap()
}

#[test]
#[ignore = "uses NATIVE_INTERACTION_PROFILE and NATIVE_INTERACTION_SCENE, no device"]
fn local_scene_slot_projects_the_actual_draw_and_dead_holster_in_both_views() {
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let path = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap());
    let scene_digest: [u8; 32] =
        Sha256::digest(read_bounded(&path, native_assets::cache::MAX_CACHE_BYTES).unwrap()).into();
    let dir = tempfile::tempdir().unwrap();
    let sim = Simulator::new(1).unwrap();
    for profile in ["inventory", "normal"] {
        let bytes = read_bounded(
            &root.join(profile).join("rules.json"),
            native_engine::inventory::actor::MAX_RULES_BYTES as u64,
        )
        .unwrap();
        let inventory_digest: [u8; 32] =
            Sha256::digest(std::fs::read(root.join(profile).join("inventory.json")).unwrap())
                .into();
        let source = || Binding::new(scene_digest, inventory_digest, bytes.clone());
        let rules = Scenario::load(&bytes).unwrap();
        let initial = Session::new(World::demo(42, 0), &rules).unwrap();
        let start = observation(&initial);
        let mut life = start.life().clone();
        life.damage(99, true);
        let mut live = CompletedSeat::offline(
            start.world(),
            start.player(),
            &life,
            start.gestures(),
            start.actor(),
            start.ground(),
        )
        .unwrap()
        .freeze()
        .restore(&rules)
        .unwrap();
        // This profile binds the 28 tick flask draw on digit 6.
        for t in 1..=53 {
            live.step(
                &sim,
                t,
                Command {
                    slot: matches!(t, 4 | 52).then_some(5),
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
            if !matches!(t, 29 | 53) {
                continue;
            }
            let held = live.actor().held().unwrap();
            let kind = live.actor().state.item(held).unwrap().kind;
            assert_eq!(kind, 337);
            let mark = Boundary::capture(
                observation(&live),
                PlayerStance::Stand,
                [0., 0.],
                &Follow::new(Start::First),
                Some(42),
                &VisionInput::new(Some(42)),
            );
            let slot = dir.path().join(format!("{profile}-{t}.json"));
            let mut writer = Writer::default();
            mark.finish(source(), observation(&live))
                .unwrap()
                .submit(&mut writer, slot.clone())
                .unwrap();
            writer.finish().unwrap();
            let (mut panel, mut preview, _) =
                crate::dashboard::load_with_menu(&format!("{profile}/inventory.json"), 42);
            let mut loaded =
                load(&source(), &slot, Some(42), &mut panel, Some(&mut preview)).unwrap();
            let local = &mut loaded.player;
            assert_eq!(local.life.alive(), t == 29);
            assert_eq!(panel.hand_instance(), Some(held));
            preview.wait_for_held_probe();
            preview.sample_pose(0, 0.).unwrap();
            assert!(preview.check_held_frame(Some((held, kind))));
            if t == 29 {
                assert!(live.actor().equip_complete);
                for i in 0..=3 {
                    assert_eq!(preview.held_pose(i).map(|p| p.1), [25 + i; 2]);
                }
                continue;
            }
            assert_eq!(preview.held_pose(0).map(|p| p.1), [28; 2]);
            let map = &loaded.map;
            for step in 1..=13 {
                let fresh = step == 3;
                if fresh {
                    assert!(
                        panel
                            .respawn(
                                &mut local.player,
                                &mut local.life,
                                &mut local.gestures,
                                map.spawn,
                                DropWorld {
                                    boxes: &loaded.world.obstacles,
                                    terrain: Some(&map.terrain),
                                    triangles: Some(&map.triangles),
                                }
                            )
                            .unwrap()
                    );
                }
                let input = PlayerTick {
                    lean: None,
                    tick: t + step,
                    input: Default::default(),
                    ladder: Default::default(),
                    desired: PlayerStance::Stand,
                    direction: glam::Vec3::NEG_Z,
                    world: &mut loaded.world,
                    simulator: &sim,
                    scene: Scene {
                        terrain: Some(&map.terrain),
                        triangles: Some(&map.triangles),
                        ladders: &map.ladders,
                        ..Default::default()
                    },
                    attached: false,
                }
                .for_respawn(fresh);
                let result = panel
                    .advance_player(
                        input,
                        &mut local.player,
                        &mut local.life,
                        &mut local.gestures,
                        0.,
                        &mut loaded.vision,
                    )
                    .unwrap();
                panel.present_bodies().unwrap();
                panel
                    .present_inventory(step, result.hands.unwrap(), Some(&mut preview))
                    .unwrap();
                live.step(
                    &sim,
                    t + step,
                    Command {
                        respawn: fresh,
                        ..Default::default()
                    },
                    &Scene::default(),
                )
                .unwrap();
                let observed = panel
                    .completed(&loaded.world, &local.player, &local.life, &local.gestures)
                    .unwrap()
                    .unwrap();
                assert_eq!(local.life.alive(), step >= 3);
                assert_eq!(panel.hand_instance(), (t + step < 64).then_some(held));
                assert_eq!(
                    serde_json::to_vec(&observed.freeze()).unwrap(),
                    serde_json::to_vec(&observation(&live).freeze()).unwrap(),
                    "{profile} step {step}"
                );
            }
        }
    }
}

// Use only a temporary copy of the explicitly selected launch profile.
// Every changed input is pinned again by the real command-line parser.
fn copy_profile(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_profile(&entry.path(), &target)
        } else {
            assert!(kind.is_file());
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn probe_profile(
    profile: &Path,
    scene: &Path,
    slot: Option<&Path>,
) -> Result<(Option<Binding>, gestures::HeldActions), Box<dyn Error>> {
    let mut args = crate::dashboard::profile_args(profile.to_str().unwrap(), 42);
    args.save = slot.map(Path::to_owned);
    args.scene = Some(scene.to_owned());
    let mut preview = crate::Preview::prepare(&args)?;
    let mut menu = crate::gesture_menu::Menu::load(&args, preview.as_mut())?;
    let mut dashboard = Dashboard::load(&args, &mut menu, preview.as_mut())?;
    let held = crate::held_actions::bind(dashboard.gesture_rules(), preview.as_mut())?;
    let bytes = read_bounded(scene, native_assets::cache::MAX_CACHE_BYTES)?;
    dashboard.verify_map(Some(&bytes))?;
    let binding = slot.map(|_| dashboard.bind_slot(&held)).transpose()?;
    Ok((binding, held))
}

#[test]
#[ignore = "uses the pinned profile and scene, without a window"]
fn local_scene_slot_requires_pinned_gameplay_inputs_before_window_creation() {
    let root = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_PROFILE").unwrap());
    let scene = PathBuf::from(std::env::var_os("NATIVE_INTERACTION_SCENE").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("normal");
    copy_profile(&root.join("normal"), &dir);
    let inv = dir.join("inventory.json");
    let source = dir.join("rules.json");
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&inv).unwrap()).unwrap();
    let original: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&source).unwrap()).unwrap();
    let surrender = original["gestures"]
        .as_array()
        .unwrap()
        .iter()
        .position(|g| g["id"] == "surrender")
        .unwrap();
    let path = tmp.path().join("held.json");
    let mut results = Vec::new();
    for key in ["gestures", "waters", "spawns", "complete"] {
        let mut data = original.clone();
        if key != "complete" {
            assert!(data.as_object_mut().unwrap().remove(key).is_some());
        }
        let bytes = serde_json::to_vec(&data).unwrap();
        metadata["rules_sha256"] = json!(native_assets::source::sha256(&bytes));
        std::fs::write(&source, &bytes).unwrap();
        std::fs::write(&inv, serde_json::to_vec(&metadata).unwrap()).unwrap();
        if key != "complete" {
            let (without, mut legacy) = probe_profile(&inv, &scene, None).unwrap();
            assert!(without.is_none());
            assert!(legacy.queue(gestures::Command::Select(surrender)));
        }
        let (bind, mut held) = match probe_profile(&inv, &scene, Some(&path)) {
            Err(e) => {
                assert_ne!(key, "complete", "{e}");
                assert!(
                    e.to_string().to_lowercase().contains(&key[..key.len() - 1]),
                    "{key}: {e}"
                );
                results.push((key, "rejected before window"));
                continue;
            }
            Ok((b, h)) => (b.unwrap(), h),
        };
        let rules = Scenario::load(&bytes).unwrap();
        let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
        let sim = Simulator::new(1).unwrap();
        for t in 1..=12 {
            game.step(&sim, t, Command::default(), &Scene::default())
                .unwrap();
        }
        let v = game.completed();
        assert!(held.queue(gestures::Command::Select(surrender)));
        held.begin(v.player().stance(), false);
        held.after_motion(&v.player().motion_state(Default::default()), true);
        assert_eq!(held.active_slot(), Some(surrender));
        let seat = CompletedSeat::offline(
            v.world(),
            v.player(),
            v.life(),
            &held,
            v.actor(),
            v.ground(),
        )
        .unwrap();
        let mark = Boundary::capture(
            seat,
            PlayerStance::Stand,
            [0., 0.],
            &Follow::new(Start::First),
            Some(42),
            &VisionInput::new(Some(42)),
        );
        let destination = path.with_extension(key);
        let mut writer = Writer::default();
        mark.finish(bind, seat)
            .unwrap()
            .submit(&mut writer, destination.clone())
            .unwrap();
        let result = writer.finish();
        if key == "complete" {
            result.unwrap();
            let (binding, _) = probe_profile(&inv, &scene, Some(&path)).unwrap();
            let (state, _) = binding.unwrap().open(&destination).unwrap();
            assert_eq!(state.gestures.active_slot(), Some(surrender));
        } else {
            results.push((
                key,
                if result.is_err() {
                    "failed at shutdown"
                } else {
                    "accepted"
                },
            ));
        }
    }
    assert_eq!(
        results,
        [
            ("gestures", "rejected before window"),
            ("waters", "rejected before window"),
            ("spawns", "rejected before window")
        ]
    );
}
