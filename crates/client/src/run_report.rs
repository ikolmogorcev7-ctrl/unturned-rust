//! Bounded performance summaries and publication of a finished run.
//! No drawing or gameplay changes take place here.
use super::{
    Args,
    player_report::PlayerReport,
    profiling::{self, CpuProfile, Summary},
    renderer::{self, Renderer},
    scene,
};
use native_assets::cache::SceneCache;
use native_engine::{Simulator, World};
use native_metrics::process;
use std::{error::Error, path::PathBuf};
use winit::window::Window;

#[derive(serde::Serialize)]
struct Report {
    mode: &'static str,
    ticks: u64,
    workers: usize,
    bodies: usize,
    checksum: u64,
    presented_frames: u64,
    scene_load_ms: f64,
    input_overflows: u64,
    gpu: Option<String>,
    gpu_versions: Option<renderer::DeviceVersions>,
    process_memory: Option<process::ProcessMemory>,
    gpu_allocations: Option<renderer::allocations::Snapshot>,
    gpu_after_shutdown: Option<renderer::allocations::Snapshot>,
    validation_enabled: bool,
    validation_errors: usize,
    validation_warnings: usize,
    cleanup_device_losses: usize,
    capture: Option<PathBuf>,
    present_mode: Option<String>,
    average_fps: Option<f64>,
    p99_frame_ms: Option<f64>,
    presentation: Summary,
    gpu_render: Summary,
    cpu: profiling::CpuReport,
    measured_frames: u64,
    average_gpu_ms: Option<f64>,
    p99_gpu_ms: Option<f64>,
    gpu_measured_frames: u64,
    gpu_timing_requested: bool,
    gpu_timing_active: bool,
    gpu_timestamp_scope: Option<&'static str>,
    width: u32,
    height: u32,
    player: Option<PlayerReport>,
    mesh: MeshReport,
    texture_upload: Option<renderer::TextureStats>,
    #[serde(flatten)]
    culling: CullReport,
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
    last_static_draw: renderer::culling::DrawStats,
    visibility_scratch_bytes: usize,
    scene_maps: u64,
    overlapped_submissions: u64,
    post_frames: [u64; 4],
    post_overlaps: [u64; 4],
    captured_slot: Option<usize>,
    skipped_maps: u64,
    textures: renderer::TransferStats,
    static_vertices: usize,
    dynamic_vertices: usize,
    body_instances: usize,
    instance_bytes: usize,
    static_geometry_builds: u64,
    dynamic_geometry_builds: u64,
    uploaded_vertex_bytes: u64,
    static_uploads: u64,
    dynamic_uploads: u64,
}

#[derive(serde::Serialize)]
struct CullReport {
    // Keep the existing field name for readers of earlier scene reports.
    cull_mode: Option<&'static str>,
    ground_cull: Option<&'static str>,
}

impl From<renderer::PipelineCulling> for CullReport {
    fn from(value: renderer::PipelineCulling) -> Self {
        fn label(flags: ash::vk::CullModeFlags) -> &'static str {
            use ash::vk::CullModeFlags as Cull;
            match flags {
                Cull::NONE => "NONE",
                Cull::FRONT => "FRONT",
                Cull::BACK => "BACK",
                Cull::FRONT_AND_BACK => "FRONT_AND_BACK",
                _ => "UNKNOWN",
            }
        }
        Self {
            cull_mode: value.scene.map(label),
            ground_cull: value.ground.map(label),
        }
    }
}

