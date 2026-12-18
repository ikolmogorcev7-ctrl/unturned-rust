mod animation_set;
mod audio;
mod camera;
mod character_capture;
mod character_cpu;
mod dashboard;
mod fps_counter;
mod gesture_clock;
mod gesture_mask;
mod gesture_menu;
mod ground_motion;
mod held_actions;
#[path = "character_capture/held_material.rs"]
pub mod held_material;
#[path = "character_capture/held_mips.rs"]
pub mod held_mips;
#[path = "character_capture/held_parts.rs"]
pub mod held_parts;
#[path = "character_capture/held_surface.rs"]
pub mod held_surface;
#[path = "character_capture/held_upload.rs"]
pub mod held_upload;
mod highlight;
pub mod inspect_projection;
mod interaction;
#[path = "renderer/item_billboards.rs"]
pub mod item_billboards;
#[path = "renderer/item_emitters.rs"]
pub mod item_emitters;
#[path = "renderer/item_particle_draw.rs"]
pub mod item_particle_draw;
#[path = "renderer/item_particle_stream.rs"]
pub mod item_particle_stream;
#[path = "character_capture/item_particles.rs"]
pub mod item_particles;
mod locomotion_probe;
mod look_pose;
mod pose_layer;
mod projection;
mod random;
mod renderer;
mod scene;
mod stance_controls;
mod viewmodel;
mod vision;

