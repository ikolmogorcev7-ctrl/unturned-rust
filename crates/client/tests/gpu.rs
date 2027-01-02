use std::{
    collections::HashSet,
    fs::{self, File},
    io::BufReader,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn probe(args: &[&str]) -> (serde_json::Value, Vec<u8>) {
    let temp = tempfile::tempdir().expect("create isolated GPU test directory");
    let capture_path = temp.path().join("frame.png");
    let report_path = temp.path().join("report.json");
    let stdout_path = temp.path().join("stdout.log");
    let stderr_path = temp.path().join("stderr.log");
    let mut child = Command::new(env!("CARGO_BIN_EXE_native-client"))
        .current_dir(temp.path())
        .args(args)
        .arg("--capture")
        .arg(&capture_path)
        .arg("--report")
        .arg(&report_path)
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).expect("create stdout log"))
        .stderr(File::create(&stderr_path).expect("create stderr log"))
        .spawn()
        .expect("start native-client");

    // Files avoid pipe deadlocks if validation produces a large error log.
    let deadline = Instant::now() + Duration::from_secs(90);
    let status = loop {
        if let Some(status) = child.try_wait().expect("check GPU child status") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "Vulkan child exceeded 90 seconds\nstdout:\n{}\nstderr:\n{}",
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
        "Vulkan child failed ({status})\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    let report_text = fs::read_to_string(&report_path).expect("GPU run wrote JSON report");
    let report: serde_json::Value =
        serde_json::from_str(&report_text).expect("GPU report is valid JSON");
    println!("GPU report:\n{report_text}");
    (
        report,
        fs::read(&capture_path).expect("GPU run wrote PNG capture"),
    )
}

// Capture a frame on the alternate slot, without timestamps changing the
// acquire stage. The following submission must drain, then overlap resumes.
fn compare_instance_slots() {
    let capture = |slots: &str| {
        let (report, image) = probe(&[
            "--frames",
            "6",
            "--validation",
            "--player-smoke",
            "--workers",
            "2",
            "--frames-in-flight",
            slots,
            "--capture-at-frame",
            "2",
        ]);
        assert_eq!(report["validation_errors"], 0);
        assert_eq!(report["validation_warnings"], 0);
        assert_eq!(report["gpu_timing_requested"], false);
        assert_eq!(report["gpu_timing_active"], false);
        assert_eq!(report["gpu_measured_frames"], 0);
        assert_eq!(report["gpu_render"]["count"], 0);
        assert_eq!(report["gpu_render"]["dropped"], 0);
        assert_eq!(report["presented_frames"], 6);
        let mesh = &report["mesh"];
        assert!(mesh["body_instances"].as_u64().unwrap() > 0);
        assert_eq!(mesh["captured_slot"], if slots == "2" { 1 } else { 0 });
        assert_eq!(
            mesh["overlapped_submissions"],
            if slots == "2" { 3 } else { 0 }
        );
        image
    };
    let single = capture("1");
    let double = capture("2");
    assert!(
        single == double,
        "second slot differs from single-slot image"
    );
}

// Query availability is device dependent. On queues that report timestamps
// the last successful image still belongs in the run after a capture/resize.
fn compare_timestamp_slots() {
    let mut device = None;
    for slots in ["1", "2"] {
        for (frames, resize) in [
            (90, Some("30")),
            (90, Some("31")),
            (90, Some("32")),
            (30, None),
            (31, None),
            (32, None),
        ] {
            let count = frames.to_string();
            let mut args = vec![
                "--frames",
                &count,
                "--frames-in-flight",
                slots,
                "--player-smoke",
                "--workers",
                "2",
                "--validation",
                "--gpu-timing",
                "--width",
                "480",
                "--height",
                "270",
            ];
            if let Some(at) = resize {
                args.extend(["--recreate-at-frame", at]);
            }
            let (r, image) = probe(&args);
            assert!(!image.is_empty());
            assert_eq!(r["validation_errors"], 0);
            assert_eq!(r["validation_warnings"], 0);
            assert_eq!(r["presented_frames"], frames);
            assert_eq!(r["forced_swapchain_recreation"], resize.is_some());
            let timed = r["gpu_timing_active"].as_bool().unwrap();
            let current = (r["gpu"].as_str().unwrap().to_owned(), timed);
            if let Some(first) = &device {
                assert_eq!(first, &current);
            } else {
                device = Some(current);
            }
            let expected = if timed { frames - 30 } else { 0 };
            assert_eq!(r["gpu_measured_frames"], expected);
            assert_eq!(r["gpu_render"]["count"], expected);
            assert_eq!(r["gpu_render"]["dropped"], 0);
            if slots == "2" {
                assert!(r["mesh"]["overlapped_submissions"].as_u64().unwrap() > 0);
            }
            println!(
                "timestamps slots={slots} frames={frames} resize={resize:?} samples={expected}"
            );
        }
    }
}

