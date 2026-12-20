//! Validate data and construct the runtime before entering the event loop.
use super::*;

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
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
            std::fs::write(path, &json)?;
        }
        println!("{json}");
        return Ok(());
    }
    if args.audio_self_test {
        let report = audio::self_test().map_err(std::io::Error::other)?;
        let json = serde_json::to_string_pretty(&report)?;
        if let Some(path) = &args.report {
            std::fs::write(path, &json)?;
        }
        println!("{json}");
        return Ok(());
    }
    let mut preview = Preview::prepare(&args)?;
    let mut menu = gesture_menu::Menu::load(&args, preview.as_mut())?;
    let dashboard = dashboard::Dashboard::load(&args, &mut menu, preview.as_mut())?;
    let gestures = held_actions::bind(dashboard.gesture_rules(), preview.as_mut())?;
    let scene_bytes = args
        .scene
        .as_deref()
        .map(|path| {
            audio::contacts::read_bounded(path, native_assets::cache::MAX_CACHE_BYTES)
                .map_err(std::io::Error::other)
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
    let mut world = if let Some(scene) = &imported_scene {
        let mut world = World::demo(42, 0);
        world.obstacles = scene
            .box_colliders
            .iter()
            .map(|b| Aabb {
                min: b[0],
                max: b[1],
            })
            .collect();
        world
    } else if let Some(path) = &args.load {
        native_host::save::load(path)?
    } else {
        World::demo(42, 64)
    };
    let simulator = Simulator::new(args.workers as usize)?;
    if args.headless {
        let mut world = world;
        let mut outcome = RunOutcome::default();
        for _ in 0..args.ticks {
            let start = Samples::start(args.report.is_some());
            simulator.step(&mut world);
            outcome.cpu.tick.stop(start);
        }
        return finish(&args, world, &simulator, outcome);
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
    let terrain = imported_scene
        .as_ref()
        .map(|s| {
            HeightField::new(
                s.terrain.origin,
                s.terrain.spacing,
                s.terrain.dimensions,
                s.terrain.heights.clone(),
            )
        })
        .transpose()?;
    let triangle_scene = imported_scene
        .as_ref()
        .map(|s| StaticTriangleScene::new(s.triangle_colliders.clone()))
        .transpose()?;
    let ladders = imported_scene
        .as_ref()
        .map(|s| {
            s.ladders
                .iter()
                .map(|l| LadderVolume::new(l.anchor, l.center, l.half_extents, l.axes))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    let player = if let (Some(scene), Some(terrain)) = (&imported_scene, &terrain) {
        Player::spawn_on_terrain(scene.spawn, terrain)
    } else {
        Player::spawn([0., 0., 10.])
    };
    if let Some(triangles) = &triangle_scene {
        let capsule = player.collision_capsule()?;
        if triangles.first_overlap_capsule(&capsule).is_some() {
            return Err(
                "Imported spawn intersects a static mesh; repair/reimport the scene before playing"
                    .into(),
            );
        }
        if capsule
            .sweep_candidates(&world.obstacles, [0.; 3])
            .any(|(_, b)| capsule.overlaps_aabb(b))
        {
            return Err("Imported spawn intersects an original box collider".into());
        }
    }
    let yaw = imported_scene
        .as_ref()
        .map_or(0., |s| s.yaw_degrees.to_radians());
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
    let pitch = if args.player_view.is_some() {
        -0.06
    } else {
        -0.12
    };
    let mut app = App {
        interaction_aim: camera::third::Follow::new(
            args.player_view.unwrap_or(camera::third::Start::First),
        ),
        health_feedback: Default::default(),
        vision: vision::VisionInput::new(args.loot_seed.or_else(|| args.player_smoke.then_some(0))),
        args,
        world,
        simulator,
        renderer: None,
        gestures,
        preview,
        window: None,
        keys: HashSet::new(),
        player,
        life: Default::default(),
        motion_sound: MotionSoundTracker::new(0.0)?,
        motion_sound_errors: 0,
        playback,
        contacts,
        source_ground,
        audio_listener,
        camera_motion,
        camera_height: CameraHeight::new(initial_eye_height),
        stance_controls: StanceControls::default(),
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
        maximum_foot_height: 0.,
        jumps_started: 0,
        climb_ticks: 0,
        ladder_attachments: 0,
        ladder_exits: 0,
        climb_up_distance: 0.,
        last_scripted_frame: None,
        last_title: Instant::now(),
        fps_counter: FpsCounter::new(true),
        yaw,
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
    event_loop.run_app(&mut app)?;
    if let Some(error) = app.error.take() {
        return Err(error.into());
    }
    if app.args.frames.is_some_and(|limit| app.frames < limit) {
        return Err("Window closed before requested frame count".into());
    }
    if app.args.capture.is_some() && !app.captured {
        return Err("Window closed before a Vulkan frame could be captured".into());
    }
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
    finish(
        &app.args,
        app.world,
        &app.simulator,
        RunOutcome {
            frames: app.frames,
            gpu: app.gpu,
            frame_times_ms: app.frame_times_ms,
            gpu_frame_times_ms: app.gpu_frame_times_ms,
            cpu: app.cpu,
            input_overflows: app.inputs.overflows,
            player: Some(player_report),
            scene: app.imported_scene.as_ref(),
            character_world,
        },
    )
}
