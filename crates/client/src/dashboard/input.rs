use super::*;
use crate::App;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

impl Panel {
    fn rotate(&mut self) {
        if let Some(d) = &mut self.drag {
            let height = self.catalog[&self.state.item(d.id).unwrap().kind]
                .definition
                .footprint(d.turn)[1];
            d.grab = [height as f32 - d.grab[1], d.grab[0]];
            d.turn = (d.turn + 1) % 4;
            self.sounds
                .queue(self.state.item(d.id).unwrap().kind, Cue::Inventory);
        }
    }
    fn escape(&mut self) {
        self.pointer.clear();
        if self.stop_drag().is_none() && self.context.take().is_none() {
            self.set_mode(Mode::Closed);
        }
    }
    pub(super) fn key(&mut self, key: KeyCode, text: Option<&str>, repeat: bool) {
        self.dirty = true;
        if self.mode == Mode::Chat {
            self.chat.caret_origin = None;
        }
        if self.mode == Mode::Inventory
            && !repeat
            && let Some(page) = motion::shortcut(key)
        {
            self.select(page);
            return;
        }
        match (self.mode, key) {
            (_, KeyCode::Escape) if !repeat => self.escape(),
            (Mode::Inventory, KeyCode::Tab) if !repeat => self.set_mode(Mode::Closed),
            (Mode::Inventory, KeyCode::Enter | KeyCode::NumpadEnter) if !repeat => {
                self.set_mode(Mode::Chat)
            }
            (Mode::Inventory, key) if !repeat && details::digit(key).is_some() => {
                // PlayerEquipment.bindHotkey checks the selected card, not the drag.
                if self.motion.selected == 0 {
                    let index = details::digit(key).unwrap();
                    if let Some((id, _)) = self.context {
                        if self.bindable(id) {
                            self.quick.assign(index, id);
                            self.context = None;
                        }
                    } else {
                        self.quick.clear(index);
                    }
                }
            }
            (Mode::Inventory, KeyCode::KeyR) if !repeat => self.rotate(),
            (Mode::Chat, KeyCode::Enter | KeyCode::NumpadEnter) if !repeat => self.submit(),
            (Mode::Chat, KeyCode::Backspace) => {
                self.chat.text.pop();
            }
            (Mode::Chat, KeyCode::ArrowUp) => self.chat.text.clone_from(&self.chat.last_command),
            (Mode::Chat, _) => {
                if let Some(s) = text {
                    self.chat.append(s);
                }
            }
            _ => {}
        }
    }
    pub(super) fn move_slider(&mut self) {
        if let Some((column, offset)) = self.scrolling
            && let Some([_, y]) = self.inventory_cursor()
        {
            self.layout.drag_scroll(column, y, offset);
        } else if self.rotating {
            self.turn_character();
        }
    }
    pub(super) fn turn_character(&mut self) {
        if let Some([x, _]) = self.inventory_cursor() {
            let b = self.layout.slider();
            self.turntable = ((x - b.x - b.width * 0.125) / (b.width * 0.75)).clamp(0., 1.);
            self.dirty = true;
        }
    }
    pub(super) fn finish_drag(&mut self) {
        let Some(d) = self.drag else { return };
        if d.revision != self.state.revision() {
            self.stop_drag();
            return;
        }
        // A rotated footprint may be wider or taller than this grid.
        // Leave the item on the cursor so another turn or grid is possible.
        let Some((to, plan)) = self.target() else {
            return;
        };
        let Some(item) = self.state.item(d.id) else {
            return;
        };
        let Some(from) = item.place else { return };
        let nearby = self.state.nearby().page;
        let slot = self.catalog[&item.kind].definition.slot;
        // PlayerDashboardInventoryUI.cs:1203–1319. A refused grid
        // placement retains the cursor. An eligible slot finishes the
        // drag first and checks the original selection before replacing.
        if to.page < 2 {
            if !slot.allows(to.page) {
                return;
            }
            if from != to
                && from.page != nearby
                && self.state.weapon(to.page).is_some()
                && slot.allows(from.page)
            {
                self.stop_drag();
                self.check_action(d.id);
                return;
            }
        }
        let action = match plan {
            Ok(action) => action,
            Err(why) => {
                if to.page < 2 || from.page == nearby {
                    self.stop_drag();
                } else {
                    self.notice = Some(reason(why));
                }
                return;
            }
        };
        self.stop_drag();
        self.apply(d.revision, action);
        if d.revision == self.state.revision() || from.page == nearby {
            return;
        }
        // The shortcut refers to the previous cell. Turning in place
        // keeps that address, moving to a free cell invalidates it.
        if let Action::Move(_, dest) = action
            && (from.page != dest.page || from.cell != dest.cell)
        {
            self.quick.unbind(d.id);
        }
        if to.page < 2 {
            self.try_draw(d.id);
        } else if let Action::Swap { other, .. } = action
            && from.page < 2
        {
            self.check_action(other);
        } else if self.quick.selected == Some(d.id) {
            // A successful explicit grid drag also stows a held item.
            self.quick.selected = None;
        }
    }
    // PlayerDashboardInventoryUI.checkAction operates on the original item
    // and page. A drag onto the image never performs the collider query.
    pub(super) fn check_action(&mut self, id: ItemId) {
        let revision = self.state.revision();
        let Some(item) = self.state.item(id) else {
            return;
        };
        let Some(place) = item.place else { return };
        let entry = &self.catalog[&item.kind];
        if place.page == self.state.nearby().page {
            self.apply(revision, self.quick_transfer(id));
        } else if entry.definition.storage.is_some() {
            self.apply(revision, Action::Wear(id));
        } else if entry.details.usable {
            if self.quick.selected == Some(id) {
                if self.using.is_none()
                    && self.in_hand == Some(id)
                    && self.equip_complete
                    && !self.changing
                {
                    self.quick.selected = None;
                }
                return;
            }
            if !entry.definition.slot.allows(place.page) {
                self.apply(revision, Action::SlotWeapon(id));
                if self.state.revision() == revision {
                    return;
                }
            }
            self.try_draw(id);
        }
    }