use camera::{CameraHeight, CameraMotion, camera_overlaps_solids, eye_position};
use character_capture::world::{Observer, Preview};
use clap::Parser;
use fps_counter::FpsCounter;
use glam::Vec3;
use locomotion_probe::StanceProbe;
use native_assets::cache::SceneCache;
use native_engine::collision::StaticTriangleScene;
use native_engine::ladder::{LadderInput, LadderVolume, MAX_CLIMB_PITCH, MIN_CLIMB_PITCH};
use native_engine::motion_audio::{
    MotionSoundSample, MotionSoundStats, MotionSoundTracker,
    phase::{GroundSample, NormalBranch, SourceGroundState},
};
use native_engine::stance::PlayerStance;
use native_engine::terrain::HeightField;
use native_engine::{
    Aabb, Simulator, World,
    player::{Player, PlayerInput, StanceChange},
};
use renderer::Renderer;
use scene::SceneGeometry;
use stance_controls::{StanceControls, StanceKey};
use std::{
    collections::HashSet,
    error::Error,
    fmt::Write as _,
    path::PathBuf,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust/Vulkan survival development prototype (U3 SDK based)",
    group = clap::ArgGroup::new("character_source")
        .args(["character_cpu_cache", "character_capture_cache", "character_world_cache"]),
    group = clap::ArgGroup::new("character_draw")
        .args(["character_capture_cache", "character_world_cache", "character_preview"])
        .requires("character_output"),
    group = clap::ArgGroup::new("character_output")
        .args(["character_png", "character_live"]),
    group = clap::ArgGroup::new("frame_limit_or_live")
        .args(["frames", "character_live"])
        .multiple(true),
    group = clap::ArgGroup::new("preview_pair")
        .args(["character_preview", "character_preview_sha256"])
        .multiple(true)
        .conflicts_with_all([
            "character_source", "character_world_root", "character_skin_ordinal",
            "character_expected_generation", "character_frame_nodes", "character_uv",
            "character_colour", "character_colour_sha256", "character_image_sha256",
            "character_pose_clip", "character_walk_clip", "character_pose_swing",
        ]),
    group = clap::ArgGroup::new("explicit_mesh")
        .args(["character_capture_cache", "character_world_cache"])
        .requires_all(["character_expected_generation", "character_skin_ordinal"]),
    group = clap::ArgGroup::new("world_camera")
        .args(["character_observer", "player_view"]),
    group = clap::ArgGroup::new("character_world")
        .args(["character_world_cache", "character_preview"])
        .requires_all(["frame_limit_or_live", "world_camera"])
        .conflicts_with_all(["headless", "audio_bank_test", "audio_self_test",
            "capture", "report", "load", "save"]),
    group = clap::ArgGroup::new("character_input")
        .args(["character_cpu_cache", "character_capture_cache"])
        .requires("character_frame_nodes")
        .conflicts_with_all([
        "audio_bank", "collision_surfaces", "effective_surfaces", "terrain_surfaces",
        "audio_bank_test", "audio_test_surface", "audio_surface", "audio_self_test",
        "scene", "headless", "ticks", "workers", "frames", "player_smoke",
        "realtime_player_smoke", "smoke_move_ticks", "stance_smoke", "recreate_at_frame",
        "gpu_timing", "capture", "uncapped", "width", "height", "report", "load", "save"
    ])
)]
struct Args {
    /// Validate a position-only character cache and deform its meshes on the CPU.
    #[arg(long, value_name = "PATH", conflicts_with = "validation")]
    character_cpu_cache: Option<PathBuf>,
    /// Check a UVPAIR01 stream on the CPU, or use it with a pinned world surface.
    #[arg(long, value_name = "PATH", requires_all = ["character_source", "character_expected_generation"], conflicts_with = "character_capture_cache")]
    character_uv: Option<PathBuf>,
    /// Opaque SURFRG01 images to draw with the selected mesh in the world preview.
    #[arg(long, value_name = "PATH", requires_all = ["character_world_cache", "character_uv", "character_colour_sha256", "character_image_sha256"])]
    character_colour: Option<PathBuf>,
    /// Trusted digest of the complete SURFRG01 file.
    #[arg(long, value_name = "HEX64", requires = "character_colour", value_parser = character_cpu::parse_generation)]
    character_colour_sha256: Option<[u8; 32]>,
    /// Trusted digest of the selected image, including its little-endian dimensions.
    #[arg(long, value_name = "HEX64", requires = "character_colour", value_parser = character_cpu::parse_generation)]
    character_image_sha256: Option<[u8; 32]>,
    /// Draw a single CPU-deformed mesh from a pinned cache, without a world.
    #[arg(long, value_name = "PATH")]
    character_capture_cache: Option<PathBuf>,
    /// Draw a root-relative mesh at the player and capture the final world frame.
    #[arg(long, value_name = "PATH", requires = "character_world_root")]
    character_world_cache: Option<PathBuf>,
    /// Read a pinned selection of mesh, surface and optional clips beside a preview JSON file.
    #[arg(long, value_name = "PATH", requires = "character_preview_sha256")]
    character_preview: Option<PathBuf>,
    /// Keep a pinned preview open for interactive input, without GPU readback or a PNG.
    #[arg(
        long,
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    character_live: bool,
    /// Align two authored contacts (cycle start and midpoint) with step sound requests.
    #[arg(
        long,
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    character_step_sync: bool,
    /// Optional world direction toward the light and ambient intensity of a textured preview.
    #[arg(
        long,
        value_name = "X,Y,Z,AMBIENT",
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    character_light: Option<character_capture::SurfaceLight>,
    /// Trusted digest of the complete preview JSON file.
    #[arg(long, value_name = "HEX64", requires = "character_preview", value_parser = character_cpu::parse_generation)]
    character_preview_sha256: Option<[u8; 32]>,
    /// Explicit unparented node whose local origin marks the feet.
    #[arg(long, requires = "character_world_cache", value_parser = clap::value_parser!(u16).range(0..=255))]
    character_world_root: Option<u16>,
    /// Swing one or two distinct non-root nodes in local space. Separate tracks with / (60 Hz ticks).
    #[arg(
        long,
        requires = "character_world_cache",
        value_name = "NODE,AXIS,DEGREES,PEAK_TICKS[/TRACK]"
    )]
    character_pose_swing: Option<character_cpu::SwingSpec>,
    /// Native joint curves in a bounded JSON file for the selected world cache.
    #[arg(
        long,
        value_name = "PATH",
        requires = "character_world_cache",
        conflicts_with = "character_pose_swing"
    )]
    character_pose_clip: Option<PathBuf>,
    /// Optional paired walk loop for the idle clip in the world preview.
    #[arg(long, value_name = "PATH", requires = "character_pose_clip")]
    character_walk_clip: Option<PathBuf>,
    /// Fixed world-space observer, independent of the player's normal eye.
    #[arg(
        long,
        requires = "character_world",
        allow_hyphen_values = true,
        value_name = "X,Y,Z,TX,TY,TZ"
    )]
    character_observer: Option<Observer>,
    /// Follow the player. Tap Q/E to choose a shoulder, hold to lean. H toggles perspective.
    #[arg(long, value_enum, requires = "character_preview")]
    player_view: Option<camera::third::Start>,
    /// Exercise both shoulders and first person during scripted capture.
    #[arg(long, hide = true, requires_all = ["player_view", "player_smoke"])]
    view_smoke: bool,
    /// Physical interaction key for the target under the cursor.
    #[arg(long, value_enum, default_value = "f")]
    interact_key: interaction::Binding,
    /// Resolution and filter for the interaction silhouette.
    #[arg(long, value_enum, default_value = "low")]
    outline_quality: highlight::Quality,
    /// Physical left and right lean / shoulder keys.
    #[arg(long, default_value = "Q,E")]
    lean_keys: camera::lean::Bindings,
    #[arg(long, hide=true, requires_all=["player_view","player_smoke"], conflicts_with="view_smoke")]
    lean_smoke: Option<camera::lean::Side>,
    #[arg(long, hide = true, requires = "lean_smoke")]
    lean_release_at: Option<u64>,
    /// Fixed elevation for comparing player views in a scripted run.
    #[arg(long, hide = true, requires_all = ["player_view", "player_smoke"], allow_negative_numbers = true, value_parser = clap::value_parser!(i16).range(-90..=90))]
    look_smoke_degrees: Option<i16>,
    /// Play a configured gesture by ID, or use "replace" for the two-clip probe.
    #[arg(long, hide = true, requires_all = ["character_preview", "player_smoke"])]
    gesture_smoke: Option<String>,
    /// Optional local inventory and command profile, bound to the menu theme.
    #[arg(long, requires_all=["inventory_profile_sha256","gesture_theme","player_view"])]
    inventory_profile: Option<PathBuf>,
    #[arg(long, requires = "inventory_profile")]
    inventory_profile_sha256: Option<String>,
    /// Replay world item condition rolls. A fresh seed is used in interactive play.
    #[arg(long, requires = "inventory_profile")]
    loot_seed: Option<u64>,
    /// Bind an animation action outside the gesture menu, e.g. --action-key F5=inspect.
    #[arg(long, requires = "character_preview")]
    action_key: Vec<String>,
    /// Trigger a non-menu action at the start of a deterministic capture.
    #[arg(long, hide=true, requires_all=["character_preview", "player_smoke"],
          conflicts_with_all=["gesture_smoke", "gesture_menu_smoke"])]
    action_smoke: Option<String>,
    /// Hold to show installed gestures. Left click selects, release cancels. Default C.
    #[arg(long, value_enum, ignore_case = true, requires = "character_preview")]
    gesture_menu_key: Option<gesture_menu::Binding>,
    /// Local menu profile with face mapping and skin parameters.
    #[arg(long, requires_all=["character_preview","gesture_theme_sha256"])]
    gesture_theme: Option<PathBuf>,
    #[arg(long, requires = "gesture_theme")]
    gesture_theme_sha256: Option<String>,
    /// Physical UI scale, from 0.5 to 2.0. Default 1.0.
    #[arg(long, requires="character_preview",value_parser=gesture_menu::parse_scale)]
    ui_scale: Option<f32>,
    #[arg(long, hide=true, value_enum,requires_all=["character_preview","player_smoke"],conflicts_with="gesture_smoke")]
    gesture_menu_smoke: Option<gesture_menu::Probe>,
    /// Zero-based index in this cache, independent of any runtime LOD policy.
    #[arg(long, requires = "explicit_mesh")]
    character_skin_ordinal: Option<usize>,
    /// New PNG filename relative to UNTURNED_AGENT_OUTPUTS.
    #[arg(
        long,
        value_name = "NAME.png",
        requires = "character_draw",
        conflicts_with = "audio_bank"
    )]
    character_png: Option<PathBuf>,
    /// Explicit diagnostic frame node for each mesh, in cache order.
    #[arg(long, value_name = "N[,N]", requires = "character_input")]
    character_frame_nodes: Option<character_cpu::FrameNodes>,
    /// Require the cache's canonical SHA-256 generation (64 lowercase hex digits).
    #[arg(long, value_name = "HEX64", requires = "character_source", value_parser = character_cpu::parse_generation)]
    character_expected_generation: Option<[u8; 32]>,
    /// Load a separately imported native movement PCM bank.
    #[arg(long, requires = "scene", conflicts_with_all = ["audio_self_test", "audio_bank_test", "headless"])]
    audio_bank: Option<PathBuf>,
    /// Optional checked interactions.json next to interactions.pcm.
    #[arg(long, requires_all=["audio_bank","inventory_profile","item_audio_sha256"])]
    item_audio: Option<PathBuf>,
    #[arg(long, requires = "item_audio")]
    item_audio_sha256: Option<String>,
    /// Exact scene-bound authored collision companion for automatic sound routing.
    #[arg(long, requires_all = ["audio_bank", "effective_surfaces", "terrain_surfaces"], conflicts_with = "audio_surface")]
    collision_surfaces: Option<PathBuf>,
    /// Checked effective query policy for the settled native scene.
    #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "terrain_surfaces"], conflicts_with = "audio_surface")]
    effective_surfaces: Option<PathBuf>,
    /// Cooked physical terrain materials from the same scene snapshot.
    #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "effective_surfaces"], conflicts_with = "audio_surface")]
    terrain_surfaces: Option<PathBuf>,
    /// Verify original bank clips through native output, then exit before Vulkan.
    #[arg(long, conflicts_with_all = ["scene", "headless", "load", "save", "frames", "capture", "player_smoke", "audio_self_test"])]
    audio_bank_test: Option<PathBuf>,
    #[arg(long, requires = "audio_bank_test")]
    audio_test_surface: Option<String>,
    /// Explicit diagnostic override until imported contact surfaces are available.
    #[arg(long, hide = true, requires = "audio_bank")]
    audio_surface: Option<String>,
    /// Play quiet synthetic diagnostic tones, verify native callbacks, then exit (no Vulkan).
    #[arg(long, conflicts_with_all = ["scene", "headless", "load", "save", "frames", "capture", "player_smoke"])]
    audio_self_test: bool,
    /// Load a separately imported native scene cache; original Steam files are never opened here.
    #[arg(long, conflicts_with_all = ["load", "save", "headless"])]
    scene: Option<PathBuf>,
    /// Run deterministic CPU simulation without opening a window or loading Vulkan.
    #[arg(long)]
    headless: bool,
    #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
    ticks: u64,
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
    workers: u16,
    /// Exit automatically after this many presented frames (GPU smoke check).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    frames: Option<u64>,
    /// Script walking, sprinting and a jump. Ignore live movement and camera input.
    #[arg(long, requires = "frames", conflicts_with = "headless")]
    player_smoke: bool,
    /// Internal probe: scripted input with the real fixed-step clock and interpolated presentation.
    #[arg(long, hide = true, requires = "player_smoke")]
    realtime_player_smoke: bool,
    /// Internal traversal probe; default scripted forward motion lasts 90 ticks.
    #[arg(long, hide = true, requires = "player_smoke", value_parser = clap::value_parser!(u64).range(1..=60000))]
    smoke_move_ticks: Option<u64>,
    /// Script normal walking instead of holding sprint in a character preview.
    #[arg(long, hide = true, requires_all = ["player_smoke", "character_preview"])]
    smoke_walk: bool,
    /// Internal probe: lower at tick 30, attempt standing at 120..150 and after traversal.
    #[arg(long, hide = true, requires = "player_smoke")]
    stance_smoke: Option<StanceProbe>,
    /// Internal GPU probe for swapchain rebuilds without UI automation.
    #[arg(long, hide = true, requires = "frames", conflicts_with = "headless", value_parser = clap::value_parser!(u64).range(1..))]
    recreate_at_frame: Option<u64>,
    /// Require Khronos Vulkan validation layer and fail on validation errors.
    #[arg(long)]
    validation: bool,
    /// Measure GPU render commands with timestamp queries. Profiling gates
    /// acquisition at the top of the pipeline to exclude image-wait time.
    #[arg(long, conflicts_with = "headless")]
    gpu_timing: bool,
    /// Save the first presented Vulkan frame as a PNG image.
    #[arg(long, conflicts_with = "headless", value_name = "PATH.png")]
    capture: Option<PathBuf>,
    /// Prefer immediate presentation, then mailbox, for uncapped GPU measurements.
    #[arg(long, conflicts_with = "headless")]
    uncapped: bool,
    /// Requested framebuffer width in physical pixels.
    #[arg(long, default_value_t = 1280, default_value_if("character_world_cache", clap::builder::ArgPredicate::IsPresent, "512"),
        default_value_if("character_preview", clap::builder::ArgPredicate::IsPresent, "512"), value_parser = clap::value_parser!(u32).range(64..=8192))]
    width: u32,
    /// Requested framebuffer height in physical pixels.
    #[arg(long, default_value_t = 720, default_value_if("character_world_cache", clap::builder::ArgPredicate::IsPresent, "384"),
        default_value_if("character_preview", clap::builder::ArgPredicate::IsPresent, "384"), value_parser = clap::value_parser!(u32).range(64..=8192))]
    height: u32,
    /// Write a machine-readable run report to this file.
    #[arg(long)]
    report: Option<PathBuf>,
    /// Load this prototype's world JSON (does not read original game saves).
    #[arg(long)]
    load: Option<PathBuf>,
    /// Save this prototype's world JSON on successful exit.
    #[arg(long)]
    save: Option<PathBuf>,
}

