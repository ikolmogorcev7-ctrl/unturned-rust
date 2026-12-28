//! Command-line options and deterministic test inputs.
use super::*;

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust/Vulkan survival development prototype (U3 SDK based)",
    group = clap::ArgGroup::new("window_options")
        .multiple(true)
        .args([
            "scene", "frames", "validation", "gpu_timing", "frames_in_flight", "uncapped",
            "capture", "gpu_memory_mib", "width", "height", "outline_quality",
            "interact_key", "lean_keys", "recreate_at_frame", "capture_at_frame",
            "player_smoke", "realtime_player_smoke", "smoke_move_ticks", "stance_smoke",
        ])
        .conflicts_with_all(["headless", "ticks", "audio_bank_test", "audio_self_test"]),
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
        .conflicts_with_all(["headless", "ticks", "audio_bank_test", "audio_self_test",
            "capture", "capture_at_frame", "report"]),
    group = clap::ArgGroup::new("character_input")
        .args(["character_cpu_cache", "character_capture_cache"])
        .requires("character_frame_nodes")
        .conflicts_with_all([
        "audio_bank", "collision_surfaces", "effective_surfaces", "terrain_surfaces",
        "audio_bank_test", "audio_test_surface", "audio_surface", "audio_self_test",
        "scene", "headless", "ticks", "workers", "frames", "player_smoke",
        "realtime_player_smoke", "smoke_move_ticks", "stance_smoke", "recreate_at_frame",
        "gpu_timing", "frames_in_flight", "capture", "capture_at_frame", "uncapped",
        "width", "height", "report", "load", "save"
    ])
)]
pub(super) struct Args {
    /// Validate a position-only character cache and deform its meshes on the CPU.
    #[arg(long, value_name = "PATH", conflicts_with = "validation")]
    pub(super) character_cpu_cache: Option<PathBuf>,
    /// Check a UVPAIR01 stream on the CPU, or use it with a pinned world surface.
    #[arg(long, value_name = "PATH", requires_all = ["character_source", "character_expected_generation"], conflicts_with = "character_capture_cache")]
    pub(super) character_uv: Option<PathBuf>,
    /// Opaque SURFRG01 images to draw with the selected mesh in the world preview.
    #[arg(long, value_name = "PATH", requires_all = ["character_world_cache", "character_uv", "character_colour_sha256", "character_image_sha256"])]
    pub(super) character_colour: Option<PathBuf>,
    /// Trusted digest of the complete SURFRG01 file.
    #[arg(long, value_name = "HEX64", requires = "character_colour", value_parser = character_cpu::parse_generation)]
    pub(super) character_colour_sha256: Option<[u8; 32]>,
    /// Trusted digest of the selected image, including its little-endian dimensions.
    #[arg(long, value_name = "HEX64", requires = "character_colour", value_parser = character_cpu::parse_generation)]
    pub(super) character_image_sha256: Option<[u8; 32]>,
    /// Draw a single CPU-deformed mesh from a pinned cache, without a world.
    #[arg(long, value_name = "PATH")]
    pub(super) character_capture_cache: Option<PathBuf>,
    /// Draw a root-relative mesh at the player and capture the final world frame.
    #[arg(long, value_name = "PATH", requires = "character_world_root")]
    pub(super) character_world_cache: Option<PathBuf>,
    /// Read a pinned selection of mesh, surface and optional clips beside a preview JSON file.
    #[arg(long, value_name = "PATH", requires = "character_preview_sha256")]
    pub(super) character_preview: Option<PathBuf>,
    /// Keep a pinned preview open for interactive input, without GPU readback or a PNG.
    #[arg(
        long,
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    pub(super) character_live: bool,
    /// Align two authored contacts (cycle start and midpoint) with step sound requests.
    #[arg(
        long,
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    pub(super) character_step_sync: bool,
    /// Optional world direction toward the light and ambient intensity of a textured preview.
    #[arg(
        long,
        value_name = "X,Y,Z,AMBIENT",
        requires = "character_preview",
        conflicts_with = "character_source"
    )]
    pub(super) character_light: Option<character_capture::SurfaceLight>,
    /// Trusted digest of the complete preview JSON file.
    #[arg(long, value_name = "HEX64", requires = "character_preview", value_parser = character_cpu::parse_generation)]
    pub(super) character_preview_sha256: Option<[u8; 32]>,
    /// Explicit unparented node whose local origin marks the feet.
    #[arg(long, requires = "character_world_cache", value_parser = clap::value_parser!(u16).range(0..=255))]
    pub(super) character_world_root: Option<u16>,
    /// Swing one or two distinct non-root nodes in local space. Separate tracks with / (60 Hz ticks).
    #[arg(
        long,
        requires = "character_world_cache",
        value_name = "NODE,AXIS,DEGREES,PEAK_TICKS[/TRACK]"
    )]
    pub(super) character_pose_swing: Option<character_cpu::SwingSpec>,
    /// Native joint curves in a bounded JSON file for the selected world cache.
    #[arg(
        long,
        value_name = "PATH",
        requires = "character_world_cache",
        conflicts_with = "character_pose_swing"
    )]
    pub(super) character_pose_clip: Option<PathBuf>,
    /// Optional paired walk loop for the idle clip in the world preview.
    #[arg(long, value_name = "PATH", requires = "character_pose_clip")]
    pub(super) character_walk_clip: Option<PathBuf>,
    /// Fixed world-space observer, independent of the player's normal eye.
    #[arg(
        long,
        requires = "character_world",
        allow_hyphen_values = true,
        value_name = "X,Y,Z,TX,TY,TZ"
    )]
    pub(super) character_observer: Option<Observer>,
    /// Follow the player. Tap Q/E to choose a shoulder, hold to lean. H toggles perspective.
    #[arg(long, value_enum, requires = "character_preview")]
    pub(super) player_view: Option<camera::third::Start>,
    /// Exercise both shoulders and first person during scripted capture.
    #[arg(long, hide = true, requires_all = ["player_view", "player_smoke"])]
    pub(super) view_smoke: bool,
    /// Physical interaction key for the target under the cursor.
    #[arg(long, value_enum, default_value = "f")]
    pub(super) interact_key: interaction::Binding,
    /// Resolution and filter for the interaction silhouette.
    #[arg(long, value_enum, default_value = "low")]
    pub(super) outline_quality: highlight::Quality,
    /// Physical left and right lean / shoulder keys.
    #[arg(long, default_value = "Q,E")]
    pub(super) lean_keys: camera::lean::Bindings,
    #[arg(long, hide=true, requires_all=["player_view","player_smoke"], conflicts_with="view_smoke")]
    pub(super) lean_smoke: Option<camera::lean::Side>,
    #[arg(long, hide = true, requires = "lean_smoke")]
    pub(super) lean_release_at: Option<u64>,
    /// Fixed elevation for comparing player views in a scripted run.
    #[arg(long, hide = true, requires_all = ["player_view", "player_smoke"], allow_negative_numbers = true, value_parser = clap::value_parser!(i16).range(-90..=90))]
    pub(super) look_smoke_degrees: Option<i16>,
    /// Play a configured gesture by ID, or use "replace" for the two-clip probe.
    #[arg(long, hide = true, requires_all = ["character_preview", "player_smoke"])]
    pub(super) gesture_smoke: Option<String>,
    /// Copy an imported slot under an additive inventory profile. No game tick runs.
    #[arg(long, value_name="OLD_INVENTORY",requires_all=[
        "scene","inventory_profile","load","save","character_preview","character_live"
    ],conflicts_with_all=["character_png","frames","player_smoke","capture","report","audio_bank","item_audio"])]
    pub(super) migrate_from_inventory: Option<PathBuf>,
    /// Optional local inventory and command profile, bound to the menu theme.
    #[arg(long, requires_all=["inventory_profile_sha256","gesture_theme","player_view"])]
    pub(super) inventory_profile: Option<PathBuf>,
    #[arg(long, requires = "inventory_profile")]
    pub(super) inventory_profile_sha256: Option<String>,
    /// Replay item condition rolls. An explicit seed requires a profile with ground
    /// items and must match the seed in the rules if set. The rules take precedence
    /// over the automatic --player-smoke seed of 0.
    #[arg(long, requires = "inventory_profile")]
    pub(super) loot_seed: Option<u64>,
    /// Bind an animation action outside the gesture menu, e.g. --action-key F5=inspect.
    #[arg(long, requires = "character_preview")]
    pub(super) action_key: Vec<String>,
    /// Trigger a non-menu action at the start of a deterministic capture.
    #[arg(long, hide=true, requires_all=["character_preview", "player_smoke"],
          conflicts_with_all=["gesture_smoke", "gesture_menu_smoke"])]
    pub(super) action_smoke: Option<String>,
    /// Hold to show installed gestures. Left click selects, release cancels. Default C.
    #[arg(long, value_enum, ignore_case = true, requires = "character_preview")]
    pub(super) gesture_menu_key: Option<gesture_menu::Binding>,
    /// Local menu profile with face mapping and skin parameters.
    #[arg(long, requires_all=["character_preview","gesture_theme_sha256"])]
    pub(super) gesture_theme: Option<PathBuf>,
    #[arg(long, requires = "gesture_theme")]
    pub(super) gesture_theme_sha256: Option<String>,
    /// Physical UI scale, from 0.5 to 2.0. Default 1.0.
    #[arg(long, requires="character_preview",value_parser=gesture_menu::parse_scale)]
    pub(super) ui_scale: Option<f32>,
    #[arg(long, hide=true, value_enum,requires_all=["character_preview","player_smoke"],conflicts_with="gesture_smoke")]
    pub(super) gesture_menu_smoke: Option<gesture_menu::Probe>,
    /// Zero-based index in this cache, independent of any runtime LOD policy.
    #[arg(long, requires = "explicit_mesh")]
    pub(super) character_skin_ordinal: Option<usize>,
    /// New PNG filename relative to UNTURNED_AGENT_OUTPUTS.
    #[arg(
        long,
        value_name = "NAME.png",
        requires = "character_draw",
        conflicts_with = "audio_bank"
    )]
    pub(super) character_png: Option<PathBuf>,
    /// Explicit diagnostic frame node for each mesh, in cache order.
    #[arg(long, value_name = "N[,N]", requires = "character_input")]
    pub(super) character_frame_nodes: Option<character_cpu::FrameNodes>,
    /// Require the cache's canonical SHA-256 generation (64 lowercase hex digits).
    #[arg(long, value_name = "HEX64", requires = "character_source", value_parser = character_cpu::parse_generation)]
    pub(super) character_expected_generation: Option<[u8; 32]>,
    /// Load a separately imported native movement PCM bank.
    #[arg(long, requires = "scene", conflicts_with_all = ["audio_self_test", "audio_bank_test", "headless"])]
    pub(super) audio_bank: Option<PathBuf>,
    /// Optional checked interactions.json next to interactions.pcm.
    #[arg(long, requires_all=["audio_bank","inventory_profile","item_audio_sha256"])]
    pub(super) item_audio: Option<PathBuf>,
    #[arg(long, requires = "item_audio")]
    pub(super) item_audio_sha256: Option<String>,
    /// Resident sound samples. The worker reserves separate space for one incoming clip.
    #[arg(long, requires="item_audio", value_parser=clap::value_parser!(u32).range(1..=64))]
    pub(super) item_audio_memory_mib: Option<u32>,
    /// Exact scene-bound authored collision companion for automatic sound routing.
    #[arg(long, requires_all = ["audio_bank", "effective_surfaces", "terrain_surfaces"], conflicts_with = "audio_surface")]
    pub(super) collision_surfaces: Option<PathBuf>,
    /// Checked effective query policy for the settled native scene.
    #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "terrain_surfaces"], conflicts_with = "audio_surface")]
    pub(super) effective_surfaces: Option<PathBuf>,
    /// Cooked physical terrain materials from the same scene snapshot.
    #[arg(long, requires_all = ["audio_bank", "collision_surfaces", "effective_surfaces"], conflicts_with = "audio_surface")]
    pub(super) terrain_surfaces: Option<PathBuf>,
    /// Verify original bank clips through native output, then exit before Vulkan.
    #[arg(long, conflicts_with_all = ["headless", "ticks", "load", "save", "audio_self_test"])]
    pub(super) audio_bank_test: Option<PathBuf>,
    #[arg(long, requires = "audio_bank_test")]
    pub(super) audio_test_surface: Option<String>,
    /// Explicit diagnostic override until imported contact surfaces are available.
    #[arg(long, hide = true, requires = "audio_bank")]
    pub(super) audio_surface: Option<String>,
    /// Play quiet synthetic diagnostic tones, verify native callbacks, then exit (no Vulkan).
    #[arg(long, conflicts_with_all = ["headless", "ticks", "load", "save"])]
    pub(super) audio_self_test: bool,
    /// Load a separately imported native scene cache; original Steam files are never opened here.
    #[arg(long, conflicts_with = "headless")]
    pub(super) scene: Option<PathBuf>,
    /// Run deterministic CPU simulation without opening a window or loading Vulkan.
    #[arg(long)]
    pub(super) headless: bool,
    /// Number of simulation ticks to run in --headless mode.
    #[arg(long, requires = "headless", default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..))]
    pub(super) ticks: u64,
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u16).range(1..=64))]
    pub(super) workers: u16,
    /// Exit automatically after this many presented frames (GPU smoke check).
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub(super) frames: Option<u64>,
    /// Script walking, sprinting and a jump. Ignore live movement and camera input.
    #[arg(long, requires = "frames")]
    pub(super) player_smoke: bool,
    /// Select one hotbar digit on the first scripted tick, with normal draw timing.
    #[arg(long, hide = true, requires_all = ["player_smoke", "inventory_profile"],
          conflicts_with = "catalog_smoke", value_parser = clap::value_parser!(u8).range(0..=9))]
    pub(super) smoke_hotkey: Option<u8>,
    /// Synthetic display rack for load testing the paged inventory.
    #[arg(long,hide=true,requires_all=["player_smoke","inventory_profile","player_view"])]
    pub(super) catalog_smoke: bool,
    /// Exercise the postprocessing path without modifying simulation state.
    #[arg(long, hide = true, requires = "catalog_smoke")]
    pub(super) effects_smoke: bool,
    /// Exercise equipped items on the windowed, one-tick-per-frame path.
    #[arg(
        long,
        hide = true,
        requires = "catalog_smoke",
        conflicts_with = "realtime_player_smoke"
    )]
    pub(super) switch_smoke: bool,
    /// Internal probe: scripted input with the real fixed-step clock and interpolated presentation.
    #[arg(long, hide = true, requires = "player_smoke")]
    pub(super) realtime_player_smoke: bool,
    /// Internal traversal probe; default scripted forward motion lasts 90 ticks.
    #[arg(long, hide = true, requires = "player_smoke", value_parser = clap::value_parser!(u64).range(1..))]
    pub(super) smoke_move_ticks: Option<u64>,
    /// Script normal walking instead of holding sprint in a character preview.
    #[arg(long, hide = true, requires_all = ["player_smoke", "character_preview"])]
    pub(super) smoke_walk: bool,
    /// Walk back and forth along the view axis with no jump.
    #[arg(long, hide = true, requires_all = ["smoke_walk", "smoke_move_ticks", "scene"],
        conflicts_with_all = ["stance_smoke", "realtime_player_smoke", "catalog_smoke", "switch_smoke"])]
    pub(super) smoke_shuttle_ticks: Option<std::num::NonZeroU64>,
    /// Internal probe: lower at tick 30, attempt standing at 120..150 and after traversal.
    #[arg(long, hide = true, requires = "player_smoke")]
    pub(super) stance_smoke: Option<StanceProbe>,
    /// Rebuild after this many successful presentations, before the next frame.
    #[arg(long, hide = true, requires = "frames", value_parser = clap::value_parser!(u64).range(1..))]
    pub(super) recreate_at_frame: Option<u64>,
    /// Internal probe for readback from a particular presented frame (zero based).
    #[arg(long, hide = true, requires_all = ["capture","frames"])]
    pub(super) capture_at_frame: Option<u64>,
    /// Require Khronos Vulkan validation layer and fail on validation errors.
    #[arg(long)]
    pub(super) validation: bool,
    /// Allow two independent scene submissions. Single-owner draws drain both.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u8).range(1..=2))]
    pub(super) frames_in_flight: u8,
    /// Optional cap on all live explicit Vulkan allocations, including staging, in MiB.
    #[arg(long, conflicts_with_all = ["character_capture_cache","character_cpu_cache"], value_parser = clap::value_parser!(u32).range(1..))]
    pub(super) gpu_memory_mib: Option<u32>,
    /// Measure GPU render commands with timestamp queries. Profiling gates
    /// acquisition at the top of the pipeline to exclude image-wait time.
    #[arg(long)]
    pub(super) gpu_timing: bool,
    /// Save the first presented Vulkan frame as a PNG image.
    #[arg(long, value_name = "PATH.png")]
    pub(super) capture: Option<PathBuf>,
    /// Prefer immediate presentation, then mailbox, for uncapped GPU measurements.
    #[arg(long)]
    pub(super) uncapped: bool,
    /// Requested framebuffer width in physical pixels.
    #[arg(long, default_value_t = 1280, default_value_if("character_world_cache", clap::builder::ArgPredicate::IsPresent, "512"),
        default_value_if("character_preview", clap::builder::ArgPredicate::IsPresent, "512"), value_parser = clap::value_parser!(u32).range(64..=8192))]
    pub(super) width: u32,
    /// Requested framebuffer height in physical pixels.
    #[arg(long, default_value_t = 720, default_value_if("character_world_cache", clap::builder::ArgPredicate::IsPresent, "384"),
        default_value_if("character_preview", clap::builder::ArgPredicate::IsPresent, "384"), value_parser = clap::value_parser!(u32).range(64..=8192))]
    pub(super) height: u32,
    /// Write a machine-readable run report to this file.
    #[arg(long)]
    pub(super) report: Option<PathBuf>,
    /// Load this prototype’s world or resume a saved scene with its matching inventory profile.
    #[arg(long)]
    pub(super) load: Option<PathBuf>,
    /// Save the last completed tick on successful exit. Only a loaded slot may be replaced.
    #[arg(long)]
    pub(super) save: Option<PathBuf>,
}