    // The dashboard closes on a different equip request even when the
    // equipment component is busy and refuses to switch the held item.
    pub(super) fn try_draw(&mut self, id: ItemId) {
        if self.using.is_none() {
            self.quick.selected = Some(id);
        }
        self.set_mode(Mode::Closed);
    }

    pub(super) fn inspect_click(&mut self) {
        let Some(c) = self.inventory_cursor() else {
            return;
        };
        if self.context.is_some() || !self.on_image(c) {
            return;
        }
        if let Some(drag) = self.stop_drag() {
            if drag.revision == self.state.revision() {
                self.check_action(drag.id);
            }
        } else if let Some(action) = self.portrait.as_ref().and_then(|model| model.pick(self, c)) {
            match action {
                portrait::Pick::Remove(id) => self.apply(self.state.revision(), Action::Remove(id)),
                portrait::Pick::Dequip => {
                    if self.using.is_none() {
                        self.quick.selected = None;
                    }
                }
            }
        }
    }

    // PlayerUI.cs:1859–2058, PlayerDashboardUI.cs:19–90.
    // Reopening with Tab preserves the active page. A direct shortcut
    // must pick its own page even if the previous one is still sliding.
    pub(super) fn open_key(&mut self, key: KeyCode) -> bool {
        let mode = match key {
            KeyCode::Enter | KeyCode::NumpadEnter => Mode::Chat,
            KeyCode::Tab => Mode::Inventory,
            _ => {
                let Some(page) = motion::shortcut(key) else {
                    return false;
                };
                self.motion.selected = page;
                Mode::Inventory
            }
        };
        self.set_mode(mode);
        true
    }
}

