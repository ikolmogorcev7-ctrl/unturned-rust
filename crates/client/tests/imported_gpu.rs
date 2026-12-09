use native_assets::cache::{Instance, RenderVertex, SCHEMA, SceneCache, Terrain, TextureLayer};
use std::{
    fs::{self, File},
    io::BufReader,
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
        diagnostics: vec![],
    }
}

#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn imported_scene_keeps_textures_resident_and_player_on_its_heightfield() {
    let temp = tempfile::Builder::new()
        .prefix("native imported scene ' & Русский ")
        .tempdir()
        .expect("create isolated imported GPU test directory");
    let scene_path = temp.path().join("scene ' & Русский.json");
    let capture_path = temp.path().join("frame.png");
    let report_path = temp.path().join("report.json");
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    imported_fixture()
        .save_new(&scene_path)
        .expect("write valid synthetic scene cache");
    let mut child = Command::new(env!("CARGO_BIN_EXE_native-client"))
        .current_dir(temp.path())
        .arg("--scene")
        .arg(&scene_path)
        .args([
            "--frames",
            "90",
            "--player-smoke",
            "--validation",
            "--workers",
            "2",
            "--recreate-at-frame",
            "30",
            "--width",
            "640",
            "--height",
            "360",
        ])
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
        File::open(&capture_path).expect("GPU run wrote PNG capture"),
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
