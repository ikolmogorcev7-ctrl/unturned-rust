//! Window adapter. Simulated input, pointer capture and the game command
//! stay separate from the layout and animation clock.
use super::{Binding, Probe};
use crate::{App, PlayerStance};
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
        if self.menu.close() {
            self.capture_mouse(true);
        }
    }

    fn click_gesture(&mut self) -> Result<(), Box<dyn Error>> {
        if self.player.stance() == PlayerStance::Prone {
            self.close_menu();
        } else if let Some((slot, captured)) = self.menu.click() {
            if captured {
                self.capture_mouse(true);
            }
            if let Some(preview) = &mut self.preview {
                preview.select_gesture(slot, self.player_ticks)?;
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
                state: ElementState::Pressed,
                ..
            } if open => {
                if !self.resized {
                    self.click_gesture()?;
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
                    if event.state == ElementState::Released {
                        if open {
                            self.close_menu();
                        }
                    } else if !is_synthetic
                        && !event.repeat
                        && self.player.stance() != PlayerStance::Prone
                        && self.menu.open(self.mouse_captured)
                    {
                        let captured = self.mouse_captured;
                        self.capture_mouse(false);
                        self.jump_pending = false;
                        if captured && let Some(w) = &self.window {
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
            if (self.frames < 4 || matches!(probe, Probe::Show)) && !self.menu.probe_first() {
                return Err("Gesture menu probe requires at least one selectable gesture".into());
            }
            if self.frames == 3 && matches!(probe, Probe::Pick) && self.menu.is_open() {
                self.click_gesture()?;
                if self.menu.is_open() {
                    return Err("Gesture menu probe missed its selection".into());
                }
            }
        }
        Ok(())
    }
}
