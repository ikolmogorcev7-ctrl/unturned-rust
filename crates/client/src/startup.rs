//! Validate data and construct the runtime before entering the event loop.
use super::*;

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    args.check_frame_bounds()
        .unwrap_or_else(|error| error.exit());
    let mut plan = native_host::outputs::Plan::default();
    // The simple PNG name is relative to the agent output root, not to
    // the current directory. Reserve its final path before opening a device.
    if args.save.is_some()
        && let Some(name) = &args.character_png
    {
        let png = character_capture::capture_destination(name)?;
        plan.check(Some(&png), None, &[])?;
    }
    for path in [&args.report, &args.capture] {
        plan.check(path.as_deref(), None, &[])?;
    }
    plan.check(
        args.save.as_deref(),
        args.load.as_deref(),
        &[
            args.character_cpu_cache.as_deref(),
            args.character_uv.as_deref(),
            args.character_colour.as_deref(),
            args.character_capture_cache.as_deref(),
            args.character_world_cache.as_deref(),
            args.character_preview.as_deref(),
            args.character_pose_clip.as_deref(),
            args.character_walk_clip.as_deref(),
            args.inventory_profile.as_deref(),
            args.migrate_from_inventory.as_deref(),
            args.gesture_theme.as_deref(),
            args.audio_bank.as_deref(),
            args.item_audio.as_deref(),
            args.collision_surfaces.as_deref(),
            args.effective_surfaces.as_deref(),
            args.terrain_surfaces.as_deref(),
            args.audio_bank_test.as_deref(),
            args.scene.as_deref(),
        ],
    )?;
    if let Some(path) = &args.character_cpu_cache {
        let frames = args
            .character_frame_nodes
            .ok_or("Missing character frame nodes")?;
        character_cpu::run(
            path,
            frames,
            args.character_expected_generation,
            args.character_uv.as_deref(),
            std::io::stdout().lock(),
        )?;
        return Ok(());
    }
    if let Some(path) = &args.character_capture_cache {
        let mesh = character_cpu::prepare_capture(
            path,
            args.character_frame_nodes
                .ok_or("Missing character frame nodes")?,
            args.character_expected_generation
                .ok_or("Missing cache generation")?,
            args.character_skin_ordinal
                .ok_or("Missing character skin ordinal")?,
        )?;
        let report = character_capture::run(
            mesh,
            args.character_png
                .as_deref()
                .ok_or("Missing character PNG")?,
            args.validation,
        )?;
        use std::io::Write;
        writeln!(std::io::stdout().lock(), "{report}")?;
        return Ok(());
    }
    if let Some(bank) = &args.audio_bank_test {
        let report =
            audio::original_test(bank, args.audio_test_surface.as_deref().unwrap_or("Tile"))
                .map_err(std::io::Error::other)?;
        let json = serde_json::to_string_pretty(&report)?;
        if let Some(path) = &args.report {
            native_host::outputs::report(path, &json)?;
        }
        println!("{json}");
        return Ok(());
    }
    if args.audio_self_test {
        let report = audio::self_test().map_err(std::io::Error::other)?;
        let json = serde_json::to_string_pretty(&report)?;
        if let Some(path) = &args.report {
            native_host::outputs::report(path, &json)?;
        }
        println!("{json}");
        return Ok(());
    }
    // Reading the scene and actor, restoring gameplay and preparing the
    // simulator. No window creation, GPU upload or presentation in this span.
    let load_started = Instant::now();
    let mut preview = Preview::prepare(&args)?;
    let mut menu = gesture_menu::Menu::load(&args, preview.as_mut())?;
    let mut dashboard = dashboard::Dashboard::load(&args, &mut menu, preview.as_mut())?;
    let mut gestures = held_actions::bind(dashboard.gesture_rules(), preview.as_mut())?;
    let scene_bytes = args
        .scene
        .as_deref()
        .map(|path| {
            native_host::save::read_bounded(path, native_assets::cache::MAX_CACHE_BYTES)
                .map_err(|e| std::io::Error::other(format!("scene {}: {e}", path.display())))
        })
        .transpose()?;
    let imported_scene = scene_bytes
        .as_deref()
        .map(SceneCache::from_json)
        .transpose()?;
    let mut contacts =
        match (
            &args.collision_surfaces,
            &args.effective_surfaces,
            &args.terrain_surfaces,
        ) {
            (Some(collision), Some(effective), Some(terrain)) => Some(
                audio::contacts::ContactWorld::load(
                    collision,
                    effective,
                    terrain,
                    scene_bytes
                        .as_deref()
                        .ok_or("Audio contacts require scene bytes")?,
                )
                .map_err(std::io::Error::other)?,
            ),
            (None, None, None) => None,
            _ => return Err(
                "Automatic audio requires collision, effective and terrain surface caches together"
                    .into(),
            ),
        };
    if args.audio_bank.is_some() && args.audio_surface.is_none() && contacts.is_none() {
        return Err("Movement audio requires scene-bound surface caches; import and pass --collision-surfaces, --effective-surfaces and --terrain-surfaces".into());
    }
    dashboard.verify_map(scene_bytes.as_deref())?;
    drop(scene_bytes);
    let geometry = imported_scene.as_ref().map(physics_data);
    if dashboard
        .geometry
        .as_ref()
        .is_some_and(|expected| Some(expected) != geometry.as_ref())
    {
        return Err("Gameplay and imported map geometry disagree".into());
    }
    let binding = (imported_scene.is_some() && (args.save.is_some() || args.load.is_some()))
        .then(|| dashboard.bind_slot(&gestures))
        .transpose()?;
    drop(dashboard.geometry.take());
    if let Some(source) = args.migrate_from_inventory.as_deref() {
        let old = dashboard::Dashboard::original_profile(&args, source)?;
        let report = old.migrate_to(
            binding.as_ref().ok_or("Missing destination profile")?,
            args.load.as_deref().ok_or("Missing source slot")?,
            args.save.as_deref().ok_or("Missing destination slot")?,
            args.character_preview_sha256
                .ok_or("Missing preview digest")?,
            |seat, view| {
                scene_slot::install(seat, view, args.loot_seed, &mut dashboard, preview.as_mut())
                    .map(drop)
                    .map_err(|why| std::io::Error::other(why.to_string()))
            },
        )?;
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    let restored = binding
        .as_ref()
        .zip(args.load.as_deref())
        .map(|(binding, path)| {
            scene_slot::load(
                binding,
                path,
                args.loot_seed,
                &mut dashboard,
                preview.as_mut(),
            )
        })
        .transpose()?;
    let resuming = restored.is_some();
    let mut restored_vision = None;
    let mut interaction_aim = crate::interaction::CameraInput::new(&args);
    let mut map = if resuming {
        None
    } else {
        geometry.map(|g| g.build()).transpose()?
    };
    let mut local = native_host::save::LocalPlayer {
        player: Player::spawn([0., 0., 10.]),
        desired: PlayerStance::Stand,
        life: Default::default(),
        gestures: Default::default(),
        yaw: imported_scene
            .as_ref()
            .map_or(0., |s| s.yaw_degrees.to_radians()),
        pitch: if args.player_view.is_some() {
            -0.06
        } else {
            -0.12
        },
    };
    let mut world = if let Some(loaded) = restored {
        local = loaded.player;
        map = Some(loaded.map);
        restored_vision = Some(loaded.vision);
        interaction_aim = crate::interaction::CameraInput::Player(loaded.aim);
        loaded.world
    } else if let Some(physical) = &map {
        let mut world = World::demo(42, 0);
        world.obstacles = physical.boxes.clone();
        world
    } else if let Some(path) = &args.load {
        let (world, avatar) = native_host::save::load_local(path)?;
        if let Some(saved) = avatar {
            local = saved;
        } else {
            native_engine::simulation::geometry::validate_spawn(
                &local.player,
                &world.obstacles,
                None,
            )?;
        }
        world
    } else {
        World::demo(42, 64)
    };
    gestures
        .restore(local.gestures)
        .map_err(|_| "incompatible saved gestures")?;
    local.gestures = gestures;
    let simulator = Simulator::new(args.workers as usize)?;
    let scene_load_ms = load_started.elapsed().as_secs_f64() * 1000.;
    if args.headless {
        world.checked_end_tick(args.ticks)?;
        let mut world = world;
        let mut outcome = RunOutcome {
            scene_load_ms,
            ..RunOutcome::default()
        };
        for _ in 0..args.ticks {
            let start = Samples::start(args.report.is_some());
            native_engine::simulation::Session::advance_player(
                native_engine::simulation::PlayerTick {
                    lean: None,
                    tick: world.tick + 1,
                    input: PlayerInput::default(),
                    ladder: Default::default(),
                    desired: local.desired,
                    direction: -Vec3::Z,
                    world: &mut world,
                    simulator: &simulator,
                    scene: Default::default(),
                    attached: false,
                },
                &mut local.player,
                &mut local.life,
                &mut local.gestures,
                None,
                None,
            )
            .map_err(|why| format!("Headless player step: {why:?}"))?;
            outcome.cpu.stop_tick(start);
        }
        return finish(&args, world, local, plan, &simulator, outcome);
    }
    if args.load.is_none() && imported_scene.is_none() {
        for (min, max) in [
            ([-2., 0., 1.], [2., 0.5, 4.]),
            ([3., 0., -1.], [6., 1., 2.]),
            ([-6., 0., -6.], [6., 2., -5.5]),
            ([-8., 0., -5.], [-7.5, 2., 6.]),
            ([7.5, 0., -5.], [8., 2., 6.]),
        ] {
            world.obstacles.push(Aabb { min, max });
        }
    }
    let event_loop = EventLoop::new()?;
    let (player, terrain, triangle_scene, ladders) = if let Some(map) = map {
        (
            if resuming {
                local.player
            } else {
                Player::spawn_on_terrain(map.spawn, &map.terrain)
            },
            Some(map.terrain),
            Some(map.triangles),
            map.ladders,
        )
    } else {
        (local.player, None, None, Vec::new())
    };
    dashboard.initialize_ground(
        &player,
        native_engine::ground::DropWorld {
            boxes: &world.obstacles,
            terrain: terrain.as_ref(),
            triangles: triangle_scene.as_ref(),
        },
    )?;
    let yaw = local.yaw;
    let mut geometry = imported_scene
        .as_ref()
        .map(SceneGeometry::from_cache)
        .transpose()?
        .unwrap_or_default();
    let scene_feed = scene::feed::Feed::new(&mut geometry, &world)?;
    let camera_motion = CameraMotion::new(player.position);
    let initial_eye_height = player.eye_height();
    let audio_listener =
        (Vec3::from_array(player.position) + Vec3::Y * initial_eye_height).to_array();
    let mut source_ground = SourceGroundState::new();
    if let (Some(contacts), Some(meshes)) = (&mut contacts, &triangle_scene) {
        // One loading-time check before controls are enabled, matching the
        // source blocked-loading branch rather than inventing an initial flag.
        let initial = contacts
            .query(
                player.position,
                player.grounded,
                &world.obstacles,
                meshes,
                terrain.as_ref(),
            )
            .map_err(std::io::Error::other)?;
        source_ground
            .begin(initial)
            .finish(NormalBranch::LocalLoadingBlocked, None)?;
    }
    let playback = args
        .audio_bank
        .as_deref()
        .map(|path| {
            audio::Playback::load_scene(
                path,
                42,
                args.item_audio
                    .as_deref()
                    .zip(args.item_audio_sha256.as_deref()),
                contacts.as_ref(),
                args.audio_surface.as_deref(),
                args.item_audio_memory_mib,
            )
        })
        .transpose()
        .map_err(std::io::Error::other)?;
    if let Some(error) = playback
        .as_ref()
        .and_then(|audio| audio.report().startup_error)
    {
        eprintln!("Native audio disabled: {error}");
    }
    let pitch = local.pitch;
    let mut app = App {
        interaction_aim,
        last_shoulder_press: None,
        committed_scene: None,
        health_feedback: Default::default(),
        vision: restored_vision.unwrap_or_else(|| vision::VisionInput::new(dashboard.loot_seed)),
        args,
        world,
        simulator,
        renderer: None,
        gestures: local.gestures,
        preview,
        window: None,
        keys: HashSet::new(),
        player,
        life: local.life,
        motion_sound: MotionSoundTracker::new(0.0)?,
        motion_sound_errors: 0,
        playback,
        contacts,
        source_ground,
        audio_listener,
        camera_motion,
        camera_height: CameraHeight::new(initial_eye_height),
        stance_controls: {
            let mut controls = StanceControls::default();
            controls.adopt(local.desired);
            controls
        },
        input_started: Instant::now(),
        inputs: platform_input::Inputs::default(),
        stance_changes: 0,
        blocked_stand_attempts: 0,
        crouch_ticks: 0,
        prone_ticks: 0,
        minimum_camera_height: initial_eye_height,
        camera_ceiling_clamps: 0,
        camera_clearance_violations: 0,
        horizontal_stall_ticks: 0,
        horizontal_stall_run: 0,
        maximum_horizontal_stall_ticks: 0,
        jump_pending: false,
        interaction: interaction::Interaction::default(),
        mouse_captured: false,
        menu,
        dashboard,
        player_ticks: 0,
        horizontal_distance: 0.,
        travel: Default::default(),
        maximum_foot_height: 0.,
        jumps_started: 0,
        climb_ticks: 0,
        ladder_attachments: 0,
        ladder_exits: 0,
        climb_up_distance: 0.,
        last_scripted_frame: None,
        last_title: Instant::now(),
        fps_counter: FpsCounter::new(true),
        yaw: yaw.into(),
        pitch,
        key_turn: [0.; 2],
        last_frame: Instant::now(),
        render_alpha: 0.,
        frames: 0,
        gpu: None,
        error: None,
        resized: false,
        captured: false,
        previous_present: None,
        frame_times_ms: Samples::default(),
        switches: Default::default(),
        gpu_frame_times_ms: Samples::default(),
        cpu: CpuProfile::default(),
        geometry,
        scene_feed,
        forced_recreation_done: false,
        imported_scene,
        terrain,
        triangle_scene,
        ladders,
    };
    // Closing before the first tick must still have a consistent origin.
    app.remember_scene_tick()?;
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error.take() {
        return Err(error.into());
    }
    check_window_completion(
        &app.args,
        app.frames,
        app.captured,
        app.forced_recreation_done,
    )?;
    let preview = app.preview.take();
    let stats = preview
        .as_ref()
        .map(|world| {
            world.complete(
                app.renderer.as_mut().ok_or("Missing preview renderer")?,
                app.frames,
            )
        })
        .transpose()?;
    // Drain and destroy Vulkan before publishing the report and any requested PNG.
    if let (Some(info), Some(renderer)) = (&mut app.gpu, &mut app.renderer) {
        renderer.finish_gpu_times(&mut app.gpu_frame_times_ms)?;
        renderer.update_budget(true);
        info.before_shutdown = Some(renderer.allocation_ledger().snapshot());
    }
    app.renderer.take();
    let mut character_world = preview
        .zip(stats)
        .map(|(world, stats)| world.publish(stats))
        .transpose()?;
    if app.args.switch_smoke {
        character_world.as_mut().ok_or("Missing character report")?["switches"] =
            app.switches.report();
    }
    let player_report = app.player_report();
    let scene_save = app.take_scene_save(binding)?;
    finish(
        &app.args,
        app.world,
        native_host::save::LocalPlayer {
            player: app.player,
            desired: app.stance_controls.desired(),
            life: app.life,
            gestures: app.gestures,
            yaw: app.yaw.radians(),
            pitch: app.pitch,
        },
        plan,
        &app.simulator,
        RunOutcome {
            frames: app.frames,
            scene_load_ms,
            gpu: app.gpu,
            frame_times_ms: app.frame_times_ms,
            gpu_frame_times_ms: app.gpu_frame_times_ms,
            cpu: app.cpu,
            input_overflows: app.inputs.overflows,
            player: Some(player_report),
            scene: app.imported_scene.as_ref(),
            scene_save,
            character_world,
        },
    )
}