pub(super) struct GpuInfo {
    culling: renderer::PipelineCulling,
    ledger: renderer::allocations::Ledger,
    pub(super) before_shutdown: Option<renderer::allocations::Snapshot>,
    name: String,
    versions: renderer::DeviceVersions,
    timing_active: bool,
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
    pub(super) fn record_frame(
        &mut self,
        r: &Renderer,
        geometry: &scene::SceneGeometry,
        forced: bool,
    ) {
        self.forced_swapchain_recreation = forced;
        self.culling = r.pipeline_culling();
        let uploads = r.upload_stats();
        let (last_static_draw, visibility_scratch_bytes) = r.visibility_stats();
        self.mesh = MeshReport {
            last_static_draw,
            visibility_scratch_bytes,
            scene_maps: uploads.scene_maps,
            overlapped_submissions: uploads.overlapped_submissions,
            post_frames: uploads.post_frames,
            post_overlaps: uploads.post_overlaps,
            captured_slot: uploads.captured_slot,
            skipped_maps: uploads.skipped_maps,
            textures: uploads.textures,
            static_vertices: geometry.static_vertices().len(),
            dynamic_vertices: geometry.body_instances().len() * scene::BODY_VERTICES,
            body_instances: geometry.body_instances().len(),
            instance_bytes: size_of_val(geometry.body_instances()),
            static_geometry_builds: geometry.static_builds,
            dynamic_geometry_builds: geometry.dynamic_builds,
            uploaded_vertex_bytes: uploads.bytes,
            static_uploads: uploads.static_uploads,
            dynamic_uploads: uploads.dynamic_uploads,
        };
    }
    pub(super) fn from_renderer(renderer: &Renderer, window: &Window) -> Self {
        let [width, height] = renderer.dimensions();
        Self {
            culling: renderer.pipeline_culling(),
            ledger: renderer.allocation_ledger(),
            before_shutdown: None,
            name: renderer.device_name().to_owned(),
            versions: renderer.device_versions(),
            timing_active: renderer.gpu_timing_active(),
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
pub(super) struct RunOutcome<'a> {
    pub(super) frames: u64,
    pub(super) scene_load_ms: f64,
    pub(super) input_overflows: u64,
    pub(super) gpu: Option<GpuInfo>,
    pub(super) frame_times_ms: profiling::Samples,
    pub(super) gpu_frame_times_ms: profiling::Samples,
    pub(super) cpu: CpuProfile,
    pub(super) player: Option<PlayerReport>,
    pub(super) scene: Option<&'a SceneCache>,
    pub(super) scene_save: Option<crate::scene_slot::Pending>,
    pub(super) character_world: Option<serde_json::Value>,
}

pub(super) fn finish(
    args: &Args,
    world: World,
    avatar: native_host::save::LocalPlayer,
    plan: native_host::outputs::Plan,
    simulator: &Simulator,
    outcome: RunOutcome<'_>,
) -> Result<(), Box<dyn Error>> {
    let RunOutcome {
        frames,
        scene_load_ms,
        input_overflows,
        gpu,
        frame_times_ms,
        gpu_frame_times_ms,
        cpu,
        player,
        scene,
        scene_save,
        character_world,
    } = outcome;
    let presentation = frame_times_ms.finish();
    let gpu_render = gpu_frame_times_ms.finish();
    let measured = presentation.count;
    let gpu_frames = gpu_render.count;
    let mean = presentation.mean_ms;
    let p99_frame_ms = presentation.p99_ms;
    let average_gpu_ms = gpu_render.mean_ms;
    let p99_gpu_ms = gpu_render.p99_ms;
    let report = Report {
        mode: if args.headless { "headless" } else { "vulkan" },
        ticks: world.tick,
        workers: simulator.workers(),
        bodies: world.bodies.len(),
        checksum: world.checksum(),
        presented_frames: frames,
        scene_load_ms,
        input_overflows,
        gpu: gpu.as_ref().map(|info| info.name.clone()),
        gpu_versions: gpu.as_ref().map(|info| info.versions),
        process_memory: process::read(),
        gpu_allocations: gpu.as_ref().and_then(|i| i.before_shutdown),
        gpu_after_shutdown: gpu.as_ref().map(|i| i.ledger.snapshot()),
        validation_enabled: args.validation && !args.headless,
        validation_errors: Renderer::validation_errors(),
        validation_warnings: Renderer::validation_warnings(),
        cleanup_device_losses: Renderer::character_cleanup_losses(),
        capture: args.capture.clone().or_else(|| args.character_png.clone()),
        character_world,
        present_mode: gpu.as_ref().map(|info| info.present_mode.clone()),
        average_fps: mean.filter(|value| *value > 0.).map(|value| 1000. / value),
        p99_frame_ms,
        presentation,
        gpu_render,
        cpu: cpu.finish(),
        measured_frames: measured,
        average_gpu_ms,
        p99_gpu_ms,
        gpu_measured_frames: gpu_frames,
        gpu_timing_requested: args.gpu_timing,
        gpu_timing_active: gpu.as_ref().is_some_and(|info| info.timing_active),
        gpu_timestamp_scope: (gpu_frames > 0)
            .then_some("render_commands_excluding_acquire_present_and_capture"),
        width: gpu.as_ref().map_or(0, |info| info.width),
        height: gpu.as_ref().map_or(0, |info| info.height),
        player,
        mesh: gpu
            .as_ref()
            .map_or_else(MeshReport::default, |info| info.mesh),
        texture_upload: gpu.as_ref().map(|info| info.texture_upload),
        culling: gpu.as_ref().map(|g| g.culling).unwrap_or_default().into(),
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
    if let Some(path) = &args.report {
        native_host::outputs::report(path, &json)?;
    }
    if report.validation_errors != 0
        || report.cleanup_device_losses != 0
        || report.gpu_after_shutdown.is_some_and(|s| !s.released())
        || (report.validation_enabled && report.validation_warnings != 0)
    {
        return Err(format!(
            "Vulkan teardown: errors={}, warnings={}, device losses={}, remaining={:?}",
            report.validation_errors,
            report.validation_warnings,
            report.cleanup_device_losses,
            report.gpu_after_shutdown.map(|s| s.total)
        )
        .into());
    }
    if let Some(path) = &args.save {
        let mut writer = native_host::save::Writer::from_plan(plan);
        if args.scene.is_some() {
            let pending = scene_save.ok_or("Missing completed scene save")?;
            drop((world, avatar));
            pending.submit(&mut writer, path.clone())?;
        } else {
            writer.submit_local(path.clone(), world, avatar)?;
        }
        writer.finish()?;
    }
    println!("{json}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ash::vk::CullModeFlags as Cull;
    use serde_json::json;

    #[test]
    fn report_distinguishes_absent_pipelines_from_disabled_culling() {
        let fields = |scene, ground| {
            serde_json::to_value(CullReport::from(renderer::PipelineCulling {
                scene,
                ground,
            }))
            .unwrap()
        };
        assert_eq!(
            fields(None, None),
            json!({"cull_mode":null, "ground_cull":null})
        );
        assert_eq!(
            fields(Some(Cull::BACK), None),
            json!({"cull_mode":"BACK", "ground_cull":null})
        );
        assert_eq!(
            fields(Some(Cull::BACK), Some(Cull::NONE)),
            json!({"cull_mode":"BACK", "ground_cull":"NONE"})
        );
        // A mapping hardwired to today's scene/ground choices must fail.
        assert_eq!(
            fields(Some(Cull::FRONT), Some(Cull::FRONT_AND_BACK)),
            json!({"cull_mode":"FRONT", "ground_cull":"FRONT_AND_BACK"})
        );
        assert_eq!(
            fields(Some(Cull::NONE), Some(Cull::BACK)),
            json!({"cull_mode":"NONE", "ground_cull":"BACK"})
        );
    }
}
