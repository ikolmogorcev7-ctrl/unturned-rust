mod renderer;

use clap::Parser;
use glam::Vec3;
use native_engine::{Simulator, World};
use renderer::Renderer;
use std::{
    collections::HashSet,
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust/Vulkan survival development prototype (U3 SDK based)"
)]
struct Args {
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
    /// Require Khronos Vulkan validation layer and fail on validation errors.
    #[arg(long)]
    validation: bool,
    /// Save the first presented Vulkan frame as a PNG image.
    #[arg(long, conflicts_with = "headless", value_name = "PATH.png")]
    capture: Option<PathBuf>,
    /// Prefer immediate presentation, then mailbox, for uncapped GPU measurements.
    #[arg(long, conflicts_with = "headless")]
    uncapped: bool,
    /// Requested framebuffer width in physical pixels.
    #[arg(long, default_value_t = 1280, value_parser = clap::value_parser!(u32).range(64..=8192))]
    width: u32,
    /// Requested framebuffer height in physical pixels.
    #[arg(long, default_value_t = 720, value_parser = clap::value_parser!(u32).range(64..=8192))]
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
    width: u32,
    height: u32,
}

struct GpuInfo {
    name: String,
    present_mode: String,
    width: u32,
    height: u32,
}
impl GpuInfo {
    fn from_renderer(renderer: &Renderer) -> Self {
        let [width, height] = renderer.dimensions();
        Self {
            name: renderer.device_name().to_owned(),
            present_mode: format!("{:?}", renderer.present_mode()),
            width,
            height,
        }
    }
}

fn finish(
    args: &Args,
    world: &World,
    simulator: &Simulator,
    frames: u64,
    gpu: Option<GpuInfo>,
    frame_times_ms: &[f64],
) -> Result<(), Box<dyn Error>> {
    // Inter-present intervals start at frame 2. For longer runs, measure only
    // frames after the first 30 warmup presentations.
    let measured = if frames > 30 {
        &frame_times_ms[29.min(frame_times_ms.len())..]
    } else {
        frame_times_ms
    };
    let mean = (!measured.is_empty()).then(|| measured.iter().sum::<f64>() / measured.len() as f64);
    let p99_frame_ms = if measured.is_empty() {
        None
    } else {
        let mut sorted = measured.to_vec();
        sorted.sort_by(f64::total_cmp);
        Some(sorted[((sorted.len() as f64 * 0.99).ceil() as usize).saturating_sub(1)])
    };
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
        capture: args.capture.clone(),
        present_mode: gpu.as_ref().map(|info| info.present_mode.clone()),
        average_fps: mean.filter(|value| *value > 0.).map(|value| 1000. / value),
        p99_frame_ms,
        measured_frames: measured.len(),
        width: gpu.as_ref().map_or(0, |info| info.width),
        height: gpu.as_ref().map_or(0, |info| info.height),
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
    window: Option<Window>,
    keys: HashSet<KeyCode>,
    eye: Vec3,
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
}

impl App {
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
        if self.keys.contains(&KeyCode::ArrowLeft) {
            self.yaw -= dt;
        }
        if self.keys.contains(&KeyCode::ArrowRight) {
            self.yaw += dt;
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            self.pitch += dt;
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            self.pitch -= dt;
        }
        self.pitch = self.pitch.clamp(-1.5, 1.5);
        let forward = self.forward();
        let right = forward.cross(Vec3::Y).normalize();
        let mut movement = Vec3::ZERO;
        for (key, direction) in [
            (KeyCode::KeyW, forward),
            (KeyCode::KeyS, -forward),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
            (KeyCode::Space, Vec3::Y),
            (KeyCode::ShiftLeft, -Vec3::Y),
        ] {
            if self.keys.contains(&key) {
                movement += direction;
            }
        }
        self.eye += movement.normalize_or_zero() * dt * 8.;
        self.accumulator += delta;
        let step = Duration::from_secs_f64(1. / 60.);
        while self.accumulator >= step {
            self.simulator.step(&mut self.world);
            self.accumulator -= step;
        }
        let window = self.window.as_ref().unwrap();
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(());
        }
        let r = self.renderer.as_mut().unwrap();
        if self.resized {
            r.recreate(window)?;
            self.gpu = Some(GpuInfo::from_renderer(r));
            self.resized = false;
        }
        let capture = self.args.capture.as_deref().filter(|_| !self.captured);
        let outcome = r.draw(
            &renderer::scene(&self.world),
            self.eye,
            self.eye + forward,
            capture,
        )?;
        if outcome.presented {
            self.frames += 1;
            self.captured |= capture.is_some();
            let now = Instant::now();
            if let Some(previous) = self.previous_present.replace(now) {
                self.frame_times_ms
                    .push((now - previous).as_secs_f64() * 1000.);
            }
        }
        self.resized = outcome.needs_recreate;
        Ok(())
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_title("Native Survival Prototype | WASD, arrows, Space/Shift, Esc")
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
        match Renderer::new(
            &window,
            self.args.validation,
            self.args.capture.is_some(),
            self.args.uncapped,
        ) {
            Ok(r) => {
                self.gpu = Some(GpuInfo::from_renderer(&r));
                self.renderer = Some(r);
                self.window = Some(window);
                self.last_frame = Instant::now();
            }
            Err(e) => self.fail(event_loop, e),
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => self.resized = true,
            WindowEvent::Focused(false) => self.keys.clear(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if event.state == ElementState::Pressed {
                        if key == KeyCode::Escape {
                            event_loop.exit();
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
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            let size = window.inner_size();
            if size.width != 0 && size.height != 0 {
                event_loop.set_control_flow(ControlFlow::Poll);
                window.request_redraw();
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();
    let world = if let Some(path) = &args.load {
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
        return finish(&args, &world, &simulator, 0, None, &[]);
    }
    let event_loop = EventLoop::new()?;
    let mut app = App {
        args,
        world,
        simulator,
        renderer: None,
        window: None,
        keys: HashSet::new(),
        eye: Vec3::new(17., 14., 23.),
        yaw: -0.6,
        pitch: -0.45,
        last_frame: Instant::now(),
        accumulator: Duration::ZERO,
        frames: 0,
        gpu: None,
        error: None,
        resized: false,
        captured: false,
        previous_present: None,
        frame_times_ms: vec![],
    };
    event_loop.run_app(&mut app)?;
    // Drop Vulkan while the native window still exists; include shutdown validation in the report.
    app.renderer.take();
    if let Some(error) = app.error {
        return Err(error.into());
    }
    if app.args.frames.is_some_and(|limit| app.frames < limit) {
        return Err("Window closed before requested frame count".into());
    }
    if app.args.capture.is_some() && !app.captured {
        return Err("Window closed before a Vulkan frame could be captured".into());
    }
    finish(
        &app.args,
        &app.world,
        &app.simulator,
        app.frames,
        app.gpu,
        &app.frame_times_ms,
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
