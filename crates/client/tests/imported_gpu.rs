use native_assets::cache::{
    Instance, Ladder, RenderVertex, SCHEMA, SceneCache, Terrain, TextureLayer,
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// A synthetic import exercises both texture-array layers without distributing
/// original resources. White vertex colours ensure the observed red/yellow can
/// only come from the uploaded textures, rather than a CPU colour substitute.
fn imported_fixture() -> SceneCache {
    let vertex = |position, uv, texture| RenderVertex {
        position,
        color: [1.; 3],
        uv,
        texture,
    };
    let floor = [
        [-32., 5., -32.],
        [-32., 5., 32.],
        [32., 5., 32.],
        [-32., 5., -32.],
        [32., 5., 32.],
        [32., 5., -32.],
    ];
    let triangle = [[-4., 5., -12.], [4., 5., -12.], [0., 11., -12.]];
    let mut vertices: Vec<_> = floor
        .into_iter()
        .map(|p| vertex(p, [(p[0] + 32.) / 64., (p[2] + 32.) / 64.], 0))
        .collect();
    vertices.extend(
        triangle
            .into_iter()
            .zip([[0., 0.], [1., 0.], [0.5, 1.]])
            .map(|(p, uv)| vertex(p, uv, 1)),
    );
    SceneCache {
        schema: SCHEMA,
        map: "synthetic-import-regression".into(),
        sdk_revision: "synthetic".into(),
        source_version: "synthetic".into(),
        rights_status: "synthetic-test-data".into(),
        sources: vec![],
        terrain: Terrain {
            origin: [-32.; 2],
            spacing: 64.,
            dimensions: [2; 2],
            heights: vec![5.; 4],
        },
        spawn: [0., 5., 10.],
        yaw_degrees: 0.,
        vertices,
        terrain_vertices: 6,
        texture_side: 1,
        textures: vec![
            TextureLayer {
                id: "synthetic/solid-red-terrain".into(),
                rgba: vec![255, 0, 0, 255],
            },
            TextureLayer {
                id: "synthetic/solid-yellow-model".into(),
                rgba: vec![255, 255, 0, 255],
            },
        ],
        instances: vec![Instance {
            id: "synthetic/triangle/1".into(),
            asset_guid: "1".repeat(32),
            asset_name: "synthetic-yellow-triangle".into(),
            vertices: [6, 9],
        }],
        box_colliders: vec![],
        triangle_colliders: vec![triangle],
        ladders: vec![],
        diagnostics: vec![],
    }
}

/// A front-facing, heavily minified checker must converge to the linear-light
/// average. A solid blue foreground triangle has the opposite winding, so its
/// complete absence verifies real raster culling rather than a report string.
fn texture_filtering_fixture() -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = "synthetic-mip-filtering-and-backface-culling".into();
    scene.texture_side = 64;
    scene.textures = vec![
        TextureLayer {
            id: "synthetic/solid-red-terrain".into(),
            rgba: [255, 0, 0, 255].repeat(64 * 64),
        },
        TextureLayer {
            id: "synthetic/minified-black-white-checker".into(),
            rgba: (0..64)
                .flat_map(|y| {
                    (0..64).flat_map(move |x| {
                        let value = if (x + y) % 2 == 0 { 0 } else { 255 };
                        [value, value, value, 255]
                    })
                })
                .collect(),
        },
        TextureLayer {
            id: "synthetic/solid-blue-reverse-face".into(),
            rgba: [0, 0, 255, 255].repeat(64 * 64),
        },
    ];
    for (vertex, uv) in scene.vertices[6..9]
        .iter_mut()
        .zip([[0., 0.], [64., 0.], [32., 64.]])
    {
        vertex.uv = uv;
    }
    for (position, uv) in [[-4., 6., -6.], [-3., 9., -6.], [-2., 6., -6.]]
        .into_iter()
        .zip([[0., 0.], [0.5, 1.], [1., 0.]])
    {
        scene.vertices.push(RenderVertex {
            position,
            color: [1.; 3],
            uv,
            texture: 2,
        });
    }
    scene.instances[0].asset_name = "synthetic-minified-checker".into();
    scene.instances.push(Instance {
        id: "synthetic/reverse-face/1".into(),
        asset_guid: "5".repeat(32),
        asset_name: "synthetic-blue-reverse-face".into(),
        vertices: [9, 12],
    });
    scene
}

