//! GPU-020 uses MaterialScene's existing opaque unlit draw and capture path.
mod reference;

use super::{TestWindow, capture_directory, pump};
use crate::renderer::Renderer;
use glam::Vec3;
use native_assets::{
    cache::materials::{
        SourceObjectId, SourceOrigin, TextureBinding, TextureRef, UvTransform,
        resources::*,
        scene::{MaterialScene, Provenance, SceneInput},
        semantics::*,
        vertices::{DirectionNormalization, PrimitiveInput, UvChannel, VertexInput, VertexSpace},
    },
    source::sha256,
};
use reference::{EXTENT, PATCH_RADIUS, PHASES, POSITIONS, TEXELS, TEXTURE_SIZE, UV};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

const WORKER_ENV: &str = "GPU020_UV_WORKER";
const WORKER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_DRAW_ATTEMPTS: usize = 3;
const MAX_PNG_BYTES: u64 = 256 * 1024;
const RECEIPT_NAME: &str = "uv-receipt.json";
const MAX_METADATA_BYTES: usize = 64 * 1024;

fn object_id(number: i64) -> SourceObjectId {
    SourceObjectId::new(
        SourceOrigin::EditorProject {
            guid: "20".repeat(16),
        },
        "02".repeat(32),
        "synthetic/gpu020/uv-grid".into(),
        number,
    )
    .unwrap()
}

fn evidence() -> Evidence {
    Evidence {
        source: object_id(1),
        locator: "GPU-020 authored synthetic geometry and colour grid".into(),
    }
}

fn resolved<T>(value: T) -> Resolution<T> {
    Resolution::Resolved {
        value,
        evidence: evidence(),
    }
}

fn opaque_pass() -> PassInput {
    let inert_stencil = StencilFace {
        compare: CompareOp::Always,
        pass: StencilOp::Keep,
        fail: StencilOp::Keep,
        depth_fail: StencilOp::Keep,
    };
    PassInput {
        subshader: 0,
        pass: 0,
        variant: "base".into(),
        lod: None,
        name: "base".into(),
        light_mode: None,
        keywords: vec![],
        raw_states: vec![],
        effective: EffectiveRenderState {
            cull: resolved(CullMode::Back),
            front_face: resolved(FrontFace::CounterClockwise),
            depth_compare: resolved(CompareOp::LessOrEqual),
            depth_write: resolved(true),
            depth_clip: resolved(true),
            blend_targets: vec![BlendTarget {
                target: 0,
                enabled: resolved(false),
                source_rgb: resolved(BlendFactor::One),
                destination_rgb: resolved(BlendFactor::Zero),
                operation_rgb: resolved(BlendOp::Add),
                source_alpha: resolved(BlendFactor::One),
                destination_alpha: resolved(BlendFactor::Zero),
                operation_alpha: resolved(BlendOp::Add),
                color_mask: resolved(15),
            }],
            blend_constants: resolved([0.; 4]),
            alpha_to_coverage: resolved(false),
            alpha_clip: resolved(AlphaClip::Disabled {}),
            depth_bias: resolved(DepthBias {
                constant: 0.,
                slope: 0.,
                clamp: 0.,
            }),
            stencil: resolved(StencilState {
                enabled: false,
                front: inert_stencil,
                back: inert_stencil,
                reference: 0,
                read_mask: 0,
                write_mask: 0,
            }),
        },
    }
}

fn sampler() -> Sampler {
    Sampler {
        min: Filter::Nearest,
        mag: Filter::Nearest,
        mip: MipFilter::None,
        wrap_u: Wrap::ClampToEdge,
        wrap_v: Wrap::ClampToEdge,
        anisotropy: 1,
        mip_bias: 0.,
    }
}

