//! Window adapter. Simulated input, pointer capture and the game command
//! stay separate from the layout and animation clock.
use super::{Binding, Probe, Target};
use crate::App;
use std::error::Error;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

impl App {
    pub(crate) fn menu_binding(&self) -> Binding {
        self.args.gesture_menu_key.unwrap_or_default()
    }

    fn close_menu(&mut self) {
        let captured = self.menu.close();
        self.capture_mouse(captured);
    }

    pub(crate) fn sync_menu_context(&mut self) {
        self.menu
            .set_context(self.player.stance(), self.dashboard.hands_busy());
        if self.menu.is_open() && self.menu.active_layout().is_none() {
            self.close_menu();
        }
    }

    fn click_menu(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some((slot, captured)) = self.menu.click() {
            if !self.args.player_smoke {
                self.capture_mouse(captured);
            }
            match slot {
                Target::Gesture(i) => {
                    self.gestures.queue(crate::held_actions::Command::Select(i));
                }
                Target::Face(i) => {
                    if let Some(preview) = &mut self.preview {
                        preview.select_face(i)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn menu_input(&mut self, event: &WindowEvent) -> Result<bool, Box<dyn Error>> {
        let open = self.menu.is_open();
        if self.args.player_smoke {
            return Ok(false);
        }
        match event {
            WindowEvent::Focused(false) => {
                self.menu.close();
                return Ok(false);
            }
            WindowEvent::Resized(_) => {
                if open {
                    self.close_menu();
                }
                return Ok(false);
            }
            WindowEvent::CursorLeft { .. } if open => self.menu.point(None),
            WindowEvent::CursorMoved { position, .. } if open => {
                if !self.resized {
                    self.menu
                        .point(Some([position.x as f32, position.y as f32]));
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if open => {
                if !self.resized {
                    if *state == ElementState::Pressed {
                        self.menu.press()
                    } else {
                        self.click_menu()?;
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return Ok(false);
                };
                if key == self.menu_binding().key() {
                    // A digit and the menu key may arrive before the next frame.
                    self.sync_menu_context();
                    if event.state == ElementState::Released {
                        if open {
                            self.close_menu();
                        }
                    } else if !is_synthetic
                        && !event.repeat
                        && !self.resized
                        && self.menu.open(self.mouse_captured)
                    {
                        let captured = self.mouse_captured;
                        self.capture_mouse(false);
                        self.jump_pending = false;
                        self.interaction.cancel_press();
                        if let Some(w) = &self.window {
                            if self.menu.custom_cursor() {
                                w.set_cursor_visible(false);
                            }
                            if !captured && !self.menu.custom_cursor() {
                                return Ok(true);
                            }
                            let size = w.inner_size();
                            let _ = w.set_cursor_position(PhysicalPosition::new(
                                size.width / 2,
                                size.height / 2,
                            ));
                        }
                    }
                } else if open && key == KeyCode::Escape {
                    if event.state == ElementState::Pressed && !event.repeat && !is_synthetic {
                        self.close_menu();
                    }
                } else if open
                    && event.state == ElementState::Pressed
                    && !matches!(
                        key,
                        KeyCode::KeyW
                            | KeyCode::KeyS
                            | KeyCode::KeyA
                            | KeyCode::KeyD
                            | KeyCode::ShiftLeft
                            | KeyCode::F3
                    )
                {
                    // Continue receiving releases for all keys, including stance and jump.
                    return Ok(true);
                } else {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn drive_menu_probe(&mut self) -> Result<(), Box<dyn Error>> {
        if let Some(probe) = self.args.gesture_menu_smoke {
            // For a scripted prone click, wait until the controller actually
            // reached the stance instead of clicking before the transition.
            let step = if matches!(self.args.stance_smoke, Some(crate::StanceProbe::Prone))
                && matches!(probe, Probe::Face | Probe::Pick)
            {
                let Some(step) = self.prone_ticks.checked_sub(1) else {
                    return Ok(());
                };
                step
            } else {
                self.frames
            };
            if step > 3 && !matches!(probe, Probe::Show | Probe::Center | Probe::Hover) {
                return Ok(());
            }
            if !self.menu.probe_first() {
                if !self.menu.is_open() || matches!(probe, Probe::Pick) {
                    return Err("Requested menu target is unavailable".into());
                }
                self.menu
                    .point(Some(self.menu.extent.map(|s| s as f32 * 0.5)));
            }
            match probe {
                Probe::Center => self
                    .menu
                    .point(Some(self.menu.extent.map(|s| s as f32 * 0.5))),
                Probe::Face | Probe::Hover => {
                    let b = self
                        .menu
                        .active_layout()
                        .and_then(|l| l.faces().get(8))
                        .ok_or("Missing face ring")?;
                    self.menu
                        .point(Some([b.x + b.width * 0.75, b.y + b.height * 0.55]));
                    if self.menu.hover != Some(Target::Face(8)) {
                        return Err("Face probe missed".into());
                    }
                }
                _ => {}
            }
            if step == 3 {
                if matches!(probe, Probe::Pick | Probe::Face) {
                    self.menu.press();
                    self.click_menu()?;
                    if self.menu.is_open() {
                        return Err("Gesture menu probe missed its selection".into());
                    }
                } else if matches!(probe, Probe::Cancel) {
                    self.menu.close();
                }
            }
        }
        Ok(())
    }
}
