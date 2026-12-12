//! GPU016-B: tiny successful-allocation observability on existing Renderer.
//! Saved requested sizes are compared to fresh Vulkan requirements queries on
//! the same live owners. No images, pixel oracle, capture or PNG transport.
use super::{
    Renderer,
    character::{CharacterMeshInput, CharacterPlan},
    material_fixtures,
    materials::{AllocationUsage, MaterialAllocationSummary},
};
use glam::Vec3;
use native_assets::{
    cache::materials::{
        resources::LightingInput,
        scene::MaterialScene,
        semantics::{TemplateSelection, Workflow},
        vertices::DirectionNormalization,
    },
    source::sha256,
};
use native_engine::rig::{
    Affine, Influences, Pose, PreparedSkin, Skeleton, SkinBinding, SkinOutput, SkinPalette,
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const BASE: &str = "f6d29398357fc6740da7d2fb87afcd9d959f7c8906968a43fc72b07bfdaaa7ca";
const SIZE: [u32; 2] = [96, 72];
const RESIZED: [u32; 2] = [128, 96];
const RECEIPT_LIMIT: usize = 64 * 1024;

fn scene(lit: bool) -> MaterialScene {
    // Readonly reuse of an existing authored factory, not a source payload or
    // an edit to the accepted fixtures. Two equal-sized resources remain
    // distinct because the declared encodings differ.
    let mut input = material_fixtures::input();
    input.provenance.source_version = "GPU016 tiny successful-allocation lifecycle".into();
    for material in &mut input.materials {
        material.template = TemplateSelection::Confirmed {
            shader: material_fixtures::id(100),
            template_id: if lit {
                "native.synthetic.opaque-lambert"
            } else {
                "native.synthetic.opaque-unlit-base-color"
            }
            .into(),
            version: if lit { "1" } else { "2" }.into(),
            workflow: if lit {
                Workflow::SyntheticLambert
            } else {
                Workflow::SyntheticOpaqueUnlit
            },
            evidence: Box::new(material_fixtures::evidence()),
        };
    }
    if lit {
        input.lighting = LightingInput::LinearAmbientDirectional {
            ambient_linear_rgb: [0.25; 3],
            directionals: vec![],
            evidence: material_fixtures::evidence(),
        };
        for primitive in &mut input.primitives {
            primitive.vertices.normals =
                Some(vec![[0., 0., 1.]; primitive.vertices.positions.len()]);
            if let native_assets::cache::materials::vertices::VertexSpace::NativeWorld {
                direction_normalization,
                ..
            } = &mut primitive.vertices.space
            {
                *direction_normalization = DirectionNormalization::UnitLength;
            }
        }
    }
    assert_eq!(input.primitives.len(), 2);
    assert_eq!(input.textures.len(), 2);
    assert!(
        input
            .primitives
            .iter()
            .all(|p| p.vertices.positions.len() <= 16 && p.indices.len() <= 48)
    );
    MaterialScene::new(input).unwrap()
}
struct Native {
    outputs: [SkinOutput; 2],
    models: [Affine; 2],
    plan: Arc<CharacterPlan>,
}
fn native() -> Native {
    let skeleton = Skeleton::new(&[None, Some(0)]).unwrap();
    let binding = SkinBinding::new(skeleton.clone(), 0, &[1], &[Affine::IDENTITY]).unwrap();
    let prepared = PreparedSkin::new(
        binding.clone(),
        &[[-0.5, -0.5, 0.], [0.5, -0.5, 0.], [0., 0.5, 0.]],
        &[Influences {
            indices: [0, 65535, 65535, 65535],
            weights: [1., 0., -0., 0.],
        }; 3],
    )
    .unwrap();
    let mut outputs = Vec::new();
    for x in [-0.125, 0.125] {
        let mut pose = Pose::new(skeleton.clone()).unwrap();
        pose.evaluate(
            &[
                Affine::IDENTITY,
                Affine::from_trs([x, 0., 0.], [0., 0., 0., 1.], [1.; 3]).unwrap(),
            ],
            Affine::IDENTITY,
        )
        .unwrap();
        let mut palette = SkinPalette::new(binding.clone()).unwrap();
        palette
            .update_with_renderer(&pose, Affine::IDENTITY)
            .unwrap();
        let mut output = SkinOutput::new(&prepared).unwrap();
        prepared.deform_serial(&palette, &mut output).unwrap();
        outputs.push(output);
    }
    let plan = Arc::new(
        CharacterPlan::new(
            [0x16; 32],
            &[
                CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[2, 0, 1],
                    tint: [0.25, 0.5, 0.75, 1.],
                },
                CharacterMeshInput {
                    vertex_count: 3,
                    indices: &[2, 0, 1],
                    tint: [0.75, 0.25, 0.5, 1.],
                },
            ],
        )
        .unwrap(),
    );
    Native {
        outputs: outputs.try_into().unwrap(),
        models: [
            Affine::from_trs([-0.5, 0., 0.5], [0., 0., 0., 1.], [1.; 3]).unwrap(),
            Affine::from_trs([0.5, 0., 0.5], [0., 0., 0., 1.], [1.; 3]).unwrap(),
        ],
        plan,
    }
}
#[derive(Default)]
struct Window {
    window: Option<winit::window::Window>,
}
impl winit::application::ApplicationHandler for Window {
    fn resumed(&mut self, active: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window = Some(
                active
                    .create_window(
                        winit::window::Window::default_attributes()
                            .with_title("GPU016 material allocation bytes")
                            .with_inner_size(winit::dpi::PhysicalSize::new(SIZE[0], SIZE[1])),
                    )
                    .unwrap(),
            );
        }
    }
    fn window_event(
        &mut self,
        _: &winit::event_loop::ActiveEventLoop,
        _: winit::window::WindowId,
        _: winit::event::WindowEvent,
    ) {
    }
}
fn pump(events: &mut winit::event_loop::EventLoop<()>, window: &mut Window) {
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    events.pump_app_events(Some(Duration::ZERO), window);
}
fn resize(events: &mut winit::event_loop::EventLoop<()>, window: &mut Window, size: [u32; 2]) {
    let requested = winit::dpi::PhysicalSize::new(size[0], size[1]);
    let _ = window
        .window
        .as_ref()
        .unwrap()
        .request_inner_size(requested);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        pump(events, window);
        if window.window.as_ref().unwrap().inner_size() == requested {
            return;
        }
        assert!(Instant::now() < deadline, "GPU016 resize timeout");
        thread::sleep(Duration::from_millis(2));
    }
}
fn present(
    renderer: &mut Renderer,
    frame: Option<&super::character::CharacterFrame<'_>>,
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut Window,
) -> usize {
    for attempt in 1..=4 {
        pump(events, window);
        let result = if let Some(frame) = frame {
            renderer.draw_material_with_character(Vec3::new(0., 0., 6.), Vec3::ZERO, None, frame)
        } else {
            renderer.draw_material(Vec3::new(0., 0., 6.), Vec3::ZERO, None)
        }
        .unwrap();
        if result.needs_recreate {
            renderer.recreate(window.window.as_ref().unwrap()).unwrap();
        }
        if result.presented {
            renderer.finish_character().unwrap();
            return attempt;
        }
    }
    panic!("GPU016 bounded noncapture frame did not present")
}
fn world_state(renderer: &Renderer) -> Value {
    json!({"logical_material":renderer.material_stats(),"texture_residency":renderer.material_residency_for_test(),"logical_light":renderer.material_light_stats(),"light_residency":renderer.light_residency_for_test()})
}
fn check_usage(usage: AllocationUsage) {
    assert_eq!(
        usage.allocations == 0,
        usage.bytes == 0,
        "successful live count/byte pair"
    );
}
fn check_summary(
    saved: MaterialAllocationSummary,
    queried: MaterialAllocationSummary,
    lit: bool,
    old_count: u64,
) {
    assert_eq!(
        saved, queried,
        "saved sizes must equal fresh direct requirements for same live handles"
    );
    assert_eq!(saved.geometry.allocations, 1);
    assert_eq!(saved.texture_images.allocations, 2);
    assert_eq!(saved.light_uniform.allocations, u32::from(lit));
    assert_eq!(saved.retained_staging, AllocationUsage::default());
    for usage in [
        saved.geometry,
        saved.texture_images,
        saved.light_uniform,
        saved.retained_staging,
        saved.resident_material,
        saved.tracked_material,
    ] {
        check_usage(usage);
    }
    // Independent checked scalar sums, not the production summary helper.
    let count = queried
        .geometry
        .allocations
        .checked_add(queried.texture_images.allocations)
        .unwrap()
        .checked_add(queried.light_uniform.allocations)
        .unwrap();
    let bytes = queried
        .geometry
        .bytes
        .checked_add(queried.texture_images.bytes)
        .unwrap()
        .checked_add(queried.light_uniform.bytes)
        .unwrap();
    assert_eq!(
        (
            saved.resident_material.allocations,
            saved.resident_material.bytes
        ),
        (count, bytes)
    );
    assert_eq!(saved.tracked_material, saved.resident_material);
    assert_eq!(u64::from(saved.tracked_material.allocations), old_count);
}
fn checkpoint(
    renderer: &mut Renderer,
    baseline: MaterialAllocationSummary,
    world: &Value,
    lit: bool,
    phase: &str,
) -> Value {
    renderer.finish_character().unwrap();
    let saved = renderer.material_allocation_summary().unwrap().unwrap();
    let queried = renderer
        .material_allocation_requirements_for_test()
        .unwrap()
        .unwrap();
    let counts = renderer
        .character_live_allocation_counts_for_test()
        .unwrap();
    check_summary(saved, queried, lit, counts["material"].as_u64().unwrap());
    assert_eq!(
        saved, baseline,
        "character/lifecycle work must not change material owner bytes"
    );
    assert_eq!(
        world_state(renderer),
        *world,
        "material uploads/residency must remain unchanged"
    );
    json!({"phase":phase,"saved":saved,"direct_requirements":queried,"query_matches":true,"owner_count_breakdown":counts,"character_stats":renderer.character_stats()})
}
fn scenario(
    lit: bool,
    native: &Native,
    events: &mut winit::event_loop::EventLoop<()>,
    window: &mut Window,
) -> Value {
    resize(events, window, SIZE);
    let scene = scene(lit);
    let mut renderer = Renderer::from_material_scene(
        window.window.as_ref().unwrap(),
        true,
        false,
        true,
        &scene,
        false,
    )
    .unwrap();
    let baseline = renderer.material_allocation_summary().unwrap().unwrap();
    let world = world_state(&renderer);
    assert_eq!(renderer.material_stats().texture_resources, 2);
    assert_eq!(renderer.material_stats().geometry_uploads, 1);
    assert_eq!(renderer.material_stats().texture_uploads, 2);
    assert_eq!(renderer.material_light_stats().uploads, u64::from(lit));
    let mut stages = vec![checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "constructed",
    )];
    let handle = renderer
        .install_material_character(native.plan.clone())
        .unwrap();
    stages.push(checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "character-installed",
    ));
    let positions = std::array::from_fn::<_, 2, _>(|i| native.outputs[i].positions().unwrap());
    let frame = handle.frame(16, &positions, &native.models).unwrap();
    let first_attempts = present(&mut renderer, Some(&frame), events, window);
    let before = renderer.character_stats();
    stages.push(checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "character-drawn",
    ));
    renderer.fail_next_character_install_for_test(4);
    assert!(
        renderer
            .install_material_character(native.plan.clone())
            .is_err()
    );
    let failed = *renderer.character_candidate_report_for_test();
    assert_eq!(failed.allocation_attempts, 4);
    assert_eq!(failed.candidate_allocations_created, 3);
    assert!(!failed.install_succeeded);
    assert_eq!(renderer.character_installations(), 1);
    assert_eq!(renderer.character_stats(), before);
    stages.push(checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "character-before-allocation-refused",
    ));
    let retry = renderer
        .install_material_character(native.plan.clone())
        .unwrap();
    assert_eq!(renderer.character_installations(), 2);
    assert!(!retry.matches_installation(&handle));
    let frame = retry.frame(16, &positions, &native.models).unwrap();
    let retry_attempts = present(&mut renderer, Some(&frame), events, window);
    stages.push(checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "character-retry",
    ));
    resize(events, window, RESIZED);
    renderer.recreate(window.window.as_ref().unwrap()).unwrap();
    let resized_attempts = present(&mut renderer, Some(&frame), events, window);
    stages.push(checkpoint(&mut renderer, baseline, &world, lit, "resized"));
    renderer.finish_character().unwrap();
    renderer.remove_character().unwrap();
    let material_only_attempts = present(&mut renderer, None, events, window);
    stages.push(checkpoint(
        &mut renderer,
        baseline,
        &world,
        lit,
        "removed-material-only",
    ));
    assert_eq!(renderer.character_stats().buffer_count, 0);
    let device = renderer.character_device_for_test();
    renderer.finish_character().unwrap();
    drop(renderer);
    assert_eq!(Renderer::validation_errors(), 0);
    assert_eq!(Renderer::validation_warnings(), 0);
    assert_eq!(Renderer::character_cleanup_losses_for_test(), 0);
    json!({"template":if lit{"Lambert"}else{"unlit-v2"},"device":device,"world":world,"baseline":baseline,"stages":stages,"character_host_refusal":failed,"draw_attempts":[first_attempts,retry_attempts,resized_attempts,material_only_attempts],"material_constructor_driver_failure_tested":false})
}
fn write_receipt(path: &Path, report: &Value) {
    let bytes = serde_json::to_vec(report).unwrap();
    assert!(bytes.len() <= RECEIPT_LIMIT, "GPU016 receipt exceeds64KiB");
    fs::write(path, bytes).unwrap();
}
fn child() {
    let native = native();
    let _ = scene(false);
    let _ = scene(true);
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
    let mut window = Window::default();
    let end = Instant::now() + Duration::from_secs(5);
    while window.window.is_none() {
        pump(&mut events, &mut window);
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(2));
    }
    let legacy = Renderer::new(
        window.window.as_ref().unwrap(),
        true,
        false,
        true,
        None,
        false,
    )
    .unwrap();
    assert!(legacy.material_allocation_summary().unwrap().is_none());
    assert!(
        legacy
            .material_allocation_requirements_for_test()
            .unwrap()
            .is_none()
    );
    drop(legacy);
    let profiles = [
        scenario(false, &native, &mut events, &mut window),
        scenario(true, &native, &mut events, &mut window),
    ];
    let report = json!({"task":"GPU-016","base":BASE,"head":std::env::var("GPU016_HEAD_SHA").ok(),"legacy_summary_none":true,"capture_requests":0,"PNG_bytes":0,"receipt_limit_bytes":RECEIPT_LIMIT,"profiles":profiles,
        "validation_after_drop":{"errors":Renderer::validation_errors(),"warnings":Renderer::validation_warnings(),"cleanup_losses":Renderer::character_cleanup_losses_for_test()},"syncvalidation_requested":true,
        "meaning":"successful requested material VkDeviceMemory allocation bytes, not logical payload/physical residency/VRAM/driver overhead/total GPU footprint",
        "not_run":["material constructor driver OOM/bind/map failure injection","device loss/unknown idle injection","physical noncoherent branch not established by requirements-only probe"],
        "shader_WGSL_LF_sha256":{"material":sha256(include_str!("material.wgsl").replace("\r\n","\n").as_bytes()),"Lambert":sha256(include_str!("lambert.wgsl").replace("\r\n","\n").as_bytes()),"character":sha256(include_str!("character.wgsl").replace("\r\n","\n").as_bytes())}});
    assert!(serde_json::to_vec(&report).unwrap().len() <= RECEIPT_LIMIT);
    if let Some(path) = std::env::var_os("GPU016_RECEIPT_PATH") {
        write_receipt(Path::new(&path), &report);
    }
    println!("GPU016_MATERIAL_MEMORY_JSON={report}");
}
#[test]
#[ignore = "requires existing Renderer/Vulkan display, Khronos+syncvalidation; tools/dev.ps1 -Agent3 -Gpu"]
fn material_allocation_bytes_match_live_requirements() {
    const CHILD: &str = "GPU016_MATERIAL_MEMORY_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }
    let temp = tempfile::Builder::new()
        .prefix("gpu016-material-memory-child-")
        .tempdir()
        .unwrap();
    let stdout = temp.path().join("stdout.log");
    let stderr = temp.path().join("stderr.log");
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::material_allocation_bytes_match_live_requirements");
    let mut process = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            &name,
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env("VK_LAYER_VALIDATE_SYNC", "1")
        .env("VK_VALIDATION_VALIDATE_SYNC", "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(s) = process.try_wait().unwrap() {
            break s;
        }
        if Instant::now() >= end {
            let _ = process.kill();
            let _ = process.wait();
            panic!("GPU016 child timeout");
        }
        thread::sleep(Duration::from_millis(25));
    };
    let stdout = fs::read_to_string(stdout).unwrap();
    let stderr = fs::read_to_string(stderr).unwrap();
    assert!(
        status.success(),
        "GPU016 child {status}\nstdout:{stdout}\nstderr:{stderr}"
    );
    assert!(stdout.contains("GPU016_MATERIAL_MEMORY_JSON="));
    assert!(
        !stderr.contains("Vulkan ERROR") && !stderr.contains("Vulkan WARNING"),
        "GPU016 validation through teardown:{stderr}"
    );
    println!("{stdout}");
}