fn authored_scene() -> MaterialScene {
    let shader = object_id(1);
    let material = object_id(2);
    let texture = object_id(3);
    let [width, height] = TEXTURE_SIZE;
    MaterialScene::new(SceneInput {
        provenance: Provenance {
            sdk_revision: "20".repeat(20),
            source_version: "GPU-020 authored UV fixture".into(),
            rights_status: "synthetic test data authored for GPU-020".into(),
        },
        shaders: vec![shader.clone()],
        textures: vec![TextureInput {
            source_texture: texture.clone(),
            metadata: TextureMetadata {
                width: Some(i64::from(width)),
                height: Some(i64::from(height)),
                mip_count: None,
                raw_format: None,
                raw_color_space: None,
                sampler: RawSampler {
                    filter_mode: None,
                    wrap_u: None,
                    wrap_v: None,
                    wrap_w: None,
                    anisotropy: None,
                    mip_bias: None,
                },
            },
            decoded: DecodedTexture::Rgba8 {
                width,
                height,
                rgba: TEXELS.concat(),
                evidence: evidence(),
            },
        }],
        materials: vec![MaterialInput {
            source_material: material.clone(),
            shader: ShaderRef::Resolved {
                key: shader.clone(),
            },
            template: TemplateSelection::Confirmed {
                shader,
                template_id: "native.synthetic.opaque-unlit-base-color".into(),
                version: "2".into(),
                workflow: Workflow::SyntheticOpaqueUnlit,
                evidence: Box::new(evidence()),
            },
            properties: vec![MaterialProperty {
                source_slot: 0,
                property: "_BaseColor".into(),
                value: PropertyValue::Color {
                    rgba: [1.; 4],
                    encoding: ValueEncoding::Linear,
                },
            }],
            bindings: vec![
                TextureBinding::new(
                    0,
                    "_BaseMap".into(),
                    TextureRef::Resolved { key: texture },
                    UvTransform::new([1.; 2], [0.; 2]).unwrap(),
                )
                .unwrap(),
            ],
            keywords: vec![],
            tags: vec![],
            render_queue: 2000,
            disabled_passes: vec![],
            passes: vec![opaque_pass()],
        }],
        texture_uses: vec![TextureUse {
            material: material.clone(),
            source_slot: 0,
            interpretation: resolved(SamplingDescription {
                semantic: "base_color".into(),
                encoding: PixelEncoding::SrgbColor,
                sampler: sampler(),
                uv_channel: 0,
                uv_orientation: UvOrientation::KeepAfterSlotTransform,
                swizzle: [Channel::R, Channel::G, Channel::B, Channel::A],
            }),
        }],
        primitives: vec![PrimitiveInput {
            primitive_id: "synthetic/gpu020/tilted-triangle".into(),
            mesh: object_id(4),
            material,
            source_slot: 0,
            vertices: VertexInput {
                positions: POSITIONS.to_vec(),
                normals: None,
                tangents: None,
                colors: None,
                uv_channels: vec![UvChannel {
                    channel: 0,
                    dimension: 2,
                    values: UV.into_iter().flatten().collect(),
                }],
                space: VertexSpace::NativeWorld {
                    source_to_native: [
                        [1., 0., 0., 0.],
                        [0., 1., 0., 0.],
                        [0., 0., 1., 0.],
                        [0., 0., 0., 1.],
                    ],
                    direction_normalization: DirectionNormalization::Preserved,
                    winding_reversed: false,
                    tangent_sign_adjusted: false,
                },
            },
            indices: vec![0, 1, 2],
        }],
        lighting: LightingInput::SyntheticUnlit {
            evidence: evidence(),
        },
    })
    .expect("validate authored MaterialScene")
}

fn output_dir() -> PathBuf {
    let root = std::env::var_os("UNTURNED_AGENT_OUTPUTS").map(PathBuf::from);
    #[cfg(target_os = "windows")]
    let root = root.expect("run the GPU020 capture through tools/dev.ps1 -Gpu");
    #[cfg(not(target_os = "windows"))]
    let root = root.unwrap_or_else(std::env::temp_dir);
    let requested =
        std::env::var_os("GPU020_OUTPUT_DIR").map_or_else(|| root.join("gpu020"), PathBuf::from);
    capture_directory(&root, Some(&requested)).expect("resolve GPU020 capture directory")
}

#[test]
#[ignore = "requires a Vulkan window, Khronos/sync validation and tools/dev.ps1 -Gpu"]
fn captures_perspective_correct_uv() {
    match std::env::var(WORKER_ENV).as_deref() {
        Ok("capture") => capture_in_worker(),
        Ok("fail") => panic!("deliberate GPU020 worker failure"),
        Ok("stall") => thread::sleep(Duration::from_secs(60)),
        Err(std::env::VarError::NotPresent) => {
            let directory = output_dir();
            let (stdout, stderr) = run_worker(&directory, "capture", WORKER_TIMEOUT)
                .unwrap_or_else(|error| panic!("{error}"));
            println!("{stdout}");
            assert!(stdout.contains("test result: ok. 1 passed;"));
            let mut receipts = stdout.lines().filter_map(|line| {
                line.split_once("GPU020_RECEIPT=")
                    .map(|(_, path)| Path::new(path))
            });
            let receipt = receipts.next().expect("GPU020 worker receipt");
            assert!(receipts.next().is_none());
            assert!(receipt.starts_with(&directory) && receipt.is_file());
            assert!(
                !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
                "{stderr}"
            );
        }
        _ => panic!("invalid {WORKER_ENV} value"),
    }
}