fn check_window_completion(
    args: &Args,
    frames: u64,
    captured: bool,
    forced_recreation_done: bool,
) -> Result<(), &'static str> {
    if args.frames.is_some_and(|limit| frames < limit) {
        return Err("Window closed before requested frame count");
    }
    if args.capture.is_some() && !captured {
        return Err("Window closed before a Vulkan frame could be captured");
    }
    if args.recreate_at_frame.is_some() && !forced_recreation_done {
        return Err("Window closed without the swapchain rebuild requested by --recreate-at-frame");
    }
    Ok(())
}

fn physics_data(s: &SceneCache) -> native_engine::simulation::geometry::MapData {
    use native_engine::simulation::geometry::{LadderData, MapData, TerrainData};
    MapData {
        spawn: s.spawn,
        terrain: TerrainData {
            origin: s.terrain.origin,
            spacing: s.terrain.spacing,
            dimensions: s.terrain.dimensions,
            heights: s.terrain.heights.clone(),
        },
        box_colliders: s.box_colliders.clone(),
        triangle_colliders: s.triangle_colliders.clone(),
        ladders: s
            .ladders
            .iter()
            .map(|l| LadderData {
                anchor: l.anchor,
                center: l.center,
                half_extents: l.half_extents,
                axes: l.axes,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked_args(flags: &str) -> Args {
        let args =
            Args::try_parse_from(["client"].into_iter().chain(flags.split_whitespace())).unwrap();
        args.check_frame_bounds().unwrap();
        args
    }

    #[test]
    fn normal_and_smoke_launches_preserve_window_defaults() {
        for flags in [
            "",
            "--validation",
            "--frames 1 --player-smoke",
            "--scene scene.json --frames 90 --player-smoke --recreate-at-frame 30",
        ] {
            let args = checked_args(flags);
            assert!(!args.headless);
            assert_eq!(args.ticks, 120);
            assert_eq!((args.width, args.height), (1280, 720));
            check_window_completion(
                &args,
                args.frames.unwrap_or(0),
                false,
                args.recreate_at_frame.is_some(),
            )
            .unwrap();
        }
    }

    #[test]
    fn audio_tests_and_headless_reject_explicit_window_options() {
        for mode in ["--audio-self-test", "--audio-bank-test bank", "--headless"] {
            let args = ["client"].into_iter().chain(mode.split_whitespace());
            assert!(Args::try_parse_from(args.clone()).is_ok(), "{mode}");
            for flag in [
                "--validation",
                "--gpu-timing",
                "--uncapped",
                "--frames-in-flight 1",
                "--frames-in-flight 2",
                "--frames 1",
                "--player-smoke",
                "--realtime-player-smoke",
                "--smoke-move-ticks 1",
                "--stance-smoke crouch",
                "--recreate-at-frame 1",
                "--capture-at-frame 0",
                "--capture a.png",
                "--gpu-memory-mib 64",
                "--width 1280",
                "--height 720",
                "--scene scene.json",
                "--outline-quality low",
                "--interact-key f",
                "--lean-keys Q,E",
            ] {
                let result = Args::try_parse_from(args.clone().chain(flag.split_whitespace()));
                assert!(
                    matches!(result, Err(e) if e.kind() == clap::error::ErrorKind::ArgumentConflict),
                    "{mode} {flag}"
                );
            }
        }
    }

    #[test]
    fn explicit_ticks_require_headless_even_if_another_flag_excludes_it() {
        for flags in [
            "",
            "--frames 2",
            "--validation",
            "--scene scene.json",
            "--audio-self-test",
            "--audio-bank-test bank",
        ] {
            let argv = ["client", "--ticks=120"]
                .into_iter()
                .chain(flags.split_whitespace());
            assert!(Args::try_parse_from(argv).is_err(), "{flags}");
        }
    }

    #[test]
    fn character_capture_still_accepts_validation() {
        let args = checked_args(&format!(
            "--character-capture-cache cache --character-frame-nodes 2,3 \
             --character-expected-generation {} --character-skin-ordinal 0 \
             --character-png frame.png --validation",
            "01".repeat(32)
        ));
        assert!(args.validation);
    }

    #[test]
    fn probes_require_a_finite_run_and_capture_needs_a_destination() {
        for flags in [
            "--capture a.png --capture-at-frame 0",
            "--frames 1 --capture-at-frame 0",
            "--recreate-at-frame 1",
            "--headless --validation",
        ] {
            let argv = ["client"].into_iter().chain(flags.split_whitespace());
            assert!(Args::try_parse_from(argv).is_err(), "{flags}");
        }
    }

    #[test]
    fn capture_can_target_the_only_frame() {
        let args = checked_args("--frames 1 --capture a.png --capture-at-frame 0");
        check_window_completion(&args, 1, true, false).unwrap();
        assert!(check_window_completion(&args, 1, false, false).is_err());
    }

    #[test]
    fn reaching_frame_limit_is_not_proof_of_recreation() {
        let args = checked_args(
            "--frames 2 --player-smoke --validation --frames-in-flight 2 --gpu-timing \
             --recreate-at-frame 1 --capture a.png --capture-at-frame 1",
        );
        check_window_completion(&args, 2, true, true).unwrap();
        assert!(
            check_window_completion(&args, 2, true, false)
                .unwrap_err()
                .contains("--recreate-at-frame")
        );
        assert!(check_window_completion(&args, 1, true, true).is_err());
        assert!(check_window_completion(&args, 2, false, true).is_err());
    }
}
