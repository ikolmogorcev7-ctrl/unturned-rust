use super::{MAX_EXTENT, REQUESTED, Result};
use crate::{
    camera::character_framing::frame_character,
    character_cpu::CaptureMesh,
    renderer::{CharacterHandle, CharacterPlan, Renderer},
};
use serde_json::Value;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

const MAX_ATTEMPTS: u8 = 3;
const WINDOW_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) struct Rendered {
    pub extent: [u32; 2],
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub device: String,
    pub attempts: u8,
    pub stats: Value,
}

struct App<'a> {
    mesh: &'a CaptureMesh,
    plan: Arc<CharacterPlan>,
    png: &'a Path,
    validation: bool,
    // Preserve surface/window lifetime on every exit path, including an error.
    gpu: Option<(Renderer, CharacterHandle)>,
    window: Option<Window>,
    recreate: bool,
    attempts: u8,
    deadline: Instant,
    result: Option<Result<Rendered>>,
}

pub(super) fn check_extent(extent: [u32; 2]) -> Result<()> {
    if extent.contains(&0) || extent[0] > MAX_EXTENT[0] || extent[1] > MAX_EXTENT[1] {
        return Err(format!("Character capture extent is out of bounds: {extent:?}").into());
    }
    Ok(())
}

impl App<'_> {
    fn complete(&mut self, events: &ActiveEventLoop, result: Result<Rendered>) {
        self.result = Some(result);
        // Release the Vulkan surface before the event loop destroys its native window.
        drop(self.gpu.take());
        drop(self.window.take());
        events.exit();
    }

    fn draw(&mut self) -> Result<Option<Rendered>> {
        let window = self.window.as_ref().ok_or("Missing capture window")?;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 || window.is_minimized() == Some(true) {
            return Ok(None);
        }
        check_extent([size.width, size.height])?;
        if self.gpu.is_none() {
            let mut renderer = Renderer::new(window, self.validation, true, false, None, false)?;
            check_extent(renderer.dimensions())?;
            let handle = renderer.install_character(Arc::clone(&self.plan))?;
            self.gpu = Some((renderer, handle));
            self.recreate = false;
        }
        let (renderer, handle) = self.gpu.as_mut().ok_or("Missing capture renderer")?;
        if self.recreate {
            renderer.recreate(window)?;
            self.recreate = false;
        }
        let extent = renderer.dimensions();
        check_extent(extent)?;
        let positions = [self.mesh.positions()?];
        let worlds = [self.mesh.world];
        let (eye, target) = frame_character(extent, &positions, &worlds)?;
        let frame = handle.frame(self.mesh.revision()?, &positions, &worlds)?;
        self.attempts += 1;
        let outcome = renderer.draw_with_character(None, eye, target, Some(self.png), &frame)?;
        if outcome.presented {
            renderer.finish_character()?;
            let stats = renderer.character_stats();
            if stats.mesh_count != 1
                || stats.submitted_frames == 0
                || stats.submitted_frames > u64::from(self.attempts)
                || stats.completed_frames != stats.submitted_frames
                || stats.submitted_draws != stats.submitted_frames
                || stats.completed_draws != stats.submitted_draws
            {
                return Err(
                    "Character capture did not complete one indexed draw per submission".into(),
                );
            }
            return Ok(Some(Rendered {
                extent,
                eye: eye.to_array(),
                target: target.to_array(),
                device: renderer.device_name().to_owned(),
                attempts: self.attempts,
                stats: serde_json::to_value(stats)?,
            }));
        }
        if !outcome.needs_recreate || self.attempts >= MAX_ATTEMPTS {
            return Err("Character capture failed to present within the attempt limit".into());
        }
        self.recreate = true;
        window.request_redraw();
        Ok(None)
    }
}

impl ApplicationHandler for App<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() || self.result.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Native character capture")
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(REQUESTED[0], REQUESTED[1]));
        match events.create_window(attributes) {
            Ok(window) => {
                window.request_redraw();
                self.window = Some(window);
            }
            Err(error) => self.complete(events, Err(error.into())),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.result.is_some() || self.window.as_ref().is_none_or(|window| window.id() != id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.complete(events, Err("Character capture window was closed".into()));
            }
            WindowEvent::Resized(_) => {
                self.recreate = true;
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => match self.draw() {
                Ok(Some(frame)) => self.complete(events, Ok(frame)),
                Ok(None) => {}
                Err(error) => self.complete(events, Err(error)),
            },
            _ => {}
        }
    }

    fn exiting(&mut self, _events: &ActiveEventLoop) {
        drop(self.gpu.take());
        drop(self.window.take());
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.result.is_some() {
            return;
        }
        if Instant::now() >= self.deadline {
            self.complete(
                events,
                Err("Timed out waiting for a character capture window".into()),
            );
        } else {
            events.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }
}

pub(super) fn render(
    mesh: &CaptureMesh,
    plan: Arc<CharacterPlan>,
    png: &Path,
    validation: bool,
) -> Result<Rendered> {
    let events = EventLoop::new()?;
    let mut app = App {
        mesh,
        plan,
        png,
        validation,
        gpu: None,
        window: None,
        recreate: false,
        attempts: 0,
        deadline: Instant::now() + WINDOW_TIMEOUT,
        result: None,
    };
    events.run_app(&mut app)?;
    app.result
        .take()
        .ok_or("Capture window exited before the frame was presented")?
}
