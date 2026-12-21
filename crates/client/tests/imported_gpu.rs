use native_assets::cache::{
    Instance, Ladder, RenderVertex, SCHEMA, SceneCache, Terrain, TextureLayer,
};
pub use native_client::{
    inspect_projection, item_billboards, item_emitters, item_particle_draw, item_particle_stream,
    item_particles,
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

// Compile the production renderer in this test crate so the comparison uses
// its test-only switch without adding a client CLI or serialized report field.
#[allow(dead_code)]
#[path = "../src/highlight.rs"]
mod highlight;
#[allow(dead_code)]
#[path = "../src/projection.rs"]
mod projection;
#[allow(dead_code)]
#[path = "../src/renderer.rs"]
mod renderer;
#[allow(dead_code)]
#[path = "../src/scene.rs"]
mod scene;

// GPU-002 references remain CPU-only until DATA-001 and GPU-003 are ready.
#[path = "../../../docs/agents/agent-3/material-reference/verify.rs"]
mod material_reference;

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
    assert_eq!(report.get("ground_cull"), Some(&serde_json::Value::Null));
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

/// No source assets are required for the CI oracle. The triangle behind the
/// initial camera faces the opposite direction so a 180-degree turn has its
/// own visible object. The side triangles exercise work that can be removed.
fn frustum_fixture() -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = "synthetic-frustum-culling".into();
    for (name, positions) in [
        ("rear", [[4., 5., 30.], [-4., 5., 30.], [0., 11., 30.]]),
        (
            "right",
            [[116., 5., -12.], [124., 5., -12.], [120., 11., -12.]],
        ),
        (
            "left",
            [[-124., 5., -12.], [-116., 5., -12.], [-120., 11., -12.]],
        ),
    ] {
        let start = scene.vertices.len();
        scene
            .vertices
            .extend(positions.map(|position| RenderVertex {
                position,
                color: [1.; 3],
                uv: [0.; 2],
                texture: 1,
            }));
        scene.instances.push(Instance {
            id: format!("synthetic/frustum/{name}"),
            asset_guid: "6".repeat(32),
            asset_name: format!("synthetic-{name}-triangle"),
            vertices: [start, scene.vertices.len()],
        });
    }
    scene
}

struct FrustumWindow {
    window: Option<winit::window::Window>,
    dimensions: [u32; 2],
}

impl winit::application::ApplicationHandler for FrustumWindow {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                event_loop
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU-001 renderer verification")
                            .with_inner_size(winit::dpi::PhysicalSize::new(
                                self.dimensions[0],
                                self.dimensions[1],
                            )),
                    )
                    .expect("create culling verification window"),
            );
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _window_id: winit::window::WindowId,
        _event: winit::event::WindowEvent,
    ) {
    }
}

fn pump_frustum_window(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    event_loop.pump_app_events(Some(Duration::ZERO), window);
}

fn resize_frustum_window(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
    dimensions: [u32; 2],
) {
    let size = winit::dpi::PhysicalSize::new(dimensions[0], dimensions[1]);
    let _ = window.window.as_ref().unwrap().request_inner_size(size);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump_frustum_window(event_loop, window);
        if window.window.as_ref().unwrap().inner_size() == size {
            return;
        }
        assert!(Instant::now() < deadline, "requested resize did not arrive");
        thread::sleep(Duration::from_millis(2));
    }
}

fn draw_frustum_frame(
    renderer: &mut renderer::Renderer,
    geometry: &scene::SceneGeometry,
    window: &winit::window::Window,
    eye: glam::Vec3,
    target: glam::Vec3,
    capture: Option<&std::path::Path>,
    enabled: bool,
) -> renderer::PipelineCulling {
    for _ in 0..8 {
        let outcome = renderer
            .draw_for_culling_test(geometry, eye, target, capture, enabled)
            .expect("draw culling verification frame");
        // A suboptimal presentation may immediately rebuild the swapchain.
        let culling = renderer.pipeline_culling();
        if outcome.needs_recreate {
            renderer
                .recreate(window)
                .expect("recreate verification swapchain");
        }
        if outcome.presented {
            return culling;
        }
    }
    panic!("culling verification did not present after swapchain retries");
}

fn read_frustum_pixels(path: &std::path::Path) -> ([u32; 2], Vec<u8>) {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    pixels.truncate(info.buffer_size());
    ([info.width, info.height], pixels)
}