/// A separate semantic ladder and a thin physical landing, with clear headroom.
/// The script approaches at ground level, climbs, then steps over the 0.15 m lip.
/// Both its collider and visible upper face have the same 2.65 m landing height.
fn ladder_fixture() -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = "synthetic-ladder-top-out".into();
    scene.terrain.heights.fill(0.);
    scene.spawn = [0., 0., 1.1];
    scene.vertices.truncate(scene.terrain_vertices);
    for vertex in &mut scene.vertices {
        vertex.position[1] = 0.;
    }
    let platform = [
        [-2., 2.65, -12.],
        [-2., 2.65, -0.1],
        [2., 2.65, -0.1],
        [-2., 2.65, -12.],
        [2., 2.65, -0.1],
        [2., 2.65, -12.],
    ];
    scene
        .vertices
        .extend(platform.into_iter().map(|position| RenderVertex {
            position,
            color: [1.; 3],
            uv: [(position[0] + 2.) / 4., (position[2] + 12.) / 11.9],
            texture: 1,
        }));
    scene.instances = vec![Instance {
        id: "synthetic/platform/1".into(),
        asset_guid: "2".repeat(32),
        asset_name: "synthetic-ladder-landing".into(),
        vertices: [6, 12],
    }];
    scene.triangle_colliders.clear();
    scene.box_colliders = vec![[[-2., 2.4, -12.], [2., 2.65, -0.1]]];
    // Axis 1 is the front/back surface normal; axis 2 is the upright ladder.
    // This trigger is intentionally absent from the blocking collision lists.
    scene.ladders = vec![Ladder {
        id: "synthetic/ladder/1".into(),
        instance_id: "synthetic/platform/1".into(),
        anchor: [0., 1.5, 0.],
        center: [0., 1.5, 0.],
        half_extents: [0.575, 0.075, 1.5],
        axes: [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
    }];
    scene
}

/// A physical low roof with matching visible faces. Its entrance leaves the
/// initial standing body outside; lowering starts just before the camera passes
/// the edge, so this also exercises camera clearance during its height blend.
fn stance_fixture(mode: &str, clearance: f32) -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = format!("synthetic-{mode}-clearance");
    scene.terrain.heights.fill(0.);
    scene.spawn = [0., 0., 0.45];
    scene.vertices.truncate(scene.terrain_vertices);
    for vertex in &mut scene.vertices {
        vertex.position[1] = 0.;
    }
    let bounds = [[-2., clearance, -7.], [2., clearance + 0.25, 0.]];
    append_box_geometry(&mut scene, bounds);
    scene.instances = vec![Instance {
        id: format!("synthetic/{mode}-ceiling/1"),
        asset_guid: "3".repeat(32),
        asset_name: format!("synthetic-{mode}-ceiling"),
        vertices: [6, 42],
    }];
    scene.triangle_colliders.clear();
    scene.box_colliders = vec![bounds];
    scene.ladders.clear();
    scene
}

fn append_box_geometry(scene: &mut SceneCache, bounds: [[f32; 3]; 2]) {
    let corners: [[f32; 3]; 8] = std::array::from_fn(|bits| {
        std::array::from_fn(|axis| bounds[usize::from(bits & (1 << axis) != 0)][axis])
    });
    for face in [
        [0, 4, 6, 2],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 2, 3, 1],
        [4, 5, 7, 6],
    ] {
        for (corner, uv) in [face[0], face[1], face[2], face[0], face[2], face[3]]
            .into_iter()
            .zip([[0., 0.], [1., 0.], [1., 1.], [0., 0.], [1., 1.], [0., 1.]])
        {
            scene.vertices.push(RenderVertex {
                position: corners[corner],
                color: [1.; 3],
                uv,
                texture: 1,
            });
        }
    }
}