#[derive(serde::Serialize)]
struct Report {
    mode: &'static str,
    ticks: u64,
    workers: usize,
    bodies: usize,
    checksum: u64,
    presented_frames: u64,
    gpu: Option<String>,
    validation_enabled: bool,
    validation_errors: usize,
    capture: Option<PathBuf>,
    present_mode: Option<String>,
    average_fps: Option<f64>,
    p99_frame_ms: Option<f64>,
    measured_frames: usize,
    average_gpu_ms: Option<f64>,
    p99_gpu_ms: Option<f64>,
    gpu_measured_frames: usize,
    gpu_timing_requested: bool,
    gpu_timestamp_scope: Option<&'static str>,
    width: u32,
    height: u32,
    player: Option<PlayerReport>,
    mesh: MeshReport,
    texture_upload: Option<renderer::TextureStats>,
    cull_mode: Option<&'static str>,
    swapchain_builds: u64,
    forced_swapchain_recreation: bool,
    vertex_stride: usize,
    scene: Option<SceneReport>,
    simulation_hz: u32,
    monitor_refresh_hz: Option<f64>,
    camera_interpolation_enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_world: Option<serde_json::Value>,
}

#[derive(serde::Serialize)]
struct SceneReport {
    map: String,
    cache_schema: u32,
    instances: usize,
    source_files: usize,
    terrain_dimensions: [usize; 2],
    textures: usize,
    texture_bytes: usize,
    box_colliders: usize,
    triangle_colliders: usize,
    ladders: usize,
    diagnostics: Vec<String>,
}
impl From<&SceneCache> for SceneReport {
    fn from(scene: &SceneCache) -> Self {
        Self {
            map: scene.map.clone(),
            cache_schema: scene.schema,
            instances: scene.instances.len(),
            source_files: scene.sources.len(),
            terrain_dimensions: scene.terrain.dimensions,
            textures: scene.textures.len(),
            texture_bytes: scene.textures.iter().map(|t| t.rgba.len()).sum(),
            box_colliders: scene.box_colliders.len(),
            triangle_colliders: scene.triangle_colliders.len(),
            ladders: scene.ladders.len(),
            diagnostics: scene.diagnostics.clone(),
        }
    }
}

#[derive(Clone, Copy, Default, serde::Serialize)]
struct MeshReport {
    static_vertices: usize,
    dynamic_vertices: usize,
    static_geometry_builds: u64,
    dynamic_geometry_builds: u64,
    uploaded_vertex_bytes: u64,
    static_uploads: u64,
    dynamic_uploads: u64,
}

#[derive(serde::Serialize)]
struct PlayerReport {
    vitals: native_engine::life::Vitals,
    audio: Option<audio::PlaybackReport>,
    audio_contacts: Option<audio::contacts::ContactReport>,
    audio_surface_override: Option<String>,
    motion_sound: MotionSoundStats,
    motion_sound_errors: u64,
    position: [f32; 3],
    velocity: [f32; 3],
    grounded: bool,
    camera_position: [f32; 3],
    horizontal_distance: f32,
    maximum_foot_height: f32,
    jumps_started: u64,
    ticks: u64,
    scripted: bool,
    climbing: bool,
    climbing_ladder: Option<String>,
    climb_ticks: u64,
    ladder_attachments: u64,
    ladder_exits: u64,
    climb_up_distance: f32,
    stance: &'static str,
    collider_height: f32,
    stance_changes: u64,
    blocked_stand_attempts: u64,
    crouch_ticks: u64,
    prone_ticks: u64,
    minimum_camera_height: f32,
    camera_ceiling_clamps: u64,
    camera_clearance_violations: Option<u64>,
    horizontal_stall_ticks: Option<u64>,
    maximum_horizontal_stall_ticks: Option<u64>,
}

struct GpuInfo {
    name: String,
    present_mode: String,
    width: u32,
    height: u32,
    mesh: MeshReport,
    texture_upload: renderer::TextureStats,
    swapchain_builds: u64,
    forced_swapchain_recreation: bool,
    monitor_refresh_hz: Option<f64>,
}
impl GpuInfo {
    fn from_renderer(renderer: &Renderer, window: &Window) -> Self {
        let [width, height] = renderer.dimensions();
        Self {
            name: renderer.device_name().to_owned(),
            present_mode: format!("{:?}", renderer.present_mode()),
            width,
            height,
            mesh: MeshReport::default(),
            texture_upload: renderer.texture_stats(),
            swapchain_builds: renderer.swapchain_builds(),
            forced_swapchain_recreation: false,
            monitor_refresh_hz: window
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz())
                .filter(|v| *v > 0)
                .map(|v| f64::from(v) / 1000.),
        }
    }
}

#[derive(Default)]
struct RunOutcome<'a> {
    frames: u64,
    gpu: Option<GpuInfo>,
    frame_times_ms: &'a [f64],
    gpu_frame_times_ms: &'a [f64],
    player: Option<PlayerReport>,
    scene: Option<&'a SceneCache>,
    character_world: Option<serde_json::Value>,
}

fn duration_summary(samples: &[f64]) -> (Option<f64>, Option<f64>) {
    if samples.is_empty() {
        return (None, None);
    }
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let p99 = sorted[((sorted.len() as f64 * 0.99).ceil() as usize).saturating_sub(1)];
    (Some(mean), Some(p99))
}