fn frustum_percentiles(samples: &[f64]) -> serde_json::Value {
    if samples.is_empty() {
        return serde_json::Value::Null;
    }
    assert!(
        samples
            .iter()
            .all(|sample| sample.is_finite() && *sample >= 0.)
    );
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let percentile = |p: usize| sorted[(sorted.len() * p).div_ceil(100).saturating_sub(1)];
    serde_json::json!({
        "samples": sorted.len(),
        "p50_ms": percentile(50),
        "p95_ms": percentile(95),
        "p99_ms": percentile(99),
    })
}

fn profile_frustum_preparation(
    geometry: &scene::SceneGeometry,
    eye: glam::Vec3,
    target: glam::Vec3,
    dimensions: [u32; 2],
) -> Vec<serde_json::Value> {
    use std::hint::black_box;
    const ITERATIONS: usize = 10_000;
    let matrix = glam::Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * glam::Mat4::look_at_rh(eye, target, glam::Vec3::Y);
    let mut measurements = Vec::new();
    for enabled in [false, true] {
        let mut ns_per_iteration = Vec::with_capacity(21);
        for _ in 0..21 {
            let start = Instant::now();
            for _ in 0..ITERATIONS {
                black_box(renderer::culling::for_each_object_draw(
                    black_box(geometry),
                    black_box(matrix),
                    black_box(enabled),
                    |range| {
                        black_box(range);
                    },
                ));
            }
            ns_per_iteration.push(start.elapsed().as_nanos() as f64 / ITERATIONS as f64);
        }
        ns_per_iteration.sort_by(f64::total_cmp);
        let percentile =
            |p: usize| ns_per_iteration[(ns_per_iteration.len() * p).div_ceil(100) - 1];
        measurements.push(serde_json::json!({
            "culling": enabled, "samples": ns_per_iteration.len(),
            "iterations_per_sample": ITERATIONS,
            "p50_ns": percentile(50), "p95_ns": percentile(95), "p99_ns": percentile(99),
        }));
    }
    measurements
}

fn profile_frustum_modes(
    event_loop: &mut winit::event_loop::EventLoop<()>,
    window: &mut FrustumWindow,
    cache: &SceneCache,
) -> serde_json::Value {
    const WARMUP: usize = 30;
    const SAMPLES: usize = 120;
    let geometry = scene::SceneGeometry::from_cache(cache).unwrap();
    let revision = geometry.static_revision();
    let mut renderer = renderer::Renderer::new(
        window.window.as_ref().unwrap(),
        false,
        false,
        true,
        Some(cache),
        true,
    )
    .expect("create renderer for validation-free, capture-free profile");
    assert_eq!(
        renderer.dimensions(),
        [1920, 1080],
        "profile requires actual1080p extent"
    );
    let eye = glam::Vec3::from_array(cache.spawn) + glam::Vec3::Y * 1.65;
    let yaw = cache.yaw_degrees.to_radians();
    let forward = glam::Vec3::new(yaw.sin(), 0., -yaw.cos());
    let mut blocks = Vec::new();
    let mut preparation = Vec::new();
    for (pose, direction) in [("front", forward), ("rear_180", -forward)] {
        preparation.push(serde_json::json!({
            "pose": pose,
            "measurements": profile_frustum_preparation(
                &geometry, eye, eye + direction, renderer.dimensions(),
            ),
        }));
        for repetition in 0..3 {
            // Alternating order reduces a one-direction thermal/order bias.
            for enabled in [false, true, true, false] {
                let mut wall_ms = Vec::with_capacity(SAMPLES);
                let mut gpu_ms = Vec::with_capacity(SAMPLES);
                for frame in 0..=WARMUP + SAMPLES {
                    pump_frustum_window(event_loop, window);
                    let start = Instant::now();
                    draw_frustum_frame(
                        &mut renderer,
                        &geometry,
                        window.window.as_ref().unwrap(),
                        eye,
                        eye + direction,
                        None,
                        enabled,
                    );
                    let wall = start.elapsed().as_secs_f64() * 1_000.;
                    if (WARMUP..WARMUP + SAMPLES).contains(&frame) {
                        wall_ms.push(wall);
                    }
                    // draw collects the PREVIOUS submission's timestamp. The
                    // final drain frame avoids attributing the prior mode's
                    // sample to this block or dropping this block's last one.
                    let gpu = renderer.take_gpu_frame_time_ms();
                    if (WARMUP + 1..=WARMUP + SAMPLES).contains(&frame)
                        && let Some(gpu) = gpu
                    {
                        gpu_ms.push(gpu);
                    }
                }
                blocks.push(serde_json::json!({
                    "pose": pose, "repetition": repetition, "culling": enabled,
                    "draw_wall": frustum_percentiles(&wall_ms),
                    "gpu_render": frustum_percentiles(&gpu_ms),
                    "draws": renderer.culling_stats_for_test(),
                }));
            }
        }
    }
    assert_eq!(geometry.static_revision(), revision);
    assert_eq!(geometry.static_builds, 1);
    assert_eq!(geometry.dynamic_builds, 0);
    assert_eq!(renderer.upload_stats().static_uploads, 1);
    assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
    assert_eq!(renderer.upload_stats().scene_maps, 1);
    assert!(renderer.upload_stats().skipped_maps >= 1);
    serde_json::json!({
        "task": "GPU-001", "scene": cache.map, "gpu": renderer.device_name(),
        "dimensions": renderer.dimensions(),
        "present_mode": format!("{:?}", renderer.present_mode()),
        "validation": false, "capture": false,
        "warmup_frames_per_block": WARMUP, "measured_frames_per_block": SAMPLES,
        "wall_scope": "draw call including fence/acquire/presentation; not isolated CPU work",
        "cpu_preparation_scope": "precomputed view-projection; frustum extraction, range planning and bounds tests with black-box range callback; percentiles of 21 batch means, excludes Vulkan recording/synchronization",
        "gpu_scope": "existing TOP_OF_PIPE..BOTTOM_OF_PIPE render timestamp queries; excludes readback",
        "static_uploads": renderer.upload_stats().static_uploads,
        "scene_maps": renderer.upload_stats().scene_maps,
        "maps_without_guard": renderer.upload_stats().scene_maps + renderer.upload_stats().skipped_maps,
        "dynamic_uploads": renderer.upload_stats().dynamic_uploads,
        "cpu_preparation": preparation,
        "blocks": blocks,
    })
}

