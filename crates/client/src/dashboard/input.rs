use super::*;
use crate::App;
use winit::{
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

impl Panel {
    fn rotate(&mut self) {
        if let Some(d) = &mut self.drag {
            let Some(item) = self.actor.state.item(d.id) else {
                self.drag = None;
                return;
            };
            let [w, h] = self.catalog[&item.kind]
                .definition
                .footprint(d.origin.turn)
                .map(|n| n as f32);
            let [x, y] = d.initial_grab;
            d.turn = (d.turn + 1) % 4;
            d.grab = match (d.turn + 4 - d.origin.turn) % 4 {
                0 => [x, y],
                1 => [h - y, x],
                2 => [w - x, h - y],
                _ => [y, w - x],
            };
            self.sounds.queue(item.kind, Cue::Inventory);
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
        if self.search_key(key, text) {
            return;
        }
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
                if self.motion.selected == 0
                    && let Some(index) = details::digit(key)
                {
                    self.queue_control(native_engine::inventory::actor::Control::Bind {
                        index: index as u8,
                        item: self.context.map(|(id, _)| id),
                    });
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
    pub(super) fn finish_drag(&mut self, page: u8) {
        let Some(d) = self.drag else { return };
        if d.revision != self.state.revision() {
            self.stop_drag();
            return;
        }
        let Some(item) = self.actor.state.item(d.id) else {
            return;
        };
        let Some(from) = item.place else { return };
        let nearby = self.state.nearby().page;
        // PlayerDashboardInventoryUI.onPlacedItem (1215–1224) ends an
        // area drag even if the item is wider than the list. Only a
        // transfer from a personal page asks for a physical drop.
        if page == nearby {
            self.stop_drag();
            if from.page != nearby {
                self.commit_drag(Edit {
                    revision: d.revision,
                    action: Action::Transfer(d.id, nearby),
                });
            }
            return;
        }
        // Keep the item on the cursor if it cannot fit a personal grid.
        let Some((to, plan)) = self.target() else {
            return;
        };
        // Returning to the original place with the original rotation
        // ends the drag locally, without consuming an input slot.
        if from == to && d.turn == from.turn {
            self.stop_drag();
            return;
        }
        let Some(rule) = self.actor.rules().get(item.kind) else {
            return;
        };
        let slot = rule.definition.slot;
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
        self.commit_drag(Edit {
            revision: d.revision,
            action,
        });
    }
    pub(super) fn commit_drag(&mut self, edit: Edit) {
        self.submit_grid(GridCommand::Drag(edit));
    }
    // PlayerDashboardInventoryUI.checkAction operates on the original item
    // and page. A drag onto the image never performs the collider query.
    pub(super) fn check_action(&mut self, id: ItemId) {
        let revision = self.state.revision();
        self.submit_grid(GridCommand::Activate { revision, id });
    }
    pub(super) fn select_key(&mut self, key: KeyCode) -> bool {
        let slot = match key {
            KeyCode::Digit1 => 0,
            KeyCode::Digit2 => 1,
            _ => match details::digit(key) {
                Some(n) => n + 2,
                None => return false,
            },
        };
        self.press_digit(slot);
        true
    }

    pub(super) fn inspect_click(&mut self, hit: Option<portrait::Pick>) {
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
        } else if let Some(action) = hit {
            match action {
                portrait::Pick::Remove(id) => self.apply(self.state.revision(), Action::Remove(id)),
                portrait::Pick::Dequip => {
                    if let Some(id) = self.cancel_target() {
                        self.queue_control(native_engine::inventory::actor::Control::CancelDraw(
                            id,
                        ));
                    }
                }
            }
        }
    }

    // PlayerUI.cs:1859–2058, PlayerDashboardUI.cs:19–90.
    // Reopening with Tab preserves the active page. A direct shortcut
    // must pick its own page even if the previous one is still sliding.
    pub(super) fn open_key(&mut self, key: KeyCode) -> bool {
        let Some((mode, page)) = opening(key) else {
            return false;
        };
        if let Some(page) = page {
            self.motion.selected = page;
        }
        self.set_mode(mode);
        true
    }
}

fn opening(key: KeyCode) -> Option<(Mode, Option<usize>)> {
    Some(match key {
        KeyCode::Enter | KeyCode::NumpadEnter => (Mode::Chat, None),
        KeyCode::Tab => (Mode::Inventory, None),
        _ => (Mode::Inventory, Some(motion::shortcut(key)?)),
    })
}

impl Dashboard {
    pub(crate) fn take_restore(&mut self) -> bool {
        std::mem::take(&mut self.restore)
    }

    pub(crate) fn may_open(&self, key: KeyCode) -> bool {
        self.active.is_some() && opening(key).is_some()
    }
}

impl App {
    pub(crate) fn dashboard_input(&mut self, event: &WindowEvent) -> bool {
        if self.args.player_smoke {
            return false;
        }
        if let Some((panel, _)) = self.dashboard.active.as_deref_mut() {
            match event {
                WindowEvent::ModifiersChanged(mods) => {
                    panel.control = mods.state().control_key();
                    panel.shift = mods.state().shift_key();
                }
                WindowEvent::Focused(false) => {
                    panel.control = false;
                    panel.shift = false;
                }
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
                    if panel.select_key(key) {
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
                        panel.actor.buttons.release_latches();
                        self.set_cursor_grab(false);
                    } else {
                        self.capture_mouse(false);
                    }
                    if let Some(w) = &self.window {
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
                panel.card_scroll.release();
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
            WindowEvent::MouseWheel { delta, .. } if open => panel.wheel(*delta),
            _ => return false,
        }
        if inventory && panel.mode == Mode::Chat {
            self.dashboard.cancel_primary();
        } else if open && panel.mode == Mode::Closed {
            self.after_dashboard_close(inventory, matches!(event, WindowEvent::Resized(_)));
        }
        consume
    }

    pub(crate) fn after_dashboard_close(&mut self, inventory: bool, resized: bool) {
        self.menu.invalidate();
        let restore = self.dashboard.take_restore();
        self.capture_mouse(restore);
        if !self.mouse_captured || self.player.is_climbing() || resized {
            self.dashboard.cancel_primary();
        } else if inventory {
            self.dashboard.resume_buttons(&self.life);
        }
    }
}