fn finish(
    args: &Args,
    world: &World,
    simulator: &Simulator,
    outcome: RunOutcome<'_>,
) -> Result<(), Box<dyn Error>> {
    let RunOutcome {
        frames,
        gpu,
        frame_times_ms,
        gpu_frame_times_ms,
        player,
        scene,
        character_world,
    } = outcome;
    // Inter-present intervals start at frame 2. For longer runs, measure only
    // frames after the first 30 warmup presentations.
    let measured = if frames > 30 {
        &frame_times_ms[29.min(frame_times_ms.len())..]
    } else {
        frame_times_ms
    };
    let (mean, p99_frame_ms) = duration_summary(measured);
    let (average_gpu_ms, p99_gpu_ms) = duration_summary(gpu_frame_times_ms);
    let report = Report {
        mode: if args.headless { "headless" } else { "vulkan" },
        ticks: world.tick,
        workers: simulator.workers(),
        bodies: world.bodies.len(),
        checksum: world.checksum(),
        presented_frames: frames,
        gpu: gpu.as_ref().map(|info| info.name.clone()),
        validation_enabled: args.validation && !args.headless,
        validation_errors: Renderer::validation_errors(),
        capture: args.capture.clone().or_else(|| args.character_png.clone()),
        character_world,
        present_mode: gpu.as_ref().map(|info| info.present_mode.clone()),
        average_fps: mean.filter(|value| *value > 0.).map(|value| 1000. / value),
        p99_frame_ms,
        measured_frames: measured.len(),
        average_gpu_ms,
        p99_gpu_ms,
        gpu_measured_frames: gpu_frame_times_ms.len(),
        gpu_timing_requested: args.gpu_timing,
        gpu_timestamp_scope: (!gpu_frame_times_ms.is_empty())
            .then_some("render_commands_excluding_acquire_present_and_capture"),
        width: gpu.as_ref().map_or(0, |info| info.width),
        height: gpu.as_ref().map_or(0, |info| info.height),
        player,
        mesh: gpu
            .as_ref()
            .map_or_else(MeshReport::default, |info| info.mesh),
        texture_upload: gpu.as_ref().map(|info| info.texture_upload),
        cull_mode: gpu.as_ref().map(|_| "BACK"),
        swapchain_builds: gpu.as_ref().map_or(0, |info| info.swapchain_builds),
        forced_swapchain_recreation: gpu
            .as_ref()
            .is_some_and(|info| info.forced_swapchain_recreation),
        vertex_stride: std::mem::size_of::<scene::Vertex>(),
        scene: scene.map(SceneReport::from),
        simulation_hz: 60,
        monitor_refresh_hz: gpu.as_ref().and_then(|g| g.monitor_refresh_hz),
        camera_interpolation_enabled: !args.headless
            && (!args.player_smoke || args.realtime_player_smoke),
    };
    let json = serde_json::to_string_pretty(&report)?;
    println!("{json}");
    if let Some(path) = &args.report {
        std::fs::write(path, &json)?;
    }
    if report.validation_errors != 0 {
        return Err("Vulkan validation reported errors".into());
    }
    if let Some(path) = &args.save {
        std::fs::write(path, world.to_json()?)?;
    }
    Ok(())
}

struct App {
    args: Args,
    world: World,
    simulator: Simulator,
    renderer: Option<Renderer>,
    preview: Option<Preview>,
    window: Option<Window>,
    keys: HashSet<KeyCode>,
    player: Player,
    life: native_engine::life::Life,
    vision: vision::VisionInput,
    motion_sound: MotionSoundTracker,
    motion_sound_errors: u64,
    playback: Option<audio::Playback>,
    contacts: Option<audio::contacts::ContactWorld>,
    source_ground: SourceGroundState<audio::contacts::SurfaceToken>,
    audio_listener: [f32; 3],
    camera_motion: CameraMotion,
    camera_height: CameraHeight,
    stance_controls: StanceControls,
    input_started: Instant,
    stance_changes: u64,
    blocked_stand_attempts: u64,
    crouch_ticks: u64,
    prone_ticks: u64,
    minimum_camera_height: f32,
    camera_ceiling_clamps: u64,
    camera_clearance_violations: u64,
    horizontal_stall_ticks: u64,
    horizontal_stall_run: u64,
    maximum_horizontal_stall_ticks: u64,
    jump_pending: bool,
    interaction: interaction::Interaction,
    mouse_captured: bool,
    menu: gesture_menu::Menu,
    dashboard: dashboard::Dashboard,
    player_ticks: u64,
    horizontal_distance: f32,
    maximum_foot_height: f32,
    jumps_started: u64,
    climb_ticks: u64,
    ladder_attachments: u64,
    ladder_exits: u64,
    climb_up_distance: f32,
    last_scripted_frame: Option<u64>,
    last_title: Instant,
    fps_counter: FpsCounter,
    yaw: f32,
    pitch: f32,
    last_frame: Instant,
    accumulator: Duration,
    frames: u64,
    gpu: Option<GpuInfo>,
    error: Option<String>,
    resized: bool,
    captured: bool,
    previous_present: Option<Instant>,
    frame_times_ms: Vec<f64>,
    gpu_frame_times_ms: Vec<f64>,
    geometry: SceneGeometry,
    forced_recreation_done: bool,
    imported_scene: Option<SceneCache>,
    terrain: Option<HeightField>,
    triangle_scene: Option<StaticTriangleScene>,
    ladders: Vec<LadderVolume>,
}

impl App {
    fn presentation_alpha(&self) -> f64 {
        // Scripted GPU probes deliberately use one whole tick per frame. Real
        // presentation interpolates the last two completed 60Hz physics states.
        if self.args.player_smoke && !self.args.realtime_player_smoke {
            1.
        } else {
            (self.accumulator.as_secs_f64() * 60.).clamp(0., 1.)
        }
    }

    fn presentation_feet(&self) -> Vec3 {
        self.camera_motion.sample(self.presentation_alpha())
    }