/// A tabletop at the measured original rise, with its .125 m thickness and
/// four physical legs. No skill or jump-height modifier is supplied to play.
fn table_jump_fixture() -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = "synthetic-base-jump-table".into();
    scene.terrain.heights.fill(0.);
    scene.spawn = [0., 0., 1.1];
    scene.vertices.truncate(scene.terrain_vertices);
    for vertex in &mut scene.vertices {
        vertex.position[1] = 0.;
    }
    scene.triangle_colliders.clear();
    scene.ladders.clear();
    scene.box_colliders = vec![[[-2., 1.0625, -8.], [2., 1.1875, -4.]]];
    for [x0, x1] in [[-2., -1.75], [1.75, 2.]] {
        for [z0, z1] in [[-8., -7.75], [-4.25, -4.]] {
            scene.box_colliders.push([[x0, 0., z0], [x1, 1.0625, z1]]);
        }
    }
    for bounds in scene.box_colliders.clone() {
        append_box_geometry(&mut scene, bounds);
    }
    scene.instances = vec![Instance {
        id: "synthetic/table/1".into(),
        asset_guid: "4".repeat(32),
        asset_name: "synthetic-1.1875m-table".into(),
        vertices: [6, 186],
    }];
    scene
}

struct ImportedGpuRun {
    _temp: tempfile::TempDir,
    report: serde_json::Value,
    capture_path: PathBuf,
}

fn run_imported_gpu(scene: SceneCache) -> ImportedGpuRun {
    run_imported_gpu_script(scene, 90, &[])
}