impl App {
    pub(crate) fn dashboard_input(&mut self, event: &WindowEvent) -> bool {
        if self.args.player_smoke {
            return false;
        }
        if let Some((panel, _)) = self.dashboard.active.as_deref_mut() {
            match event {
                WindowEvent::ModifiersChanged(mods) => panel.control = mods.state().control_key(),
                WindowEvent::Focused(false) => panel.control = false,
                _ => {}
            }
        }
        if self.menu.is_open() {
            return false;
        }
        // Record even the release that closes the inventory. The cursor
        // prevents this event from also starting an equipment action.
        let inventory = self.dashboard.inventory_open();
        if inventory
            && let WindowEvent::MouseInput {
                button: button @ (MouseButton::Left | MouseButton::Right),
                state,
                ..
            } = event
        {
            self.use_button(*button, *state == ElementState::Pressed);
        }
        let Some((panel, _)) = self.dashboard.active.as_deref_mut() else {
            return false;
        };
        let open = panel.mode != Mode::Closed;
        let mut consume = true;
        match event {
            WindowEvent::Focused(false) if open => {
                panel.set_mode(Mode::Closed);
                self.dashboard.restore = false;
                consume = false;
            }
            WindowEvent::Resized(_) if open => {
                panel.set_mode(Mode::Closed);
                consume = false;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return open;
                };
                if event.state == ElementState::Released {
                    return false;
                }
                if *is_synthetic || self.resized {
                    return open;
                }
                if open {
                    panel.key(key, event.text.as_deref(), event.repeat);
                } else if !event.repeat {
                    if panel.using.is_some()
                        && (details::digit(key).is_some()
                            || matches!(key, KeyCode::Digit1 | KeyCode::Digit2))
                    {
                        return true;
                    }
                    if panel.quick.choose(key) {
                        panel.dirty = true;
                        return true;
                    }
                    // Preserve explicit wheel/lean remaps (M, Y or U) in gameplay.
                    if self.args.gesture_menu_key.is_some_and(|b| b.key() == key)
                        || self.args.lean_keys.side(key).is_some()
                        || !panel.open_key(key)
                    {
                        return false;
                    }
                    self.dashboard.restore = self.mouse_captured;
                    let p = panel.layout.size.map(|v| v * 0.5);
                    panel.cursor = Some(p);
                    self.jump_pending = false;
                    self.interaction.cancel();
                    self.keys.clear();
                    self.stance_controls.cancel_keys();
                    if panel.mode == Mode::Inventory {
                        // Logical Stop for both buttons. Keep the physical holds
                        // and the Start already sampled before opening the bag.
                        self.dashboard.primary.release_latches();
                        self.set_cursor_grab(false);
                    } else {
                        self.capture_mouse(false);
                    }
                    if let Some(w) = &self.window {
                        w.set_cursor_visible(false);
                        let _ = w.set_cursor_position(PhysicalPosition::new(p[0], p[1]));
                    }
                    return true;
                } else {
                    return false;
                }
            }
            WindowEvent::CursorLeft { .. } if open => {
                panel.cursor = None;
                panel.pointer.clear();
                panel.item_hint = None;
                panel.rotating = false;
                panel.scrolling = None;
                panel.dirty = true;
            }
            WindowEvent::CursorMoved { position, .. } if open => {
                panel.cursor = Some([position.x as f32, position.y as f32]);
                panel.notice = None;
                panel.move_slider();
                panel.dirty = true;
            }
            WindowEvent::MouseInput { button, state, .. } if open => {
                panel.mouse(*button, *state == ElementState::Pressed);
            }
            WindowEvent::MouseWheel { delta, .. } if open => {
                if let Some(p) = panel.inventory_cursor() {
                    let lines = match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y,
                        MouseScrollDelta::PixelDelta(v) => v.y as f32 / panel.layout.cell,
                    };
                    panel.scrolling = None;
                    panel.layout.wheel(p[0], lines);
                    panel.context = None;
                    panel.dirty = true;
                }
            }
            _ => return false,
        }
        if inventory && panel.mode == Mode::Chat {
            self.dashboard.cancel_primary();
        } else if open && panel.mode == Mode::Closed {
            self.menu.invalidate();
            let restore = std::mem::take(&mut self.dashboard.restore);
            self.capture_mouse(restore);
            if !self.mouse_captured
                || self.player.is_climbing()
                || matches!(event, WindowEvent::Resized(_))
            {
                self.dashboard.cancel_primary();
            } else if inventory {
                self.dashboard.resume_buttons(&self.life);
            }
        }
        consume
    }
}