fn wait_for_worker(child: &mut Child, timeout: Duration) -> io::Result<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let error = result.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "GPU020 worker timed out")
                });
                // This handle names only our test worker. Reap it before
                // returning to the wrapper that holds the shared GPU lock.
                if let Err(kill_error) = child.kill()
                    && child.try_wait()?.is_none()
                {
                    return Err(io::Error::other(format!(
                        "{error}; could not stop worker: {kill_error}"
                    )));
                }
                child.wait()?;
                return Err(error);
            }
        }
    }
}

fn run_worker(directory: &Path, mode: &str, timeout: Duration) -> Result<(String, String), String> {
    let stdout_path = directory.join("worker-stdout.log");
    let stderr_path = directory.join("worker-stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::captures_perspective_correct_uv");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &test,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(WORKER_ENV, mode)
        .env("GPU020_OUTPUT_DIR", directory)
        .stdin(Stdio::null())
        .stdout(File::create(&stdout_path).unwrap())
        .stderr(File::create(&stderr_path).unwrap())
        .spawn()
        .map_err(|error| format!("start GPU020 worker: {error}"))?;
    let status = wait_for_worker(&mut child, timeout);
    let logs = |path| {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_METADATA_BYTES as u64).read_to_end(&mut bytes))
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let stdout = logs(&stdout_path);
    let stderr = logs(&stderr_path);
    match status {
        Ok(status) if status.success() => Ok((stdout, stderr)),
        Ok(status) => Err(format!(
            "GPU020 worker failed with {status}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        )),
        Err(error) => Err(format!("{error}\nstdout:\n{stdout}\nstderr:\n{stderr}")),
    }
}

#[test]
fn worker_failure_and_timeout_are_reported() {
    let failure = tempfile::tempdir().unwrap();
    let error = run_worker(failure.path(), "fail", Duration::from_secs(10)).unwrap_err();
    assert!(error.contains("GPU020 worker failed"), "{error}");
    assert!(
        error.contains("deliberate GPU020 worker failure"),
        "{error}"
    );

    let stall = tempfile::tempdir().unwrap();
    let error = run_worker(stall.path(), "stall", Duration::from_millis(300)).unwrap_err();
    assert!(error.contains("GPU020 worker timed out"), "{error}");
}

struct CapturedImage {
    png: Vec<u8>,
    rgba: Vec<u8>,
}

fn read_image(path: &Path) -> CapturedImage {
    let encoded_length = fs::metadata(path).unwrap().len();
    assert!((1..=MAX_PNG_BYTES).contains(&encoded_length));
    let png = fs::read(path).unwrap();
    assert_eq!(png.len() as u64, encoded_length);
    let mut reader = png::Decoder::new(Cursor::new(&png)).read_info().unwrap();
    assert_eq!([reader.info().width, reader.info().height], EXTENT);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    let length = EXTENT[0] as usize * EXTENT[1] as usize * 4;
    assert_eq!(reader.output_buffer_size(), Some(length));
    let mut rgba = vec![0; length];
    assert_eq!(reader.next_frame(&mut rgba).unwrap().buffer_size(), length);
    CapturedImage { png, rgba }
}

fn check_image(image: &CapturedImage, controls: &[reference::Control], phase: usize) -> Value {
    let mut reports = Vec::new();
    let mut total_pixels = 0;
    let mut max_error = 0;
    for control in controls {
        let expected = &control.phases[phase];
        let [cx, cy] = control.center;
        let mut patch_error = 0;
        let mut actual_center = [0; 4];
        for y in cy - PATCH_RADIUS..=cy + PATCH_RADIUS {
            for x in cx - PATCH_RADIUS..=cx + PATCH_RADIUS {
                let offset = ((y * EXTENT[0] + x) * 4) as usize;
                let actual: [u8; 4] = image.rgba[offset..offset + 4].try_into().unwrap();
                let error = (0..3)
                    .map(|channel| actual[channel].abs_diff(expected.expected_rgba[channel]))
                    .max()
                    .unwrap();
                assert!(
                    error <= expected.rgb_tolerance && actual[3] == expected.expected_rgba[3],
                    "phase {} patch {} pixel ({x},{y}) expected {:?} (RGB tolerance {}), got {actual:?}",
                    PHASES[phase].label,
                    control.label,
                    expected.expected_rgba,
                    expected.rgb_tolerance,
                );
                patch_error = patch_error.max(error);
                total_pixels += 1;
                if [x, y] == control.center {
                    actual_center = actual;
                }
            }
        }
        max_error = max_error.max(patch_error);
        reports.push(json!({
            "label": control.label,
            "center": control.center,
            "expected": expected,
            "actual_center_rgba": actual_center,
            "max_rgb_error": patch_error
        }));
    }
    json!({
        "measured_pixels": total_pixels,
        "max_rgb_error": max_error,
        "patches": reports
    })
}

fn capture_in_worker() {
    for name in ["VK_LAYER_VALIDATE_SYNC", "VK_VALIDATION_VALIDATE_SYNC"] {
        assert_eq!(std::env::var(name).as_deref(), Ok("1"), "set {name}=1");
    }
    let backend = std::env::var("GPU020_BACKEND").ok();
    if backend.as_deref() == Some("hardware") {
        for name in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"] {
            assert!(
                std::env::var_os(name).is_none(),
                "remove {name} for the hardware run"
            );
        }
    }
    let directory = output_dir();
    let controls = reference::controls(EXTENT);
    assert_ne!(PHASES[0].eye, PHASES[1].eye);
    assert_eq!(PHASES[0].eye, PHASES[2].eye);
    assert_eq!(PHASES[0].target, PHASES[2].target);
    let initial_validation = renderer_validation();
    assert_eq!(initial_validation, [0; 3]);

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
    let mut events = builder.build().unwrap();
    let mut window = TestWindow::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump(&mut events, &mut window);
        assert!(
            Instant::now() < deadline,
            "GPU020 window creation timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }
    let scene = authored_scene();
    let mut renderer = Renderer::from_material_scene(
        window.window.as_ref().unwrap(),
        true,
        true,
        true,
        &scene,
        false,
    )
    .expect("install the authored MaterialScene once");
    assert_eq!(renderer.dimensions(), EXTENT);
    assert!(matches!(
        renderer.target_format_for_test(),
        ash::vk::Format::R8G8B8A8_SRGB | ash::vk::Format::B8G8R8A8_SRGB
    ));
    let device = renderer.character_device_for_test();
    let baseline = renderer.material_stats();
    assert_eq!(baseline.geometry_uploads, 1);
    assert_eq!(baseline.texture_uploads, 1);
    assert_eq!(baseline.texture_resources, 1);
    assert_eq!(baseline.vertex_bytes, 60);
    assert_eq!(baseline.index_bytes, 12);
    assert_eq!(baseline.draws, 1);
    let descriptors = renderer.material_sampler_stats().to_vec();
    let [descriptor] = descriptors.as_slice() else {
        panic!("one grid sampler expected");
    };
    assert_eq!([descriptor.width, descriptor.height], TEXTURE_SIZE);
    assert_eq!(descriptor.layers, 1);
    assert_eq!(descriptor.encoding, PixelEncoding::SrgbColor);
    assert_eq!(descriptor.sampler, sampler());
    assert_eq!(descriptor.effective_anisotropy, 1.);
    assert_eq!(descriptor.effective_max_lod, 0.);
    // Both lower levels are built from the top-first source rows and uploaded,
    // while level zero alone can be sampled under this explicit sampler.
    assert_eq!(descriptor.mip_levels, 3);
    assert_eq!(descriptor.upload_bytes, 124);
    assert_eq!(baseline.texture_bytes, descriptor.upload_bytes);
    let residency = renderer.material_residency_for_test();
    assert_eq!(residency.len(), 1);
    assert_eq!(residency[0].1, 1);
    let allocations = renderer.material_allocation_summary().unwrap().unwrap();

    let mut captures = Vec::new();
    let mut first_image: Option<CapturedImage> = None;
    let mut recreates = 0;
    for (phase_index, phase) in PHASES.iter().enumerate() {
        let mut attempts = Vec::new();
        let mut presented_image = None;
        for attempt in 1..=MAX_DRAW_ATTEMPTS {
            pump(&mut events, &mut window);
            let inner_size = window.window.as_ref().unwrap().inner_size();
            assert_eq!([inner_size.width, inner_size.height], EXTENT);
            assert_eq!(renderer.dimensions(), EXTENT);
            let path = directory.join(format!("uv-{phase_index}-attempt-{attempt}.png"));
            assert!(!path.exists());
            let outcome = renderer
                .draw_material(
                    Vec3::from_array(phase.eye),
                    Vec3::from_array(phase.target),
                    Some(&path),
                )
                .unwrap();
            attempts.push(json!({
                "attempt": attempt, "presented": outcome.presented,
                "needs_recreate": outcome.needs_recreate
            }));
            if outcome.presented {
                presented_image = Some((read_image(&path), path));
                break;
            }
            assert!(
                outcome.needs_recreate,
                "present failed without recreation request"
            );
            if attempt < MAX_DRAW_ATTEMPTS {
                renderer.recreate(window.window.as_ref().unwrap()).unwrap();
                recreates += 1;
            }
        }
        let (image, path) = presented_image.expect("GPU020 never presented within three attempts");
        let comparison = check_image(&image, &controls, phase_index);
        captures.push(json!({
            "phase": phase.label,
            "eye": phase.eye,
            "target": phase.target,
            "projected_vertices_xy_depth_w": reference::projected_vertices(phase_index, EXTENT),
            "attempts": attempts,
            "image": path,
            "png_bytes": image.png.len(),
            "png_sha256": sha256(&image.png),
            "rgba_sha256": sha256(&image.rgba),
            "comparison": comparison,
            "material_stats": renderer.material_stats()
        }));
        assert_eq!(renderer.material_stats(), baseline);
        assert_eq!(renderer.material_sampler_stats(), descriptors);
        assert_eq!(renderer.material_residency_for_test(), residency);
        assert_eq!(
            renderer.material_allocation_summary().unwrap(),
            Some(allocations)
        );
        if let Some(first) = &first_image {
            if phase_index == PHASES.len() - 1 {
                assert_eq!(image.png, first.png, "return to A changed the PNG");
                assert_eq!(image.rgba, first.rgba, "return to A changed the pixels");
            } else {
                assert_ne!(
                    image.rgba, first.rgba,
                    "the second view still shows the first image"
                );
            }
        } else {
            first_image = Some(image);
        }
    }

    drop(renderer);
    let [errors, warnings, cleanup_losses] = renderer_validation();
    assert_eq!([errors, warnings, cleanup_losses], [0; 3]);
    let report = json!({
        "task": "GPU-020",
        "backend": backend,
        "device": device,
        "extent": EXTENT,
        "texture_size": TEXTURE_SIZE,
        "texels_rgba8_sha256": sha256(&TEXELS.concat()),
        "winding": "CCW [0,1,2], backface culling",
        "uv": {"channel": 0, "transform": "identity", "v_zero": "top row", "orientation": "keep"},
        "sampler": descriptors,
        "material_stats": baseline,
        "allocation_summary": allocations,
        "texture_residency": residency,
        "swapchain_recreates": recreates,
        "return_a": {"encoded_png_equal": true, "decoded_rgba_equal": true},
        "frames": captures,
        "worker_timeout_secs": WORKER_TIMEOUT.as_secs(),
        "validation_after_drop": {"errors": errors, "warnings": warnings, "device_losses": cleanup_losses},
        "required_validation_layer": "VK_LAYER_KHRONOS_validation",
        "sync_validation_env": {"VK_LAYER_VALIDATE_SYNC": "1", "VK_VALIDATION_VALIDATE_SYNC": "1"}
    });
    let bytes = serde_json::to_vec_pretty(&report).unwrap();
    assert!(bytes.len() <= MAX_METADATA_BYTES);
    let path = directory.join(RECEIPT_NAME);
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&bytes)
        .unwrap();
    println!("GPU020_RECEIPT={}", path.display());
}

fn renderer_validation() -> [usize; 3] {
    [
        Renderer::validation_errors(),
        Renderer::validation_warnings(),
        Renderer::character_cleanup_losses_for_test(),
    ]
}
