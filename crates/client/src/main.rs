mod options;
mod presentation;
mod startup;
use options::Args;
use startup::run;
mod animation_set;
mod app_clock;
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
mod health_feedback;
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
mod interaction;
mod locomotion_probe;
mod look_pose;
mod platform_input;
mod player_report;
mod player_tick;
mod profiling;
use profiling::{CpuProfile, Samples};
mod pose_layer;
mod projection;
mod random;
mod run_report;
mod switch_probe;
use run_report::{GpuInfo, RunOutcome, finish};
mod renderer;
pub mod resources;
mod scene;
mod scene_slot;
mod stance_controls;
mod viewmodel;
use native_engine::simulation::vision;

use camera::{CameraHeight, CameraMotion, camera_overlaps_solids, eye_position};
use character_capture::world::{Observer, Preview};
use clap::Parser;
use fps_counter::FpsCounter;
use glam::Vec3;
use locomotion_probe::StanceProbe;
use native_assets::cache::SceneCache;
pub use native_client::{
    inspect_projection, item_billboards, item_emitters, item_particle_draw, item_particle_stream,
    item_particles,
};
use native_engine::collision::StaticTriangleScene;
use native_engine::ladder::LadderVolume;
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

struct App {
    args: Args,
    world: World,
    committed_scene: Option<scene_slot::Boundary>,
    simulator: Simulator,
    renderer: Option<Renderer>,
    preview: Option<Preview>,
    gestures: held_actions::HeldActions,
    window: Option<Window>,
    keys: HashSet<KeyCode>,
    player: Player,
    life: native_engine::life::Life,
    vision: vision::VisionInput,
    health_feedback: health_feedback::Feedback,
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
    inputs: platform_input::Inputs,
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
    interaction_aim: interaction::CameraInput,
    last_shoulder_press: Option<std::time::Duration>,
    mouse_captured: bool,
    menu: gesture_menu::Menu,
    dashboard: dashboard::Dashboard,
    player_ticks: u64,
    horizontal_distance: f32,
    travel: locomotion_probe::Travel,
    maximum_foot_height: f32,
    jumps_started: u64,
    climb_ticks: u64,
    ladder_attachments: u64,
    ladder_exits: u64,
    climb_up_distance: f32,
    last_scripted_frame: Option<u64>,
    last_title: Instant,
    fps_counter: FpsCounter,
    yaw: platform_input::Heading,
    pitch: f32,
    key_turn: [f32; 2],
    last_frame: Instant,
    render_alpha: f64,
    frames: u64,
    gpu: Option<GpuInfo>,
    error: Option<String>,
    resized: bool,
    captured: bool,
    previous_present: Option<Instant>,
    frame_times_ms: Samples,
    switches: switch_probe::Switches,
    gpu_frame_times_ms: Samples,
    cpu: CpuProfile,
    geometry: SceneGeometry,
    scene_feed: scene::feed::Feed,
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
            self.render_alpha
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
            self.menu
                .apply_cursor(window, self.mouse_captured, self.dashboard.open());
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
    // The local view follows a confirmed respawn at the tick boundary.
    fn respawn_local(&mut self) -> bool {
        let spawn = self
            .imported_scene
            .as_ref()
            .map_or([0., 0., 10.], |s| s.spawn);
        if self.dashboard.respawn(
            &mut self.player,
            &mut self.life,
            &mut self.gestures,
            spawn,
            native_engine::ground::DropWorld {
                boxes: &self.world.obstacles,
                terrain: self.terrain.as_ref(),
                triangles: self.triangle_scene.as_ref(),
            },
        ) != Ok(true)
        {
            return false;
        }
        if let Some(preview) = &mut self.preview {
            preview.reset_life_pose();
        }
        self.health_feedback = Default::default();
        self.vision.update(self.life.vision());
        self.dashboard.update_vitals(self.life.vitals());
        self.stance_controls = Default::default();
        self.camera_motion = CameraMotion::new(self.player.position);
        self.camera_height = CameraHeight::new(self.player.eye_height());
        self.source_ground = SourceGroundState::new();
        self.interaction.cancel();
        if self
            .inputs
            .take_recapture(self.window.as_ref().is_some_and(|w| w.has_focus()))
        {
            self.capture_mouse(true);
        }
        true
    }
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl ToString) {
        self.error = Some(error.to_string());
        event_loop.exit();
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

impl ApplicationHandler for App {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, _cause: winit::event::StartCause) {
        if self.window.is_some()
            && !event_loop.exiting()
            && !self.scripted()
            && let Err(error) = self.advance_realtime(Instant::now(), event_loop)
        {
            self.fail(event_loop, error);
        }
    }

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
        match Renderer::with_budget(
            &window,
            self.args.validation,
            self.args.capture.is_some() || self.args.character_png.is_some(),
            self.args.uncapped,
            self.imported_scene.as_ref(),
            self.args.gpu_timing,
            self.args.gpu_memory_mib.map(|mib| u64::from(mib) << 20),
        ) {
            Ok(mut r) => {
                if self.args.frames_in_flight == 2
                    && let Err(error) = r.enable_second_frame()
                {
                    self.fail(event_loop, error);
                    return;
                }
                r.set_workers(self.simulator.executor().clone());
                if let Some(mut models) = self.dashboard.take_models() {
                    models.light =
                        match self.args.character_light.map(|l| l.for_yaw(0.)).transpose() {
                            Ok(light) => light,
                            Err(err) => {
                                self.fail(event_loop, err);
                                return;
                            }
                        };
                    if let Err(err) = r.install_ground(
                        models,
                        self.preview.as_ref().and_then(Preview::particle_bank),
                    ) {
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
                if !self.args.player_smoke
                    && self.args.gesture_menu_smoke.is_none()
                    && self.args.capture.is_none()
                    && self.args.character_png.is_none()
                {
                    self.menu.prepare_cursor(event_loop);
                }
                self.renderer = Some(r);
                self.window = Some(window);
                self.last_frame = Instant::now();
                self.input_started = self.last_frame;
                self.fps_counter.reset_measurement();
                self.update_title(Instant::now(), true);
            }
            Err(e) => self.fail(event_loop, e),
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) {
            if self.scripted()
                && let Err(e) = self.advance_script()
            {
                self.fail(event_loop, e);
                return;
            }
            self.dispatch_ui_motion(event_loop);
            if let Err(e) = self.frame() {
                self.fail(event_loop, e);
            }
            if self.args.frames.is_some_and(|limit| self.frames >= limit) {
                event_loop.exit();
            }
        } else {
            self.receive_event(event_loop, event);
        }
    }
    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.receive_pointer(event_loop, delta);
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
                let wake = if self.scripted() {
                    None
                } else {
                    self.next_wake()
                };
                event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
            }
        }
    }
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

#[cfg(test)]
#[path = "character_capture/held_channels.rs"]
pub mod held_channels;
#[cfg(test)]
#[path = "../tests/support/held_upload.rs"]
mod held_probe_contract;
#[cfg(test)]
mod imported_gpu;