/// GPU001_SCENE and GPU001_PROFILE are QA-harness inputs only; no runtime CLI,
/// cache schema, production report or shared client orchestration is changed.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn frustum_culling_matches_full_draws_after_rotation_and_resize() {
    let profile = std::env::var_os("GPU001_PROFILE").is_some();
    let actual = std::env::var_os("GPU001_SCENE")
        .map(|path| SceneCache::load(std::path::Path::new(&path)).unwrap());
    let mut builder = winit::event_loop::EventLoop::builder();
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }
    #[cfg(target_os = "linux")]
    {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_any_thread(true);
    }
    let mut event_loop = builder.build().expect("create one culling test event loop");
    let mut window = FrustumWindow {
        window: None,
        dimensions: if profile { [1920, 1080] } else { [640, 360] },
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump_frustum_window(&mut event_loop, &mut window);
        assert!(
            Instant::now() < deadline,
            "verification window did not resume"
        );
        thread::sleep(Duration::from_millis(2));
    }
    if profile {
        let cache = actual.unwrap_or_else(frustum_fixture);
        let report = profile_frustum_modes(&mut event_loop, &mut window, &cache);
        println!(
            "GPU001_PROFILE_JSON={}",
            serde_json::to_string(&report).unwrap()
        );
        return;
    }

    let temp = tempfile::Builder::new()
        .prefix("gpu001-frustum-")
        .tempdir()
        .unwrap();
    let fixture = frustum_fixture();
    let mut gap = fixture.clone();
    gap.instances.remove(1);
    let mut overlap = fixture.clone();
    overlap.instances[0].vertices[1] = overlap.vertices.len();
    let mut cases = vec![
        ("partitioned", fixture, false, true),
        ("gap", gap, true, true),
        ("overlap", overlap, true, true),
    ];
    if let Some(actual) = actual {
        cases.push(("original_read_only", actual, false, false));
    }
    let initial_errors = renderer::Renderer::validation_errors();
    assert_eq!(
        initial_errors, 0,
        "verification starts without validation errors"
    );
    let mut records = Vec::new();
    for (name, cache, fallback, synthetic) in cases {
        cache.validate().unwrap();
        resize_frustum_window(&mut event_loop, &mut window, [640, 360]);
        let geometry = scene::SceneGeometry::from_cache(&cache).unwrap();
        let revision = geometry.static_revision();
        let mut renderer = renderer::Renderer::new(
            window.window.as_ref().unwrap(),
            true,
            true,
            true,
            Some(&cache),
            true,
        )
        .expect("create validation-enabled culling renderer");
        let eye = glam::Vec3::from_array(cache.spawn) + glam::Vec3::Y * 1.65;
        let yaw = cache.yaw_degrees.to_radians();
        let forward = glam::Vec3::new(yaw.sin(), 0., -yaw.cos());
        let mut saw_culling = false;
        for (pose, direction, dimensions, force_recreate) in [
            ("front", forward, [640, 360], false),
            ("rear_180", -forward, [640, 360], false),
            ("recreated_front", forward, [640, 360], true),
            ("resized_portrait", forward, [360, 640], true),
        ] {
            resize_frustum_window(&mut event_loop, &mut window, dimensions);
            if force_recreate {
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
            }
            let mut captures = Vec::new();
            let mut stats = Vec::new();
            for enabled in [false, true] {
                pump_frustum_window(&mut event_loop, &mut window);
                let path = temp.path().join(format!("{name}-{pose}-{enabled}.png"));
                draw_frustum_frame(
                    &mut renderer,
                    &geometry,
                    window.window.as_ref().unwrap(),
                    eye,
                    eye + direction,
                    Some(&path),
                    enabled,
                );
                captures.push(read_frustum_pixels(&path));
                stats.push(renderer.culling_stats_for_test());
            }
            assert_eq!(captures[0].0, dimensions, "{name}/{pose} render dimensions");
            assert_eq!(
                captures[0], captures[1],
                "{name}/{pose} changed RGBA pixels"
            );
            assert!(captures[0].1.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            if synthetic {
                let yellow = captures[0]
                    .1
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[0] > 200 && p[1] > 200 && p[2] < 40)
                    .count();
                assert!(yellow > 40, "{name}/{pose} must show an actual model");
            }
            assert_eq!(stats[0].culled_objects, 0);
            assert_eq!(stats[0].culled_vertices, 0);
            assert_eq!(stats[0].submitted_vertices, cache.vertices.len());
            assert_eq!(stats[1].range_fallback, fallback);
            assert_eq!(
                stats[1].submitted_vertices + stats[1].culled_vertices,
                cache.vertices.len(),
            );
            if fallback {
                assert_eq!(stats[1].culled_objects, 0);
                assert_eq!(stats[1].culled_vertices, 0);
            }
            saw_culling |= stats[1].culled_objects > 0;
            records.push(serde_json::json!({
                "case": name, "pose": pose, "dimensions": dimensions,
                "identical_rgba": true, "full": stats[0], "culled": stats[1],
            }));
        }
        assert_eq!(
            saw_culling, !fallback,
            "{name} must exercise its intended path"
        );
        assert_eq!(geometry.static_revision(), revision);
        assert_eq!(geometry.static_builds, 1);
        assert_eq!(geometry.dynamic_builds, 0);
        assert_eq!(renderer.upload_stats().static_uploads, 1);
        assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
        assert_eq!(renderer.upload_stats().scene_maps, 1);
        assert!(renderer.upload_stats().skipped_maps >= 1);
        assert_eq!(
            renderer.upload_stats().bytes as usize,
            cache.vertices.len() * std::mem::size_of::<scene::Vertex>()
        );
        assert!(renderer.swapchain_builds() >= 3);
        if synthetic && !fallback {
            check_ground_culling(
                &mut renderer,
                &geometry,
                window.window.as_ref().unwrap(),
                eye,
                forward,
                temp.path(),
            );
        }
        drop(renderer);
        assert_eq!(renderer::Renderer::validation_errors(), initial_errors);
    }
    println!(
        "GPU001_PIXEL_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

// Reuse the synthetic camera after the existing pixel and upload comparisons.
// Mirrored triangles have opposite winding. Both must survive ground rasterization.
fn check_ground_culling(
    renderer: &mut renderer::Renderer,
    geometry: &scene::SceneGeometry,
    window: &winit::window::Window,
    eye: glam::Vec3,
    forward: glam::Vec3,
    directory: &std::path::Path,
) {
    use ash::vk::CullModeFlags as Cull;
    let shape = renderer::Attachment {
        // The ground basis maps (x, y, z) to (x, -z, y).
        vertices: vec![
            [-0.75, 0., 0.],
            [-0.125, 0., 0.],
            [-0.4375, 0., -1.],
            [0.75, 0., 0.],
            [0.125, 0., 0.],
            [0.4375, 0., -1.],
        ],
        indices: (0..6).collect(),
        colors: [[0, 0, 255, 255]; 3]
            .into_iter()
            .chain([[0, 255, 0, 255]; 3])
            .collect(),
        uv: vec![],
    };
    let models = renderer::GroundModels::new(std::iter::once((1, &shape)), &[]).unwrap();
    renderer.install_ground(models, None).unwrap();
    renderer
        .set_ground(
            &[renderer::GroundItem {
                id: 1,
                kind: 1,
                position: (eye + forward * 3. - glam::Vec3::Y * 0.5).to_array(),
                rotation: glam::Quat::IDENTITY,
            }],
            eye.to_array(),
            None,
            0.,
        )
        .unwrap();
    for phase in ["initial", "rebuilt"] {
        if phase == "rebuilt" {
            renderer.recreate(window).unwrap();
        }
        let before = renderer.pipeline_culling();
        assert_eq!(before.scene, Some(Cull::BACK));
        assert_eq!(before.ground, None);
        let path = directory.join(format!("ground-cull-{phase}.png"));
        let after = draw_frustum_frame(
            renderer,
            geometry,
            window,
            eye,
            eye + forward,
            Some(&path),
            true,
        );
        assert_eq!(after.scene, Some(Cull::BACK));
        assert_eq!(after.ground, Some(Cull::NONE));
        let ([width, height], bytes) = read_frustum_pixels(&path);
        // At the midline, both triangle interiors span |x|=0.28125..0.59375
        // at distance 3. Sample midway using the scene's vertical FOV.
        let offset = (0.4375 * height as f64 / (6. * 32.5_f64.to_radians().tan())).round() as u32;
        for (x, expected) in [
            (width / 2 - offset, [0, 0, 255]),
            (width / 2 + offset, [0, 255, 0]),
        ] {
            let i = ((height / 2 * width + x) * 4) as usize;
            assert_eq!(bytes[i..i + 3], expected, "ground {phase} column {x}");
        }
    }
}

/// Authored RGBA8 bytes only. Both arrays have two levels and independent
/// layers; the second layer also makes alpha/layer contamination observable.
fn texture_encoding_fixture(checker: bool) -> SceneCache {
    let mut scene = imported_fixture();
    scene.map = if checker {
        "synthetic-encoding-mip"
    } else {
        "synthetic-encoding-base"
    }
    .into();
    scene.texture_side = 2;
    scene.textures = vec![
        TextureLayer {
            id: "synthetic/encoding/layer0".into(),
            rgba: if checker {
                [
                    [0, 0, 0, 0],
                    [255, 255, 255, 255],
                    [255, 255, 255, 255],
                    [0, 0, 0, 0],
                ]
                .concat()
            } else {
                [128, 128, 128, 128].repeat(4)
            },
        },
        TextureLayer {
            id: "synthetic/encoding/layer1".into(),
            rgba: if checker {
                [0, 255, 0, 64].repeat(4)
            } else {
                [64, 128, 192, 64].repeat(4)
            },
        },
    ];
    for vertex in &mut scene.vertices {
        vertex.color = [1.; 3];
        vertex.uv = [0.5; 2];
    }
    scene.validate().unwrap();
    scene
}

/// Project a known interior point using the actual legacy camera convention:
/// Naga's vertex backend reverses clip Y before the positive-height viewport.
fn texture_probe_pixel(point: glam::Vec3, dimensions: [u32; 2]) -> [u32; 2] {
    let eye = glam::Vec3::new(0., 6.65, 10.);
    let matrix = glam::Mat4::perspective_rh(
        65_f32.to_radians(),
        dimensions[0] as f32 / dimensions[1] as f32,
        0.05,
        300.,
    ) * glam::Mat4::look_at_rh(eye, eye - glam::Vec3::Z, glam::Vec3::Y);
    let clip = matrix * point.extend(1.);
    assert!(clip.w > 0.);
    [
        ((clip.x / clip.w * 0.5 + 0.5) * dimensions[0] as f32).floor() as u32,
        ((-clip.y / clip.w * 0.5 + 0.5) * dimensions[1] as f32).floor() as u32,
    ]
}

fn check_texture_probe_patch(
    pixels: &[u8],
    dimensions: [u32; 2],
    center: [u32; 2],
    expected: [u8; 4],
) -> [u8; 4] {
    assert!(center[0] > 1 && center[0] + 1 < dimensions[0]);
    assert!(center[1] > 1 && center[1] + 1 < dimensions[1]);
    for y in center[1] - 1..=center[1] + 1 {
        for x in center[0] - 1..=center[0] + 1 {
            let offset = ((y * dimensions[0] + x) * 4) as usize;
            for channel in 0..4 {
                let tolerance = if channel == 3 { 1 } else { 2 };
                assert!(
                    (i16::from(pixels[offset + channel]) - i16::from(expected[channel])).abs()
                        <= tolerance,
                    "pixel({x},{y}) channel{channel}: actual{} expected{} +/-{tolerance}",
                    pixels[offset + channel],
                    expected[channel],
                );
            }
        }
    }
    let offset = ((center[1] * dimensions[0] + center[0]) * 4) as usize;
    pixels[offset..offset + 4].try_into().unwrap()
}

fn texture_encoding_gpu_child() {
    let mut builder = winit::event_loop::EventLoop::builder();
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }
    #[cfg(target_os = "linux")]
    {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_any_thread(true);
    }
    let mut event_loop = builder
        .build()
        .expect("create isolated encoding test event loop");
    let mut window = FrustumWindow {
        window: None,
        dimensions: [640, 360],
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump_frustum_window(&mut event_loop, &mut window);
        assert!(
            Instant::now() < deadline,
            "encoding test window did not resume"
        );
        thread::sleep(Duration::from_millis(2));
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu003-texture-probe-")
        .tempdir()
        .unwrap();
    assert_eq!(renderer::Renderer::validation_errors(), 0);
    let mut records = Vec::new();
    let mut previous_residency = None;
    for checker in [false, true] {
        let cache = texture_encoding_fixture(checker);
        for (encoding_name, encoding, base_expected) in [
            (
                "srgb_color",
                renderer::TextureEncoding::SrgbColor,
                [[128, 128, 128, 128], [64, 128, 192, 64]],
            ),
            (
                "linear_rgba8_data",
                renderer::TextureEncoding::LinearRgba8Data,
                [[188, 188, 188, 128], [137, 188, 225, 64]],
            ),
        ] {
            resize_frustum_window(&mut event_loop, &mut window, [640, 360]);
            let geometry = scene::SceneGeometry::from_cache(&cache).unwrap();
            let revision = geometry.static_revision();
            let lod = if checker { 1. } else { 0. };
            let expected = if checker {
                [[188, 188, 188, 128], [0, 255, 0, 64]]
            } else {
                base_expected
            };
            let mut renderer = renderer::Renderer::new_texture_test(
                window.window.as_ref().unwrap(),
                &cache,
                encoding,
                Some(lod),
            )
            .expect("create explicit texture encoding renderer");
            let target = renderer.target_format_for_test();
            assert!(
                matches!(
                    target,
                    ash::vk::Format::B8G8R8A8_SRGB | ash::vk::Format::R8G8B8A8_SRGB
                ),
                "encoding oracle requires an explicit SRGB render target, got {target:?}",
            );
            let residency = renderer.texture_residency_for_test();
            assert_eq!(renderer.texture_uploads_for_test(), 1);
            if let Some(previous) = previous_residency {
                assert_ne!(
                    residency, previous,
                    "a replacement renderer must own fresh textures"
                );
            }
            previous_residency = Some(residency);
            let texture_stats = renderer.texture_stats();
            assert_eq!(texture_stats.side, 2);
            assert_eq!(texture_stats.layers, 2);
            assert_eq!(texture_stats.mip_levels, 2);
            assert_eq!(texture_stats.upload_bytes, 40);
            let transfers = renderer.upload_stats().textures;
            assert_eq!(
                (transfers.batches, transfers.images, transfers.bytes),
                (1, 1, 40)
            );
            assert!(transfers.max_staging_bytes >= transfers.bytes);
            assert!((1..=2).contains(&transfers.submissions));
            assert_eq!(transfers.max_command_pools as u64, transfers.submissions);
            let eye = glam::Vec3::new(0., 6.65, 10.);
            for (phase, dimensions, recreate) in [
                ("initial", [640, 360], false),
                ("recreated", [640, 360], true),
                ("resized", [360, 640], true),
            ] {
                resize_frustum_window(&mut event_loop, &mut window, dimensions);
                if recreate {
                    renderer.recreate(window.window.as_ref().unwrap()).unwrap();
                }
                let path = temp
                    .path()
                    .join(format!("{checker}-{encoding_name}-{phase}.png"));
                let skipped_before = renderer.upload_stats().skipped_maps;
                pump_frustum_window(&mut event_loop, &mut window);
                draw_frustum_frame(
                    &mut renderer,
                    &geometry,
                    window.window.as_ref().unwrap(),
                    eye,
                    eye - glam::Vec3::Z,
                    Some(&path),
                    true,
                );
                let (captured_dimensions, pixels) = read_frustum_pixels(&path);
                assert_eq!(captured_dimensions, dimensions);
                let mut samples = Vec::new();
                // Floor is layer0; this interior point is below the model ray.
                // Triangle centroid is layer1 and lies above the floor horizon.
                for (point, expected) in [
                    (glam::Vec3::new(0., 5., 0.), expected[0]),
                    (glam::Vec3::new(0., 7., -12.), expected[1]),
                ] {
                    samples.push(check_texture_probe_patch(
                        &pixels,
                        dimensions,
                        texture_probe_pixel(point, dimensions),
                        expected,
                    ));
                }
                assert_eq!(renderer.texture_residency_for_test(), residency);
                assert_eq!(renderer.texture_uploads_for_test(), 1);
                let after = renderer.texture_stats();
                assert_eq!(after.side, texture_stats.side);
                assert_eq!(after.layers, texture_stats.layers);
                assert_eq!(after.mip_levels, texture_stats.mip_levels);
                assert_eq!(after.upload_bytes, texture_stats.upload_bytes);
                assert_eq!(renderer.upload_stats().textures.batches, transfers.batches);
                assert_eq!(renderer.upload_stats().static_uploads, 1);
                assert_eq!(renderer.upload_stats().dynamic_uploads, 0);
                assert_eq!(renderer.upload_stats().scene_maps, 1);
                // The first presented frame uploads the scene. Each subsequent
                // phase reuses it, including after any swapchain retries.
                if recreate {
                    assert!(
                        renderer.upload_stats().skipped_maps > skipped_before,
                        "{phase}"
                    );
                } else {
                    assert_eq!(skipped_before, 0);
                }
                assert_eq!(geometry.static_revision(), revision);
                assert_eq!((geometry.static_builds, geometry.dynamic_builds), (1, 0));
                assert_eq!(renderer::Renderer::validation_errors(), 0);
                records.push(serde_json::json!({
                    "source": if checker { "checker" } else { "constant" },
                    "encoding": encoding_name, "lod": lod, "phase": phase,
                    "dimensions": dimensions, "target": format!("{target:?}"),
                    "rgb_tolerance_lsb": 2, "alpha_tolerance_lsb": 1,
                    "expected_layers": expected, "observed_layers": samples,
                    "texture_generation": residency, "texture_uploads": renderer.texture_uploads_for_test(),
                    "logical_texture_upload_bytes": after.upload_bytes,
                    "static_uploads": 1, "dynamic_uploads": 0, "validation_errors": 0,
                }));
            }
            assert!(renderer.swapchain_builds() >= 3);
            drop(renderer);
            assert_eq!(renderer::Renderer::validation_errors(), 0);
        }
    }
    println!(
        "GPU003_TEXTURE_JSON={}",
        serde_json::to_string(&records).unwrap()
    );
}

/// Winit permits only one EventLoop per process. Isolate this probe from the
/// existing direct frustum test, including when CI runs all ignored tests.
/// The parent's dev.ps1 -Gpu reservation covers the child's entire lifetime.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads() {
    const CHILD: &str = "GPU003_TEXTURE_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        texture_encoding_gpu_child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu003-texture-child-")
        .tempdir()
        .unwrap();
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "explicit_texture_encodings_sample_mips_alpha_and_recreate_without_reuploads",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .expect("start isolated texture encoding GPU child");
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "GPU003 texture child exceeded90seconds\nstdout:\n{}\nstderr:\n{}",
                fs::read_to_string(&stdout_path).unwrap_or_default(),
                fs::read_to_string(&stderr_path).unwrap_or_default()
            );
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(&stdout_path).unwrap();
    let stderr = fs::read_to_string(&stderr_path).unwrap();
    assert!(
        status.success(),
        "GPU003 texture child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("GPU003_TEXTURE_JSON="),
        "probe must produce its measured pixel record"
    );
    println!("{stdout}");
}