fn run_imported_gpu_script(scene: SceneCache, frames: u64, script_args: &[&str]) -> ImportedGpuRun {
    let temp = tempfile::Builder::new()
        .prefix("native imported scene ' & Русский ")
        .tempdir()
        .expect("create isolated imported GPU test directory");
    let scene_path = temp.path().join("scene ' & Русский.json");
    let capture_path = temp.path().join("frame.png");
    let report_path = temp.path().join("report.json");
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    scene
        .save_new(&scene_path)
        .expect("write valid synthetic scene cache");
    let mut child = Command::new(env!("CARGO_BIN_EXE_native-client"))
        .current_dir(temp.path())
        .arg("--scene")
        .arg(&scene_path)
        .arg("--frames")
        .arg(frames.to_string())
        .args([
            "--player-smoke",
            "--validation",
            "--gpu-timing",
            "--workers",
            "2",
            "--recreate-at-frame",
            "30",
            "--width",
            "640",
            "--height",
            "360",
        ])
        .args(script_args)
        .arg("--capture")
        .arg(&capture_path)
        .arg("--report")
        .arg(&report_path)
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).expect("create stdout log"))
        .stderr(File::create(&stderr_path).expect("create stderr log"))
        .spawn()
        .expect("start native-client with imported scene");
    // Files avoid pipe deadlocks if validation produces a large error log.
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().expect("check imported GPU child status") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "Imported Vulkan child exceeded 90 seconds\nstdout:\n{}\nstderr:\n{}",
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default(),
            );
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(&stdout_path).expect("read child stdout");
    let stderr = fs::read_to_string(&stderr_path).expect("read child stderr");
    assert!(
        status.success(),
        "Imported Vulkan child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let report_text = fs::read_to_string(&report_path).expect("GPU run wrote JSON report");
    let report: serde_json::Value =
        serde_json::from_str(&report_text).expect("GPU report is valid JSON");
    println!("Imported GPU report:\n{report_text}");
    assert_eq!(report["gpu_timing_requested"], true);
    let average = report
        .get("average_gpu_ms")
        .expect("GPU timing average is reported");
    if let Some(average) = average.as_f64() {
        assert!(average.is_finite() && average > 0.);
        assert!(report["gpu_measured_frames"].as_u64().unwrap() > 0);
        let p99 = report["p99_gpu_ms"]
            .as_f64()
            .expect("GPU timing percentile is reported");
        assert!(p99.is_finite() && p99 >= 0.);
    } else {
        assert!(
            average.is_null(),
            "unsupported timestamp timing must be explicit"
        );
        assert_eq!(report["gpu_measured_frames"], 0);
        assert!(
            report
                .get("gpu_timestamp_scope")
                .expect("GPU timestamp scope is reported")
                .is_null()
        );
    }

    ImportedGpuRun {
        _temp: temp,
        report,
        capture_path,
    }
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn imported_scene_keeps_textures_resident_and_player_on_its_heightfield() {
    let run = run_imported_gpu(imported_fixture());
    let report = &run.report;
    assert_eq!(report["mode"], "vulkan");
    assert_eq!(report["validation_enabled"], true);
    assert_eq!(report["validation_errors"], 0);
    assert_eq!(report["presented_frames"], 90);
    assert_eq!(report["bodies"], 0, "import must not add demo bodies");
    assert_eq!(report["forced_swapchain_recreation"], true);
    assert!(report["swapchain_builds"].as_u64().unwrap() >= 2);
    let mesh = &report["mesh"];
    assert_eq!(mesh["static_vertices"], 9);
    assert_eq!(mesh["dynamic_vertices"], 0);
    assert_eq!(mesh["static_geometry_builds"], 1);
    assert_eq!(mesh["dynamic_geometry_builds"], 0);
    assert_eq!(mesh["static_uploads"], 1);
    assert_eq!(mesh["dynamic_uploads"], 0);
    assert_eq!(
        mesh["uploaded_vertex_bytes"].as_u64().unwrap(),
        9 * report["vertex_stride"].as_u64().unwrap(),
        "immutable imported vertices must be written once, including swapchain recreation"
    );
    let player = &report["player"];
    assert_eq!(player["scripted"], true);
    assert_eq!(player["ticks"], 90);
    assert!(player["horizontal_distance"].as_f64().unwrap() > 5.);
    assert!(
        player["maximum_foot_height"].as_f64().unwrap() > 5.5,
        "player must jump above the imported terrain's five-meter elevation"
    );
    assert_eq!(player["jumps_started"], 1);
    assert_eq!(player["grounded"], true);
    let position = player["position"].as_array().unwrap();
    assert!(
        (position[1].as_f64().unwrap() - 5.).abs() < 0.0001,
        "player must land on the imported heightfield rather than the demo floor"
    );
    let camera = player["camera_position"].as_array().unwrap();
    assert_eq!(position[0], camera[0]);
    assert_eq!(position[2], camera[2]);
    assert!(
        (camera[1].as_f64().unwrap()
            - position[1].as_f64().unwrap()
            - f64::from(native_engine::player::PLAYER_EYE_HEIGHT))
        .abs()
            < 0.00001
    );

    let decoder = png::Decoder::new(BufReader::new(
        File::open(&run.capture_path).expect("GPU run wrote PNG capture"),
    ));
    let mut reader = decoder.read_info().expect("decode PNG header");
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .expect("captured PNG has representable output size")
    ];
    let info = reader
        .next_frame(&mut pixels)
        .expect("decode captured frame");
    assert!(info.width >= 320 && info.height >= 200);
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let pixels = &pixels[..info.buffer_size()];
    let mut red = 0;
    let mut yellow = 0;
    for rgba in pixels.as_chunks::<4>().0 {
        assert_eq!(rgba[3], 255, "imported frame must be fully opaque");
        red += usize::from(rgba[0] > 200 && rgba[1] < 40 && rgba[2] < 40);
        yellow += usize::from(rgba[0] > 200 && rgba[1] > 200 && rgba[2] < 40);
    }
    println!("Imported texture pixels: {red} red ground, {yellow} yellow model");
    let pixel_count = pixels.len() / 4;
    assert!(
        red * 100 >= pixel_count,
        "at least 1% of the capture must show texture layer 0 (red heightfield)"
    );
    assert!(
        yellow * 500 >= pixel_count,
        "at least 0.2% of the capture must show texture layer 1 (yellow model)"
    );
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn imported_mips_filter_distant_checker_and_cull_reverse_faces_after_recreation() {
    let run = run_imported_gpu(texture_filtering_fixture());
    let report = &run.report;
    assert_eq!(report["mode"], "vulkan");
    assert_eq!(report["validation_enabled"], true);
    assert_eq!(report["validation_errors"], 0);
    assert_eq!(report["presented_frames"], 90);
    assert_eq!(report["bodies"], 0);
    assert_eq!(report["cull_mode"], "BACK");
    assert_eq!(report["forced_swapchain_recreation"], true);
    assert!(report["swapchain_builds"].as_u64().unwrap() >= 2);
    let texture = &report["texture_upload"];
    assert_eq!(texture["side"], 64);
    assert_eq!(texture["layers"], 3);
    assert_eq!(texture["mip_levels"], 7);
    assert_eq!(texture["upload_bytes"], 65_532);
    let anisotropy = texture["anisotropy"].as_f64().unwrap();
    assert!((1.0..=8.0).contains(&anisotropy));
    let mesh = &report["mesh"];
    assert_eq!(mesh["static_vertices"], 12);
    assert_eq!(mesh["dynamic_vertices"], 0);
    assert_eq!(mesh["static_geometry_builds"], 1);
    assert_eq!(mesh["dynamic_geometry_builds"], 0);
    assert_eq!(mesh["static_uploads"], 1);
    assert_eq!(mesh["dynamic_uploads"], 0);
    assert_eq!(
        mesh["uploaded_vertex_bytes"].as_u64().unwrap(),
        12 * report["vertex_stride"].as_u64().unwrap(),
    );

    let decoder = png::Decoder::new(BufReader::new(
        File::open(&run.capture_path).expect("GPU run wrote filtering capture"),
    ));
    let mut reader = decoder.read_info().expect("decode filtering PNG header");
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader
        .next_frame(&mut pixels)
        .expect("decode filtering frame");
    assert!(info.width >= 320 && info.height >= 200);
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let mut neutral = 0usize;
    let mut averaged_gray = 0usize;
    let mut red = 0usize;
    let mut blue = 0usize;
    for rgba in pixels[..info.buffer_size()].as_chunks::<4>().0 {
        assert_eq!(rgba[3], 255);
        red += usize::from(rgba[0] > 200 && rgba[1] < 40 && rgba[2] < 40);
        blue += usize::from(rgba[2] > 200 && rgba[0] < 40 && rgba[1] < 40);
        if rgba[0].abs_diff(rgba[1]) <= 4 && rgba[1].abs_diff(rgba[2]) <= 4 {
            neutral += 1;
            averaged_gray += usize::from(rgba[..3].iter().all(|c| (175..=201).contains(c)));
        }
    }
    let pixel_count = info.buffer_size() / 4;
    println!(
        "Filtering pixels: {red} red, {neutral} checker, {averaged_gray} near sRGB188, {blue} blue"
    );
    assert!(
        red * 100 >= pixel_count,
        "red texture layer must remain visible"
    );
    assert!(
        neutral * 500 >= pixel_count,
        "the checker triangle must remain visible"
    );
    // At least 95% of the visible checker must converge near encoded linear
    // 0.5 (sRGB188). Merely finding some gray pixels would also pass an aliased
    // level-zero checker because bilinear sampling occasionally averages it.
    assert!(
        averaged_gray * 100 >= neutral * 95,
        "distant checker must converge to its linear-light mip average",
    );
    assert_eq!(blue, 0, "reverse-facing foreground triangle must be culled");
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn imported_ladder_climbs_and_steps_onto_landing_through_swapchain_recreation() {
    let run = run_imported_gpu(ladder_fixture());
    let report = &run.report;
    assert_eq!(report["mode"], "vulkan");
    assert_eq!(report["validation_enabled"], true);
    assert_eq!(report["validation_errors"], 0);
    assert_eq!(report["presented_frames"], 90);
    assert_eq!(report["bodies"], 0);
    assert_eq!(report["forced_swapchain_recreation"], true);
    assert!(report["swapchain_builds"].as_u64().unwrap() >= 2);
    assert_eq!(report["scene"]["cache_schema"], SCHEMA);
    assert_eq!(report["scene"]["ladders"], 1);
    assert_eq!(report["scene"]["box_colliders"], 1);
    let mesh = &report["mesh"];
    assert_eq!(mesh["static_vertices"], 12);
    assert_eq!(mesh["dynamic_vertices"], 0);
    assert_eq!(mesh["static_geometry_builds"], 1);
    assert_eq!(mesh["dynamic_geometry_builds"], 0);
    assert_eq!(mesh["static_uploads"], 1);
    assert_eq!(mesh["dynamic_uploads"], 0);
    assert_eq!(
        mesh["uploaded_vertex_bytes"].as_u64().unwrap(),
        12 * report["vertex_stride"].as_u64().unwrap(),
    );
    let player = &report["player"];
    assert_eq!(player["scripted"], true);
    assert_eq!(player["ticks"], 90);
    assert!(player["ladder_attachments"].as_u64().unwrap() >= 1);
    assert!(player["climb_ticks"].as_u64().unwrap() > 0);
    assert!(player["ladder_exits"].as_u64().unwrap() >= 1);
    assert_eq!(player["climbing"], false);
    assert!(
        player
            .get("climbing_ladder")
            .expect("report includes ladder state")
            .is_null()
    );
    assert_eq!(player["grounded"], true);
    assert!(player["maximum_foot_height"].as_f64().unwrap() >= 2.65 - 0.0001);
    let position = player["position"].as_array().unwrap();
    assert!(
        (position[1].as_f64().unwrap() - 2.65).abs() < 0.0001,
        "climbing must finish on the physical landing, above the ground heightfield",
    );
    assert!(
        (-11.5..=-0.5).contains(&position[2].as_f64().unwrap()),
        "the player must exit the ladder and walk forward onto the landing",
    );
    assert!(
        run.capture_path.is_file(),
        "Vulkan run must capture its completed frame"
    );
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn imported_stances_pass_low_roofs_without_camera_clipping_or_extra_uploads() {
    for (mode, clearance, move_ticks, frames, eye, tick_counter) in [
        ("crouch", 1.5, 300, 420, 1.2, "crouch_ticks"),
        ("prone", 1.05, 600, 720, 0.35, "prone_ticks"),
    ] {
        let move_ticks = move_ticks.to_string();
        let run = run_imported_gpu_script(
            stance_fixture(mode, clearance),
            frames,
            &["--stance-smoke", mode, "--smoke-move-ticks", &move_ticks],
        );
        let report = &run.report;
        assert_eq!(report["mode"], "vulkan");
        assert_eq!(report["validation_enabled"], true);
        assert_eq!(report["validation_errors"], 0);
        assert_eq!(report["presented_frames"], frames);
        assert_eq!(report["bodies"], 0);
        assert_eq!(report["forced_swapchain_recreation"], true);
        assert!(report["swapchain_builds"].as_u64().unwrap() >= 2);
        assert_eq!(report["scene"]["cache_schema"], SCHEMA);
        assert_eq!(report["scene"]["ladders"], 0);
        assert_eq!(report["scene"]["box_colliders"], 1);
        let mesh = &report["mesh"];
        assert_eq!(mesh["static_vertices"], 42);
        assert_eq!(mesh["dynamic_vertices"], 0);
        assert_eq!(mesh["static_geometry_builds"], 1);
        assert_eq!(mesh["dynamic_geometry_builds"], 0);
        assert_eq!(mesh["static_uploads"], 1);
        assert_eq!(mesh["dynamic_uploads"], 0);
        assert_eq!(
            mesh["uploaded_vertex_bytes"].as_u64().unwrap(),
            42 * report["vertex_stride"].as_u64().unwrap(),
        );
        let player = &report["player"];
        assert_eq!(player["scripted"], true);
        assert_eq!(player["ticks"], frames);
        assert_eq!(player["jumps_started"], 0);
        assert_eq!(player["stance"], "stand");
        assert_eq!(player["collider_height"], 2.0);
        assert!(player["stance_changes"].as_u64().unwrap() >= 2);
        assert!(player["blocked_stand_attempts"].as_u64().unwrap() >= 1);
        assert!(player[tick_counter].as_u64().unwrap() > 0);
        assert_eq!(player["grounded"], true);
        let minimum_eye = player["minimum_camera_height"].as_f64().unwrap();
        assert!(
            (minimum_eye - eye).abs() < 0.03,
            "{mode} camera must settle at its SDK eye height: {minimum_eye}",
        );
        assert!(
            player["camera_ceiling_clamps"].as_u64().unwrap() > 0,
            "the close roof entrance must exercise camera clearance during its height blend",
        );
        assert_eq!(
            player["camera_clearance_violations"], 0,
            "independent near-view geometry checks must stay clear on every presented frame",
        );
        let position = player["position"].as_array().unwrap();
        assert!(position[0].as_f64().unwrap().abs() < 0.0001);
        assert!(position[1].as_f64().unwrap().abs() < 0.0001);
        assert!(
            position[2].as_f64().unwrap() < -7.4,
            "{mode} must finish beyond the roof with room to restore the full standing body",
        );
        let camera = player["camera_position"].as_array().unwrap();
        assert_eq!(position[0], camera[0]);
        assert_eq!(position[2], camera[2]);
        assert!(
            (camera[1].as_f64().unwrap() - position[1].as_f64().unwrap() - 1.75).abs() < 0.01,
            "camera must smoothly return to standing eye height after leaving the roof",
        );
        assert!(run.capture_path.is_file());
    }
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn base_jump_passes_table_edge_without_waiting_for_descent_or_extra_uploads() {
    let run = run_imported_gpu_script(table_jump_fixture(), 110, &["--smoke-move-ticks", "70"]);
    let report = &run.report;
    assert_eq!(report["mode"], "vulkan");
    assert_eq!(report["validation_enabled"], true);
    assert_eq!(report["validation_errors"], 0);
    assert_eq!(report["presented_frames"], 110);
    assert_eq!(report["bodies"], 0);
    assert_eq!(report["forced_swapchain_recreation"], true);
    assert!(report["swapchain_builds"].as_u64().unwrap() >= 2);
    assert_eq!(report["scene"]["box_colliders"], 5);
    assert_eq!(report["scene"]["ladders"], 0);
    let mesh = &report["mesh"];
    assert_eq!(mesh["static_vertices"], 186);
    assert_eq!(mesh["dynamic_vertices"], 0);
    assert_eq!(mesh["static_geometry_builds"], 1);
    assert_eq!(mesh["dynamic_geometry_builds"], 0);
    assert_eq!(mesh["static_uploads"], 1);
    assert_eq!(mesh["dynamic_uploads"], 0);
    assert_eq!(
        mesh["uploaded_vertex_bytes"].as_u64().unwrap(),
        186 * report["vertex_stride"].as_u64().unwrap(),
    );
    let player = &report["player"];
    assert_eq!(player["scripted"], true);
    assert_eq!(player["ticks"], 110);
    assert_eq!(player["jumps_started"], 1);
    assert_eq!(player["stance"], "stand");
    assert_eq!(player["grounded"], true);
    let maximum = player["maximum_foot_height"].as_f64().unwrap();
    assert!((1.1875 - 0.0001..1.6).contains(&maximum));
    let position = player["position"].as_array().unwrap();
    assert!(position[0].as_f64().unwrap().abs() < 0.0001);
    assert!(
        (position[1].as_f64().unwrap() - 1.1875).abs() < 0.0001,
        "the unskilled standing jump must finish on the tabletop, not at its side",
    );
    assert!(
        player["maximum_horizontal_stall_ticks"].as_u64().unwrap() <= 1,
        "capsule contact must not wait several fixed ticks for the jump apex",
    );
    // Unimpeded motion ends near -7.0667. Curved contact may redirect some
    // travel upward, but the old 0.55m loss from waiting at the box edge fails.
    assert!(
        (-7.068..=-6.816).contains(&position[2].as_f64().unwrap()),
        "rounded contact must preserve progress within the 0.25m traversal budget",
    );
    assert!(run.capture_path.is_file());
}