impl Args {
    pub(super) fn check_frame_bounds(&self) -> Result<(), clap::Error> {
        use clap::CommandFactory;

        if (self.load.is_some() || self.save.is_some())
            && (self.scene.is_some()
                || self.character_world_cache.is_some()
                || self.character_preview.is_some())
            && (self.scene.is_none() || self.inventory_profile.is_none())
        {
            return Err(Self::command().error(
                clap::error::ErrorKind::ArgumentConflict,
                "imported saves require --scene and --inventory-profile with independent gameplay rules",
            ));
        }
        // clap checks the prerequisites and lower bounds on the options themselves.
        if let Some(limit) = self.frames {
            for (name, index) in [
                ("--recreate-at-frame", self.recreate_at_frame),
                ("--capture-at-frame", self.capture_at_frame),
            ] {
                if let Some(index) = index
                    && index >= limit
                {
                    return Err(Self::command().error(
                        clap::error::ErrorKind::ValueValidation,
                        format!("{name} {index} must be less than --frames {limit}"),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn scripted_stance(&self, tick: u64, move_ticks: u64) -> Option<PlayerStance> {
        // The menu driver injects a pointer only. A forced standing request
        // on every tick would cancel a successfully accepted crouching pose.
        (self.player_smoke && (self.gesture_menu_smoke.is_none() || self.stance_smoke.is_some()))
            .then(|| {
                self.stance_smoke
                    .map_or(PlayerStance::Stand, |probe| probe.desired(tick, move_ticks))
            })
    }

    pub(super) fn accepts_key(&self, key: KeyCode) -> bool {
        !self.player_smoke || matches!(key, KeyCode::F3 | KeyCode::Escape)
    }
}