/// This checks pixels read back from Vulkan, rather than a CPU-generated preview.
/// Keep it opt-in so normal unit tests work without a window system or Vulkan.
#[test]
#[ignore = "requires Vulkan GPU/display and Khronos validation layer"]
fn vulkan_renders_visible_opaque_scene_and_playable_player_without_validation_errors() {
    // The last possible rebuild and capture must both occur on frame 1.
    let (last, image) = probe(&[
        "--frames",
        "2",
        "--recreate-at-frame",
        "1",
        "--capture-at-frame",
        "1",
        "--player-smoke",
        "--validation",
    ]);
    assert_eq!(last["presented_frames"], 2);
    assert_eq!(last["forced_swapchain_recreation"], true);
    assert!(last["swapchain_builds"].as_u64().unwrap() >= 2);
    assert_eq!(last["validation_errors"], 0);
    assert_eq!(last["validation_warnings"], 0);
    assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"));
    compare_instance_slots();
    compare_timestamp_slots();
    let (report, capture_bytes) = probe(&[
        "--frames",
        "90",
        "--player-smoke",
        "--validation",
        "--gpu-timing",
        "--frames-in-flight",
        "2",
        "--gpu-memory-mib",
        "512",
        "--workers",
        "2",
        "--recreate-at-frame",
        "30",
    ]);
    assert_eq!(report["mode"], "vulkan");
    assert_eq!(report["validation_enabled"], true);
    assert_eq!(report["validation_errors"], 0);
    assert_eq!(report["gpu_timing_requested"], true);
    if report["gpu_timing_active"].as_bool().unwrap() {
        let milliseconds = report["average_gpu_ms"].as_f64().unwrap();
        assert!(milliseconds.is_finite() && milliseconds > 0.);
        assert_eq!(report["gpu_measured_frames"], 60);
        assert_eq!(report["gpu_render"]["count"], 60);
        assert_eq!(report["gpu_render"]["dropped"], 0);
        assert!(report["p99_gpu_ms"].as_f64().unwrap().is_finite());
    } else {
        assert_eq!(report["gpu_measured_frames"], 0);
        assert!(report["gpu_timestamp_scope"].is_null());
    }
    assert_eq!(report["presented_frames"], 90);
    assert_eq!(report["forced_swapchain_recreation"], true);
    assert!(
        report["swapchain_builds"].as_u64().unwrap() >= 2,
        "GPU probe must exercise swapchain rebuilding"
    );
    let live = &report["gpu_allocations"];
    let released = &report["gpu_after_shutdown"];
    assert_eq!(live["total_limit"], 512 << 20);
    assert!(live["total"]["current_count"].as_u64().unwrap() > 0);
    assert!(live["total"]["current_bytes"].as_u64().unwrap() > 0);
    assert!(live["total"]["peak_bytes"].as_u64().unwrap() <= 512 << 20);
    assert_eq!(live["total"]["errors"], 0);
    assert_eq!(released["total"]["current_count"], 0);
    assert_eq!(released["total"]["current_bytes"], 0);
    assert_eq!(released["total"]["peak_bytes"], live["total"]["peak_bytes"]);
    assert!(!released["heaps"].as_array().unwrap().is_empty());
    for heap in released["heaps"].as_array().unwrap() {
        assert_eq!(heap["usage"]["current_count"], 0);
        assert_eq!(heap["usage"]["current_bytes"], 0);
    }
    assert_eq!(report["validation_warnings"], 0);
    assert_eq!(report["cleanup_device_losses"], 0);
    let mesh = &report["mesh"];
    assert!(mesh["overlapped_submissions"].as_u64().unwrap() >= 80);
    assert_eq!(mesh["static_geometry_builds"], 1);
    assert_eq!(
        mesh["static_uploads"], 1,
        "static geometry must remain resident across frames"
    );
    let bodies = mesh["body_instances"].as_u64().unwrap();
    assert!(bodies > 0);
    assert_eq!(mesh["instance_bytes"], 24 * bodies);
    assert_eq!(mesh["dynamic_vertices"], 36 * bodies);
    assert_eq!(
        mesh["uploaded_vertex_bytes"],
        (mesh["static_vertices"].as_u64().unwrap() + 36)
            * report["vertex_stride"].as_u64().unwrap()
            + mesh["dynamic_uploads"].as_u64().unwrap() * 24 * bodies
    );
    let uncached_bytes = (mesh["static_vertices"].as_u64().unwrap()
        + mesh["dynamic_vertices"].as_u64().unwrap())
        * report["vertex_stride"].as_u64().unwrap()
        * 90;
    assert!(
        mesh["uploaded_vertex_bytes"].as_u64().unwrap() < uncached_bytes / 2,
        "GPU geometry writes must be materially smaller than uploading the full scene every frame"
    );
    let player = &report["player"];
    assert_eq!(player["scripted"], true);
    assert_eq!(player["ticks"], 90);
    assert!(
        player["horizontal_distance"].as_f64().unwrap() > 5.0,
        "scripted character must travel"
    );
    assert!(
        player["maximum_foot_height"].as_f64().unwrap() > 0.5,
        "scripted character must jump"
    );
    assert_eq!(player["jumps_started"], 1);
    let position = player["position"].as_array().unwrap();
    let camera = player["camera_position"].as_array().unwrap();
    for axis in [0, 2] {
        assert_eq!(
            position[axis], camera[axis],
            "camera must follow player horizontally"
        );
    }
    let eye_height = camera[1].as_f64().unwrap() - position[1].as_f64().unwrap();
    assert!((eye_height - f64::from(native_engine::player::PLAYER_EYE_HEIGHT)).abs() < 0.00001);
    assert!(
        report["gpu"].as_str().is_some_and(|gpu| !gpu.is_empty()),
        "report must identify the Vulkan device"
    );

    let decoder = png::Decoder::new(BufReader::new(std::io::Cursor::new(capture_bytes)));
    let mut reader = decoder.read_info().expect("decode PNG header");
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .expect("captured PNG has a representable output size")
    ];
    let info = reader
        .next_frame(&mut pixels)
        .expect("decode captured frame");
    assert!(
        info.width >= 320 && info.height >= 200,
        "unexpectedly small capture: {}x{}",
        info.width,
        info.height
    );
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    let pixels = &pixels[..info.buffer_size()];
    let clear_color = [pixels[0], pixels[1], pixels[2]];
    let pixel_count = pixels.len() / 4;
    let mut colors = HashSet::new();
    let mut non_clear_pixels = 0;
    let mut chromatic_pixels = 0;
    for rgba in pixels.as_chunks::<4>().0 {
        assert_eq!(rgba[3], 255, "captured scene must be fully opaque");
        let rgb = [rgba[0], rgba[1], rgba[2]];
        colors.insert(rgb);
        non_clear_pixels += usize::from(rgb != clear_color);
        let brightest = *rgb.iter().max().unwrap();
        let darkest = *rgb.iter().min().unwrap();
        chromatic_pixels += usize::from(brightest.saturating_sub(darkest) >= 20);
    }
    println!(
        "Captured {}x{} pixels: {} RGB colors, {} non-clear pixels, {} chromatic pixels",
        info.width,
        info.height,
        colors.len(),
        non_clear_pixels,
        chromatic_pixels
    );
    assert!(
        colors.len() >= 5,
        "expected ground and scene geometry, found only {} RGB colors",
        colors.len()
    );
    assert!(
        non_clear_pixels * 100 >= pixel_count,
        "at least 1% of the frame must differ from the top-corner clear sky"
    );
    assert!(
        chromatic_pixels * 100 >= pixel_count,
        "capture must contain color, rather than an empty black/white image"
    );
}