    fn camera_sample(&self, feet: Vec3) -> (Vec3, bool) {
        eye_position(
            feet,
            self.camera_height.height(),
            &self.world.obstacles,
            self.triangle_scene.as_ref(),
        )
    }
    fn eye(&self) -> Vec3 {
        self.camera_sample(self.presentation_feet()).0
    }
    fn player_report(&self) -> PlayerReport {
        PlayerReport {
            vitals: self.life.vitals(),
            audio: self.playback.as_ref().map(audio::Playback::report),
            audio_contacts: self
                .contacts
                .as_ref()
                .map(audio::contacts::ContactWorld::report),
            audio_surface_override: self.args.audio_surface.clone(),
            motion_sound: self.motion_sound.stats(),
            motion_sound_errors: self.motion_sound_errors,
            position: self.player.position,
            velocity: self.player.velocity,
            grounded: self.player.grounded,
            camera_position: self.eye().to_array(),
            horizontal_distance: self.horizontal_distance,
            maximum_foot_height: self.maximum_foot_height,
            jumps_started: self.jumps_started,
            ticks: self.player_ticks,
            scripted: self.args.player_smoke,
            climbing: self.player.is_climbing(),
            climbing_ladder: self
                .player
                .climbing_ladder_index()
                .and_then(|index| self.imported_scene.as_ref()?.ladders.get(index))
                .map(|l| l.id.clone()),
            climb_ticks: self.climb_ticks,
            ladder_attachments: self.ladder_attachments,
            ladder_exits: self.ladder_exits,
            climb_up_distance: self.climb_up_distance,
            stance: self.player.stance().as_str(),
            collider_height: self.player.height(),
            stance_changes: self.stance_changes,
            blocked_stand_attempts: self.blocked_stand_attempts,
            crouch_ticks: self.crouch_ticks,
            prone_ticks: self.prone_ticks,
            minimum_camera_height: self.minimum_camera_height,
            camera_ceiling_clamps: self.camera_ceiling_clamps,
            camera_clearance_violations: self
                .args
                .stance_smoke
                .map(|_| self.camera_clearance_violations),
            horizontal_stall_ticks: self
                .args
                .player_smoke
                .then_some(self.horizontal_stall_ticks),
            maximum_horizontal_stall_ticks: self
                .args
                .player_smoke
                .then_some(self.maximum_horizontal_stall_ticks),
        }
    }
    fn use_button(&mut self, button: MouseButton, pressed: bool) {
        if (button == MouseButton::Left) != self.vision.controls.swap {
            self.dashboard.primary_button(pressed, &self.life);
        } else {
            self.dashboard.secondary_button(pressed, &self.life);
        }
    }
    fn capture_mouse(&mut self, capture: bool) {
        if !capture {
            self.dashboard.cancel_primary();
        }
        self.set_cursor_grab(capture);
    }
    fn set_cursor_grab(&mut self, capture: bool) {
        if let Some(window) = &self.window {
            if capture {
                self.mouse_captured = window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
                    .is_ok();
            } else {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                self.mouse_captured = false;
            }
            window.set_cursor_visible(!self.mouse_captured);
        }
    }
    fn check_sound_ground(
        &mut self,
        feet: [f32; 3],
        controller_grounded: bool,
    ) -> Option<GroundSample<audio::contacts::SurfaceToken>> {
        let contacts = self.contacts.as_mut()?;
        let meshes = self.triangle_scene.as_ref()?;
        match contacts.query(
            feet,
            controller_grounded,
            &self.world.obstacles,
            meshes,
            self.terrain.as_ref(),
        ) {
            Ok(sample) => Some(sample),
            Err(_) => {
                self.motion_sound_errors = self.motion_sound_errors.saturating_add(1);
                // A failed observation is silent and never restores the old surface.
                GroundSample::new(feet, false, None).ok()
            }
        }
    }
    // Local prototype respawn. Inventory and the static world stay in place.
    fn respawn_local(&mut self) {
        self.player = if let (Some(scene), Some(terrain)) = (&self.imported_scene, &self.terrain) {
            Player::spawn_on_terrain(scene.spawn, terrain)
        } else {
            Player::spawn([0., 0., 10.])
        };
        self.life = Default::default();
        self.vision.update(self.life.vision());
        self.dashboard.cancel_primary();
        self.dashboard.update_vitals(self.life.vitals());
        self.stance_controls = Default::default();
        self.camera_motion = CameraMotion::new(self.player.position);
        self.camera_height = CameraHeight::new(self.player.eye_height());
        self.source_ground = SourceGroundState::new();
        self.interaction.cancel();
    }
    fn step_player(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let move_ticks = self.args.smoke_move_ticks.unwrap_or(90);
        let scripted_moving = if self.args.stance_smoke.is_some() {
            StanceProbe::moving(self.player_ticks, move_ticks)
        } else {
            self.player_ticks < move_ticks
        };
        let desired = if let Some(stance) = self.args.scripted_stance(self.player_ticks, move_ticks)
        {
            stance
        } else {
            self.stance_controls.sample(
                self.player.stance(),
                self.jump_pending || self.keys.contains(&KeyCode::Space),
                self.player.is_climbing(),
                self.input_started.elapsed(),
            )
        };
        // The engine resolves automatic ladder entry before ground stance
        // requests, matching SDK stance.simulate's order before movement.
        let pose_request = self
            .preview
            .as_ref()
            .and_then(Preview::held)
            .and_then(|h| h.request())
            .filter(|_| !self.player.is_climbing() && self.player.stance() != PlayerStance::Prone);
        self.player.request_stance(pose_request.unwrap_or(desired));
        let input = if (self.menu.is_open() || self.dashboard.open()) && !self.args.player_smoke {
            PlayerInput::default()
        } else if self.args.player_smoke {
            PlayerInput {
                wish_direction: if scripted_moving {
                    if self.imported_scene.is_some() {
                        [self.yaw.sin(), -self.yaw.cos()]
                    } else {
                        [0., -1.]
                    }
                } else {
                    [0.; 2]
                },
                sprint: !self.args.smoke_walk,
                jump: self.args.stance_smoke.is_none() && self.player_ticks == 30,
            }
        } else {
            let forward =
                Vec3::new(self.yaw.sin(), 0., -self.yaw.cos()) * self.vision.controls.forward;
            let right = Vec3::new(self.yaw.cos(), 0., self.yaw.sin()) * self.vision.controls.right;
            let mut wish = Vec3::ZERO;
            for (key, direction) in [
                (KeyCode::KeyW, forward),
                (KeyCode::KeyS, -forward),
                (KeyCode::KeyD, right),
                (KeyCode::KeyA, -right),
            ] {
                if self.keys.contains(&key) {
                    wish += direction;
                }
            }
            PlayerInput {
                wish_direction: [wish.x, wish.z],
                sprint: self.keys.contains(&KeyCode::ShiftLeft),
                jump: std::mem::take(&mut self.jump_pending) || self.keys.contains(&KeyCode::Space),
            }
        };
        // Tutorial enables legacy oxygen height with default water elevation 0.
        // Imported static geometry currently supplies no water or weather volumes.
        let environment =
            native_engine::life::Environment::from_height(self.player.position[1], 0.);
        let input = self.life.begin_tick(input, environment);
        let previous = self.player.position;
        let grounded = self.player.grounded;
        let was_climbing = self.player.is_climbing();
        // Keep the source cache snapshot and material pose before movement.
        // Querying geometry updates diagnostics, never this source cache.
        let source_was_grounded = self.source_ground.cached_grounded();
        let pre_sound_ground = self.check_sound_ground(previous, grounded);
        let ladder_input = LadderInput {
            view_forward: [self.yaw.sin(), -self.yaw.cos()],
            forward: if (self.menu.is_open() || self.dashboard.open()) && !self.args.player_smoke {
                0.
            } else if self.args.player_smoke {
                if scripted_moving { 1. } else { 0. }
            } else {
                (u8::from(self.keys.contains(&KeyCode::KeyW)) as f32
                    - u8::from(self.keys.contains(&KeyCode::KeyS)) as f32)
                    * self.vision.controls.forward
            },
        };
        let busy = self.dashboard.using_item();
        if self.life.alive() && !busy && self.activate_focus(ladder_input.forward) {
            // The approach has already committed this tick's ladder movement.
            self.audio_listener = (Vec3::from_array(self.player.position)
                + Vec3::Y * self.player.eye_height())
            .to_array();
        } else if let (Some(terrain), Some(triangles)) = (&self.terrain, &self.triangle_scene) {
            self.player.step_on_scene_with_ladders(
                input,
                ladder_input,
                &self.world.obstacles,
                terrain,
                triangles,
                if busy { &[] } else { &self.ladders },
            );
        } else {
            self.player.step(input, &self.world.obstacles);
        }
        match self.player.last_stance_change() {
            StanceChange::Applied => self.stance_changes += 1,
            StanceChange::BlockedByGeometry if desired == PlayerStance::Stand => {
                self.blocked_stand_attempts += 1;
            }
            _ => {}
        }
        // The prototype floor is finite. Keep the controller on its visible playground.
        for axis in [0, 2].into_iter().filter(|_| self.terrain.is_none()) {
            let bounded = self.player.position[axis].clamp(-31., 31.);
            if bounded != self.player.position[axis] {
                self.player.velocity[axis] = 0.;
            }
            self.player.position[axis] = bounded;
        }
        // Scripted traversal reports distinguish merely reaching a platform
        // from stopping at its edge first. A stall is <10% of commanded forward
        // progress, excluding intentional rest and vertical ladder movement.
        if self.args.player_smoke {
            let wish_length = input.wish_direction[0].hypot(input.wish_direction[1]);
            let stalled = if wish_length > 0.1 && !was_climbing && !self.player.is_climbing() {
                let progress = ((self.player.position[0] - previous[0]) * input.wish_direction[0]
                    + (self.player.position[2] - previous[2]) * input.wish_direction[1])
                    / wish_length;
                let commanded = wish_length.min(1.)
                    * self.player.stance().speed(input.sprint)
                    * native_engine::FIXED_DT;
                progress < commanded * 0.1
            } else {
                false
            };
            self.horizontal_stall_ticks += u64::from(stalled);
            self.horizontal_stall_run = if stalled {
                self.horizontal_stall_run + 1
            } else {
                0
            };
            self.maximum_horizontal_stall_ticks = self
                .maximum_horizontal_stall_ticks
                .max(self.horizontal_stall_run);
        }
        self.horizontal_distance += ((self.player.position[0] - previous[0]).powi(2)
            + (self.player.position[2] - previous[2]).powi(2))
        .sqrt();
        self.maximum_foot_height = self.maximum_foot_height.max(self.player.position[1]);
        let climbing = self.player.is_climbing();
        let jumped = input.jump
            && !was_climbing
            && !climbing
            && grounded
            && !self.player.grounded
            && self.player.velocity[1] > 0.;
        self.jumps_started += u64::from(jumped);
        // Gameplay samples the controller, even on a machine without an audio device.
        let motion = self.player.motion_state(input);
        let fracture = self.life.finish_tick(
            motion.sprinting && motion.requested_moving,
            jumped,
            if was_climbing || climbing {
                None
            } else {
                self.player.landing_impact()
            },
        );
        if fracture && let Some(audio) = self.playback.as_mut() {
            audio.fracture(self.player.eye_height());
        }
        let aim = dashboard::Aim {
            origin: Vec3::from_array(self.player.position) + Vec3::Y * self.player.eye_height(),
            direction: self.forward(),
            world: native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
        };
        // This frame's input was sampled before Life. Observe expiry and
        // a possible new dose separately, even on the same equipment frame.
        let expired_swap = self.vision.update(self.life.vision());
        self.dashboard.advance_use(
            &mut self.life,
            self.player_ticks + 1,
            climbing,
            Some(aim),
            self.preview.as_mut(),
        )?;
        let dose_swap = self.vision.update(self.life.vision());
        if expired_swap != dose_swap {
            self.dashboard.swap_held_buttons(&self.life);
        }
        self.dashboard.update_vitals(self.life.vitals());
        if !self.life.alive() {
            self.menu.close();
            self.interaction.cancel();
            self.jump_pending = false;
            self.keys.clear();
            self.stance_controls.cancel_keys();
        }
        self.climb_ticks += u64::from(climbing);
        self.ladder_attachments += u64::from(!was_climbing && climbing);
        self.ladder_exits += u64::from(was_climbing && !climbing);
        if was_climbing || climbing {
            self.climb_up_distance += (self.player.position[1] - previous[1]).max(0.);
        }
        self.crouch_ticks += u64::from(self.player.stance() == PlayerStance::Crouch);
        self.prone_ticks += u64::from(self.player.stance() == PlayerStance::Prone);
        let source_outcome = if self.contacts.is_some() {
            if climbing {
                let sample = self
                    .contacts
                    .as_mut()
                    .and_then(|contacts| contacts.ladder(previous).ok());
                if let Some(sample) = sample {
                    self.source_ground.record_single_check(sample)
                }
                sample.map(
                    |current| native_engine::motion_audio::phase::GroundPhaseOutcome {
                        current,
                        landing: None,
                    },
                )
            } else if let Some(pre) = pre_sound_ground {
                let post = if !source_was_grounded {
                    self.check_sound_ground(self.player.position, self.player.grounded)
                } else {
                    None
                };
                match self
                    .source_ground
                    .begin(pre)
                    .finish(NormalBranch::MoveAndLanding, post)
                {
                    Ok(outcome) => Some(outcome),
                    Err(_) => {
                        self.motion_sound_errors = self.motion_sound_errors.saturating_add(1);
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let sound_grounded = if self.contacts.is_some() {
            source_outcome.is_some_and(|outcome| outcome.current.grounded())
        } else {
            self.player.grounded
        };
        let landing_impact = if was_climbing || climbing {
            None
        } else if self.contacts.is_some() {
            source_outcome
                .and_then(|outcome| outcome.landing)
                .and(self.player.move_vertical_velocity())
        } else {
            self.player.landing_impact()
        };
        // Source material is retained from PRE or POST according to the old
        // source cache, while the event is emitted from the current player pose.
        if pose_request == Some(motion.stance) && !self.player.is_climbing() {
            self.stance_controls.adopt(motion.stance);
        }
        if let Some(preview) = &mut self.preview {
            preview.resolve_pose(
                &motion,
                self.player_ticks + 1,
                input.wish_direction,
                self.yaw,
            )?;
        }
        let sound_sample = MotionSoundSample::local(
            motion,
            (self.player_ticks + 1) as f64 * f64::from(native_engine::FIXED_DT),
            sound_grounded,
            landing_impact,
        );
        let surface = if let Some(contacts) = &self.contacts {
            source_outcome
                .and_then(|outcome| outcome.current.material())
                .and_then(|token| contacts.material_name(token))
        } else if climbing {
            Some("Tile")
        } else {
            self.args.audio_surface.as_deref()
        };
        // Most recent actual presentation camera, including height smoothing
        // and ceiling constraints. No additional collision query per audio tick.
        let listener = self.audio_listener;
        let playback = &mut self.playback;
        let timing = self
            .motion_sound
            .advance_with_timing(sound_sample, |request| {
                playback
                    .as_mut()
                    .is_some_and(|audio| audio.handle(request, surface, listener))
            });
        if timing.is_err() {
            self.motion_sound_errors = self.motion_sound_errors.saturating_add(1);
        }
        if let Some(preview) = &mut self.preview {
            if self.args.character_step_sync {
                if let Ok(timing) = timing {
                    preview.record_step_motion(&sound_sample, timing);
                }
            } else {
                preview.record_motion(&motion, previous);
            }
        }
        self.dashboard.step_drops(native_engine::ground::DropWorld {
            boxes: &self.world.obstacles,
            terrain: self.terrain.as_ref(),
            triangles: self.triangle_scene.as_ref(),
        });
        self.player_ticks += 1;
        self.camera_motion.record_tick(motion.position);
        Ok(())
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl ToString) {
        self.error = Some(error.to_string());
        event_loop.exit();
    }
    fn forward(&self) -> Vec3 {
        Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        )
    }
    fn frame(&mut self) -> Result<(), Box<dyn Error>> {
        let now = Instant::now();
        let delta = (now - self.last_frame).min(Duration::from_millis(250));
        self.last_frame = now;
        let dt = delta.as_secs_f32();
        let look_dt = if self.menu.is_open() || self.dashboard.open() {
            0.
        } else {
            dt
        };
        if self.keys.contains(&KeyCode::ArrowLeft) {
            self.yaw -= look_dt * self.vision.controls.yaw;
        }
        if self.keys.contains(&KeyCode::ArrowRight) {
            self.yaw += look_dt * self.vision.controls.yaw;
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            self.pitch += look_dt * self.vision.controls.pitch;
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            self.pitch -= look_dt * self.vision.controls.pitch;
        }
        self.pitch = self.pitch.clamp(-1.569, 1.569);
        if self.args.player_smoke && !self.args.realtime_player_smoke {
            if self.last_scripted_frame != Some(self.frames) {
                self.step_player()?;
                self.simulator.step(&mut self.world);
                self.last_scripted_frame = Some(self.frames);
            }
        } else {
            self.accumulator += delta;
            let step = Duration::from_secs_f64(1. / 60.);
            while self.accumulator >= step {
                self.step_player()?;
                self.simulator.step(&mut self.world);
                self.accumulator -= step;
            }
        }
        let camera_dt = if self.args.player_smoke && !self.args.realtime_player_smoke {
            1. / 60.
        } else {
            dt
        };
        self.camera_height
            .update(self.player.eye_height(), camera_dt);
        let alpha = self.presentation_alpha();
        let feet = self.camera_motion.sample(alpha);
        let (eye, clamped) = self.camera_sample(feet);
        self.audio_listener = eye.to_array();
        self.camera_ceiling_clamps += u64::from(clamped);
        let eye_height = eye.y - feet.y;
        self.minimum_camera_height = self.minimum_camera_height.min(eye_height);
        if clamped {
            self.camera_height.limit(eye_height);
        }
        if self.args.stance_smoke.is_some() {
            self.camera_clearance_violations += u64::from(camera_overlaps_solids(
                eye,
                &self.world.obstacles,
                self.triangle_scene.as_ref(),
            ));
        }
        if let Some(degrees) = self.args.look_smoke_degrees {
            self.pitch = f32::from(degrees).to_radians();
        }
        if self.player.is_climbing() {
            self.pitch = self.pitch.clamp(MIN_CLIMB_PITCH, MAX_CLIMB_PITCH);
        } else {
            let [minimum, maximum] = self.player.stance().pitch_limits_radians();
            // Avoid the view matrix singularity at exactly vertical pitch.
            self.pitch = self.pitch.clamp(minimum.max(-1.569), maximum.min(1.569));
        }
        if self
            .preview
            .as_ref()
            .and_then(Preview::held)
            .is_some_and(|h| h.level_view())
        {
            self.pitch = 0.;
        }
        let forward = self.forward();
        self.update_title(now, false);
        let window = self.window.as_ref().unwrap();
        let size = window.inner_size();
        if self.args.character_png.is_some() {
            Preview::check_window(window)?;
        } else if size.width == 0 || size.height == 0 || window.is_minimized() == Some(true) {
            self.fps_counter.reset_measurement();
            return Ok(());
        }
        let r = self.renderer.as_mut().unwrap();
        if !self.forced_recreation_done && self.args.recreate_at_frame == Some(self.frames) {
            self.resized = true;
            self.forced_recreation_done = true;
        }
        if self.resized {
            r.recreate(window)?;
            if let Some(p) = &self.preview {
                self.menu.prepare(
                    r,
                    p.gesture_ids(),
                    self.args.player_view.is_some() && !self.ladders.is_empty(),
                )?;
            }
            self.dashboard
                .resize(r.dimensions(), self.args.ui_scale.unwrap_or(1.));
            self.gpu = Some(GpuInfo::from_renderer(r, window));
            self.resized = false;
        }
        self.sync_drops()?;
        if let Some(preview) = &mut self.preview {
            self.dashboard
                .sync_equipment(preview, self.player_ticks, &self.life)?;
        }
        self.dashboard.drain_sounds(
            self.playback.as_mut(),
            self.audio_listener,
            self.player.position,
        );
        self.sync_menu_context();
        self.drive_menu_probe()?;
        self.geometry.update(&self.world)?;
        if let Some(preview) = &mut self.preview {
            if self.frames == 0
                && let Some(side) = self.args.lean_smoke
            {
                preview.select_shoulder(side);
            }
            preview.update_camera(
                camera::third::Frame {
                    feet,
                    eye,
                    yaw: self.yaw,
                    pitch: self.pitch,
                    stance: self.player.stance(),
                    dt: camera_dt,
                    obstacles: &self.world.obstacles,
                    triangles: self.triangle_scene.as_ref(),
                    terrain: self.terrain.as_ref(),
                },
                self.args.view_smoke.then_some(self.frames),
                if self.menu.is_open() || self.dashboard.open() {
                    None
                } else if self.args.player_smoke {
                    self.args
                        .lean_smoke
                        .filter(|_| self.args.lean_release_at.is_none_or(|t| self.frames < t))
                } else {
                    self.args.lean_keys.held(&self.keys)
                },
            )?;
        }
        let hint = self.update_focus(self.preview.as_ref().and_then(Preview::current_view));
        let selected = self.interaction.selected_item();
        self.geometry.highlight.update(
            selected
                .map(|i| i.id as usize)
                .or(self.geometry.outlined_object),
            self.args.outline_quality,
            camera_dt,
        );
        let r = self.renderer.as_mut().unwrap();
        r.set_ground(
            self.dashboard.ground_instances(),
            self.player.position,
            selected.map(|i| (i.id, self.dashboard.highlight(i.kind))),
        );
        let capture = self.args.capture.as_deref().filter(|_| !self.captured);
        let outcome = if let Some(preview) = &mut self.preview {
            preview.sample_pose(self.player_ticks, alpha as f32)?;
            self.dashboard.inspect(
                preview,
                self.player_ticks,
                self.life.alive().then(|| self.player.stance()),
                camera_dt,
            )?;
            if !self
                .dashboard
                .draw(r, &mut self.menu, preview.face_index(), hint)
            {
                self.menu
                    .draw(r, preview.gesture_ids(), hint, |list, theme| {
                        self.dashboard.draw_hotbar(list, theme);
                    });
            }
            preview.draw(r, &self.geometry, feet, self.yaw, self.frames)?
        } else {
            r.draw(&self.geometry, eye, eye + forward, capture)?
        };
        // Timestamp results come from an already-completed submission at the
        // existing fence wait. No extra GPU wait is introduced for profiling.
        if let Some(milliseconds) = r.take_gpu_frame_time_ms()
            && self.frames >= 30
        {
            fps_counter::retain_sample(true, &mut self.gpu_frame_times_ms, milliseconds);
        }
        if let Some(gpu) = &mut self.gpu {
            gpu.forced_swapchain_recreation = self.forced_recreation_done;
            let uploads = r.upload_stats();
            gpu.mesh = MeshReport {
                static_vertices: self.geometry.static_vertices().len(),
                dynamic_vertices: self.geometry.dynamic_vertices().len(),
                static_geometry_builds: self.geometry.static_builds,
                dynamic_geometry_builds: self.geometry.dynamic_builds,
                uploaded_vertex_bytes: uploads.bytes,
                static_uploads: uploads.static_uploads,
                dynamic_uploads: uploads.dynamic_uploads,
            };
        }
        if outcome.presented {
            self.frames += 1;
            self.captured |= capture.is_some();
            let now = Instant::now();
            self.fps_counter.presented(now);
            if let Some(previous) = self.previous_present.replace(now) {
                fps_counter::retain_sample(
                    self.args.frames.is_some()
                        || self.args.report.is_some()
                        || self.args.gpu_timing,
                    &mut self.frame_times_ms,
                    (now - previous).as_secs_f64() * 1000.,
                );
            }
        }
        self.resized = outcome.needs_recreate;
        Ok(())
    }

    fn update_title(&mut self, now: Instant, force: bool) {
        if !force && now.duration_since(self.last_title) < fps_counter::UPDATE_INTERVAL {
            return;
        }
        let Some(window) = &self.window else {
            return;
        };
        // Allocation/title work happens at 4Hz, not in the presentation counter.
        let mut title = String::with_capacity(256);
        if self.fps_counter.visible() {
            if let Some(rate) = self.fps_counter.sample() {
                let _ = write!(
                    title,
                    "FPS {:.0} | frame {:.2} ms | ",
                    rate.fps, rate.frame_ms
                );
            } else {
                title.push_str("FPS -- | frame -- ms | ");
            }
        }
        if self.args.player_smoke {
            title.push_str(SCRIPTED_TITLE);
            window.set_title(&title);
            self.last_title = now;
            return;
        }
        let _ = write!(
            title,
            "Native Survival | F3: FPS | WASD, Shift, Space, X crouch, Z prone | {} | X {:.1} Y {:.1} Z {:.1} | {} {}",
            if self.mouse_captured {
                "Esc: release mouse"
            } else {
                "Click: mouse look; Esc: quit"
            },
            self.player.position[0],
            self.player.position[1],
            self.player.position[2],
            self.player.stance().as_str(),
            if self.player.is_climbing() {
                "Climbing: W/S, turn away to release"
            } else if self.player.grounded {
                "Grounded"
            } else {
                "Airborne"
            }
        );
        if let Some(preview) = &self.preview
            && let Some(hint) = preview.gesture_hint()
        {
            if self.menu.faces_only() {
                if self.menu.has_face_ring() {
                    let _ = write!(title, " | Hold {:?} for faces", self.menu_binding());
                }
            } else {
                if !preview.gesture_ids().is_empty() {
                    let _ = write!(title, " | Hold {:?} for gestures", self.menu_binding());
                }
                title.push_str(hint);
            }
        }
        window.set_title(&title);
        self.last_title = now;
    }
}
const SCRIPTED_TITLE: &str = "Native Survival | Automated test | Esc to stop";

impl Args {
    fn scripted_stance(&self, tick: u64, move_ticks: u64) -> Option<PlayerStance> {
        // The menu driver injects a pointer only. A forced standing request
        // on every tick would cancel a successfully accepted crouching pose.
        (self.player_smoke && (self.gesture_menu_smoke.is_none() || self.stance_smoke.is_some()))
            .then(|| {
                self.stance_smoke
                    .map_or(PlayerStance::Stand, |probe| probe.desired(tick, move_ticks))
            })
    }

    fn accepts_key(&self, key: KeyCode) -> bool {
        !self.player_smoke || matches!(key, KeyCode::F3 | KeyCode::Escape)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_active(!self.args.player_smoke)
                .with_title(if self.args.player_smoke {
                    SCRIPTED_TITLE
                } else if self.args.player_view.is_some() {
                    "Native Survival | H view | Tap for shoulder, hold to lean | X crouch | Z prone | Click for mouse look"
                } else {
                    "Native Survival | Click: mouse look | WASD: move | Shift: sprint | Space: jump | Esc: quit"
                })
                .with_inner_size(winit::dpi::PhysicalSize::new(
                    self.args.width,
                    self.args.height,
                )),
        ) {
            Ok(w) => w,
            Err(e) => {
                self.fail(event_loop, e);
                return;
            }
        };
        if self.args.character_png.is_some()
            && let Err(error) = Preview::check_window(&window)
        {
            self.fail(event_loop, error);
            return;
        }
        match Renderer::new(
            &window,
            self.args.validation,
            self.args.capture.is_some() || self.args.character_png.is_some(),
            self.args.uncapped,
            self.imported_scene.as_ref(),
            self.args.gpu_timing,
        ) {
            Ok(mut r) => {
                if let Some(mut models) = self.dashboard.take_models() {
                    models.light =
                        match self.args.character_light.map(|l| l.for_yaw(0.)).transpose() {
                            Ok(light) => light,
                            Err(err) => {
                                self.fail(event_loop, err);
                                return;
                            }
                        };
                    if let Err(err) = r.install_ground(models) {
                        self.fail(event_loop, err);
                        return;
                    }
                }
                if let Some(preview) = &mut self.preview
                    && let Err(error) = preview.install(&mut r)
                {
                    self.fail(event_loop, error);
                    return;
                }
                if let Some(preview) = &self.preview
                    && let Err(error) = self.menu.prepare(
                        &mut r,
                        preview.gesture_ids(),
                        self.args.player_view.is_some() && !self.ladders.is_empty(),
                    )
                {
                    self.fail(event_loop, error);
                    return;
                }
                self.dashboard
                    .resize(r.dimensions(), self.args.ui_scale.unwrap_or(1.));
                self.gpu = Some(GpuInfo::from_renderer(&r, &window));
                self.renderer = Some(r);
                self.window = Some(window);
                self.last_frame = Instant::now();
                self.fps_counter.reset_measurement();
                self.update_title(Instant::now(), true);
            }
            Err(e) => self.fail(event_loop, e),
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if !self.life.alive() {
            match &event {
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed && !event.repeat {
                        match event.physical_key {
                            PhysicalKey::Code(KeyCode::Escape) => event_loop.exit(),
                            PhysicalKey::Code(KeyCode::Enter) if !self.args.player_smoke => {
                                self.respawn_local()
                            }
                            _ => {}
                        }
                    }
                    return;
                }
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => return,
                _ => {}
            }
        }
        if self.dashboard_input(&event) {
            return;
        }
        match self.menu_input(&event) {
            Ok(true) => return,
            Err(e) => {
                self.fail(event_loop, e);
                return;
            }
            Ok(false) => {}
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => self.resized = true,
            WindowEvent::Focused(true) => self.interaction.set_focused(true),
            WindowEvent::Focused(false) => {
                if !self.args.player_smoke
                    && let Some(preview) = &mut self.preview
                {
                    preview.clear_pose_action();
                }
                self.keys.clear();
                self.interaction.set_focused(false);
                self.jump_pending = false;
                self.stance_controls.cancel_keys();
                self.fps_counter.release_toggle_key();
                self.capture_mouse(false);
            }
            WindowEvent::MouseInput {
                state,
                button: button @ (MouseButton::Left | MouseButton::Right),
                ..
            } if !self.args.player_smoke => {
                let pressed = state == ElementState::Pressed;
                if !self.mouse_captured && pressed {
                    if button == MouseButton::Left {
                        self.capture_mouse(true);
                    }
                } else if !pressed || !self.player.is_climbing() {
                    self.use_button(button, pressed);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if !self.args.accepts_key(key) {
                        return;
                    }
                    let pressed = event.state == ElementState::Pressed;
                    if pressed
                        && (is_synthetic || event.repeat)
                        && self.args.lean_keys.side(key).is_some()
                    {
                        return;
                    }
                    if key == KeyCode::F3 {
                        if self
                            .fps_counter
                            .toggle_key(pressed, event.repeat, is_synthetic)
                        {
                            self.update_title(Instant::now(), true);
                        }
                        return;
                    }
                    if !is_synthetic && !event.repeat && pressed != self.keys.contains(&key) {
                        if key == self.args.interact_key.key() {
                            self.interaction.key_event(pressed);
                        }
                        let fixed_pose = self
                            .preview
                            .as_ref()
                            .and_then(Preview::held)
                            .is_some_and(|h| h.constrained());
                        if pressed && let Some(preview) = &mut self.preview {
                            if let Some(side) = self.args.lean_keys.side(key) {
                                preview.select_shoulder(side);
                            }
                            if let Err(error) = preview.press(key, self.player_ticks) {
                                self.fail(event_loop, error);
                                return;
                            }
                        }
                        let stance_key = match key {
                            KeyCode::KeyX => Some(StanceKey::Crouch),
                            KeyCode::KeyZ => Some(StanceKey::Prone),
                            KeyCode::KeyO => Some(StanceKey::Combined),
                            _ => None,
                        };
                        if pressed && fixed_pose && matches!(key, KeyCode::KeyX | KeyCode::KeyZ) {
                            self.stance_controls.adopt(if key == KeyCode::KeyX {
                                PlayerStance::Crouch
                            } else {
                                PlayerStance::Prone
                            });
                        } else if let Some(key) = stance_key {
                            self.stance_controls.key_event(
                                key,
                                pressed,
                                self.input_started.elapsed(),
                            );
                        }
                    }
                    if event.state == ElementState::Pressed {
                        if key == KeyCode::Escape && !event.repeat && !is_synthetic {
                            if self.mouse_captured {
                                self.capture_mouse(false);
                            } else {
                                event_loop.exit();
                            }
                            return;
                        }
                        if key == KeyCode::Space
                            && !event.repeat
                            && !is_synthetic
                            && !self.keys.contains(&key)
                        {
                            self.jump_pending = true;
                        }
                        self.keys.insert(key);
                    } else {
                        self.keys.remove(&key);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.frame() {
                    self.fail(event_loop, e);
                }
                if self.args.frames.is_some_and(|limit| self.frames >= limit) {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }
    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if !self.args.player_smoke
            && self.mouse_captured
            && !self.menu.is_open()
            && !self.dashboard.open()
            && let DeviceEvent::MouseMotion { delta } = event
        {
            self.yaw += delta.0 as f32 * 0.002 * self.vision.controls.yaw;
            self.pitch = (self.pitch - delta.1 as f32 * 0.002 * self.vision.controls.pitch)
                .clamp(-1.569, 1.569);
        }
    }
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.capture_mouse(false);
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            let size = window.inner_size();
            if size.width != 0 && size.height != 0 && window.is_minimized() != Some(true) {
                event_loop.set_control_flow(ControlFlow::Poll);
                window.request_redraw();
            } else if self.args.character_png.is_some() {
                self.fail(event_loop, "World preview needs a visible, nonempty window");
            } else {
                self.fps_counter.reset_measurement();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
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
        World::from_json(&std::fs::read_to_string(path)?)?
    } else {
        World::demo(42, 64)
    };
    let simulator = Simulator::new(args.workers as usize)?;
    if args.headless {
        let mut world = world;
        for _ in 0..args.ticks {
            simulator.step(&mut world);
        }
        return finish(&args, &world, &simulator, RunOutcome::default());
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
        if world.obstacles.iter().any(|b| capsule.overlaps_aabb(b)) {
            return Err("Imported spawn intersects an original box collider".into());
        }
    }
    let yaw = imported_scene
        .as_ref()
        .map_or(0., |s| s.yaw_degrees.to_radians());
    let geometry = imported_scene
        .as_ref()
        .map(SceneGeometry::from_cache)
        .transpose()?
        .unwrap_or_default();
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
            audio::Playback::load(
                path,
                42,
                args.item_audio
                    .as_deref()
                    .zip(args.item_audio_sha256.as_deref()),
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
        vision: vision::VisionInput::new(args.loot_seed.or_else(|| args.player_smoke.then_some(0))),
        args,
        world,
        simulator,
        renderer: None,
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
        last_frame: Instant::now(),
        accumulator: Duration::ZERO,
        frames: 0,
        gpu: None,
        error: None,
        resized: false,
        captured: false,
        previous_present: None,
        frame_times_ms: vec![],
        gpu_frame_times_ms: vec![],
        geometry,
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
    app.renderer.take();
    let character_world = preview
        .zip(stats)
        .map(|(world, stats)| world.publish(stats))
        .transpose()?;
    let player_report = app.player_report();
    finish(
        &app.args,
        &app.world,
        &app.simulator,
        RunOutcome {
            frames: app.frames,
            gpu: app.gpu,
            frame_times_ms: &app.frame_times_ms,
            gpu_frame_times_ms: &app.gpu_frame_times_ms,
            player: Some(player_report),
            scene: app.imported_scene.as_ref(),
            character_world,
        },
    )
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("native-client: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
