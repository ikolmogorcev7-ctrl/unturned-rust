//! Inventory clicks mirror GlazierButton_uGUI and StandaloneInputModule.
//! A logical drag outlives a physical click. Each button remembers the
//! receiving widget and the action that the player saw on mouse down.
mod intent;

use super::*;
use winit::event::MouseButton::{self, Left, Right};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Widget {
    Tab(usize),
    Craft(craft::Button),
    Dismiss(ItemId),
    Action(ItemId, usize),
    Portrait,
    Header(u8),
    Item(ItemId, u8),
    Grid(u8),
    Background(Option<usize>),
}

impl Widget {
    fn in_scroll_view(self) -> bool {
        match self {
            Self::Item(_, page) | Self::Grid(page) => page >= 2,
            Self::Header(_)
            | Self::Craft(craft::Button::Row(_))
            | Self::Action(..)
            | Self::Background(Some(_)) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
struct Press {
    widget: Widget,
    intent: intent::Intent,
    start: [f32; 2],
    revision: u64,
    dragging: Option<ItemId>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Control {
    Action(ItemId, usize),
    Bar(usize),
}

#[derive(Default)]
pub(super) struct Pointer {
    pending: [Option<Press>; 2],
    focus: Option<Control>,
}

impl Pointer {
    // EventSystem in GameStartup.unity:1105 uses 5 physical pixels. In
    // ProcessMouseEvent, ReleaseMouse precedes ProcessDrag. Sample the
    // pointer once per held tick, never the final movement on button up.
    pub(super) fn held_tick(&mut self, cursor: Option<[f32; 2]>) -> bool {
        let Some([x, y]) = cursor else { return false };
        let mut cancelled = false;
        for pending in &mut self.pending {
            if let Some(press) = pending
                && press.widget.in_scroll_view()
            {
                let dx = x - press.start[0];
                let dy = y - press.start[1];
                if dx * dx + dy * dy >= 25. {
                    *pending = None;
                    cancelled = true;
                }
            }
        }
        cancelled
    }
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Panel {
    // ButtonEx uses its pressed sprite for either button. The scrollbar
    // accepts only the left one. Selection survives the end of the press.
    pub(super) fn control_sprite(&self, control: Control, hover: bool) -> usize {
        let pressed = match control {
            Control::Action(id, index) => self
                .pointer
                .pending
                .iter()
                .flatten()
                .any(|p| p.widget == Widget::Action(id, index)),
            Control::Bar(i) => self.card_scroll.pressed_bar() == Some(i),
        };
        if pressed {
            2
        } else {
            usize::from(hover || self.pointer.focus == Some(control))
        }
    }

    // Precedence follows the UI hierarchy. Item buttons stop intercepting
    // both mouse buttons while dragging. The grid underneath is one handler.
    fn widget(&self, screen: [f32; 2]) -> Option<Widget> {
        if let Some((id, pos)) = self.context {
            self.state.item(id)?;
            let card = self.selection_card(id, pos);
            if self.card_scroll.views[1]
                .area(card.actions)
                .mask
                .contains(screen)
                && let Some(i) = card.buttons.iter().position(|r| r.contains(screen))
                && self.actions(id)[i].is_some()
            {
                return Some(Widget::Action(id, i));
            }
            // The card itself intercepts both buttons. Only the dimmed
            // backdrop around it owns a click-to-dismiss handler.
            return (!card.panel.contains(screen)).then_some(Widget::Dismiss(id));
        }
        if let Some(i) =
            (0..motion::TABS.len()).find(|&i| self.motion.button(i, &self.layout).contains(screen))
        {
            return Some(Widget::Tab(i));
        }
        if self.motion.selected == 1 {
            return self.craft_hit().map(Widget::Craft);
        }
        let c = self.inventory_cursor()?;
        if self.on_image(c) {
            return Some(Widget::Portrait);
        }
        if self.layout.slider().contains(c)
            || (0..3).any(|i| self.layout.accessory(i).contains(c))
            || self.layout.scroll_track(c).is_some()
        {
            return None;
        }
        if self.drag.is_none()
            && let Some(id) = self.hover()
        {
            return Some(Widget::Item(id, self.state.item(id)?.place?.page));
        }
        if let Some(i) = self.layout.slots().iter().position(|r| r.contains(c)) {
            return Some(Widget::Grid(i as u8));
        }
        if (self.layout.top()..self.layout.bottom()).contains(&c[1]) {
            for section in &self.layout.sections {
                if self.layout.visible(section.header) && section.header.contains(c) {
                    return Some(Widget::Header(section.grid.page));
                }
                if section.body.contains(c) {
                    return Some(Widget::Grid(section.grid.page));
                }
            }
        }
        self.drag?;
        self.layout.drag_background(c).map(Widget::Background)
    }

    fn begin_slide(&mut self) -> bool {
        let Some(c) = self.inventory_cursor() else {
            return false;
        };
        if let Some(b) = self.layout.scroll_track(c) {
            let offset = if b.thumb.contains(c) {
                c[1] - b.thumb.y
            } else {
                b.thumb.height * 0.5
            };
            self.scrolling = Some((b.column, offset));
            self.move_slider();
            true
        } else if self.layout.slider().contains(c) {
            self.rotating = true;
            self.turn_character();
            true
        } else {
            false
        }
    }

    pub(super) fn mouse(&mut self, button: MouseButton, pressed: bool) {
        self.dirty = true;
        let index = match button {
            Left => 0,
            Right => 1,
            _ => return,
        };
        let pending = self.pointer.pending[index].take();
        if button == Left && !pressed {
            self.card_scroll.release();
            self.rotating = false;
            self.scrolling = None;
        }
        let Some(screen) = self.cursor else { return };
        if self.mode == Mode::Chat {
            if pressed && button == Left {
                let [channel, _, send] = self.layout.chat();
                if channel.contains(screen) {
                    self.chat.channel = (self.chat.channel + 1) % CHANNELS.len();
                } else if send.contains(screen) {
                    self.submit();
                }
            }
            return;
        }
        if self.mode != Mode::Inventory {
            return;
        }
        let revision = self.state.revision();
        let dragging = self.drag.map(|d| d.id);
        if pressed {
            self.craft.editing = false;
            self.item_hint = None;
            self.notice = None;
            self.pointer.focus = None;
            if button == Left {
                if let Some((id, pos)) = self.context {
                    if let Some(i) = self
                        .card_scroll
                        .press(&self.selection_card(id, pos), screen)
                    {
                        self.pointer.focus = Some(Control::Bar(i));
                        return;
                    }
                } else if self.begin_slide() {
                    return;
                }
            }
            if let Some(widget) = self.widget(screen) {
                if let Widget::Action(id, i) = widget {
                    self.pointer.focus = Some(Control::Action(id, i));
                }
                self.pointer.pending[index] = Some(Press {
                    widget,
                    intent: self.intent(widget),
                    start: screen,
                    revision,
                    dragging,
                });
            }
        } else if let Some(press) = pending
            && Some(press.widget) == self.widget(screen)
            && self.current_press(press, button == Right)
        {
            self.item_hint = None;
            self.notice = None;
            self.click(press, button, screen);
        }
    }

    fn click(&mut self, press: Press, button: MouseButton, screen: [f32; 2]) {
        match (press.widget, button) {
            (Widget::Dismiss(_), _) => self.context = None,
            (Widget::Action(id, _), Left) => {
                if let Some((_, origin)) = self.context {
                    self.card_click(id, origin, screen);
                }
            }
            (Widget::Tab(i), Left) => self.select(i),
            (Widget::Craft(b), Left) => self.craft_click(b),
            (Widget::Craft(craft::Button::Preference(id)), Right) => {
                self.cycle_preference(id, true)
            }
            (Widget::Portrait, Left) => self.inspect_click(press.intent.pick()),
            (Widget::Item(id, _), _) => self.item_click(id, button, screen),
            (Widget::Grid(page), Left) if self.drag.is_some() => self.finish_drag(page),
            (Widget::Header(page), Left) => self.header_click(page),
            (Widget::Background(_), _) => {
                // PlayerDashboardInventoryUI.cs:1407-1433. Only a completed
                // click on an outside handler can drop a carried item.
                if let Some(d) = self.stop_drag()
                    && button == Left
                    && d.revision == self.state.revision()
                    && self
                        .state
                        .item(d.id)
                        .and_then(|i| i.place)
                        .is_some_and(|p| p.page != self.state.nearby().page)
                {
                    self.apply(d.revision, self.quick_transfer(d.id));
                }
            }
            _ => {}
        }
    }

    fn header_click(&mut self, page: u8) {
        if page == self.state.hands().page {
            self.queue_item(PendingItem::HandsHeader);
        } else if page == self.state.nearby().page {
            self.set_mode(Mode::Closed);
        } else if let Some(owner) = self
            .layout
            .sections
            .iter()
            .find(|s| s.grid.page == page)
            .and_then(|s| s.owner)
        {
            self.apply(self.state.revision(), Action::Remove(owner));
        }
    }

    fn item_click(&mut self, id: ItemId, button: MouseButton, screen: [f32; 2]) {
        // onGrabbedItem / onSelectedItem use the modifier and the pointer
        // position at the click. Ctrl+RMB uses the same action as Inspect.
        let revision = self.state.revision();
        if self.control {
            if button == Left {
                self.apply(revision, self.quick_transfer(id));
            } else {
                self.check_action(id);
            }
        } else if button == Right {
            self.scrolling = None;
            self.rotating = false;
            self.pointer.clear();
            self.refresh_recipes();
            self.card_scroll
                .open(self.actions(id).iter().flatten().count());
            self.keep_new_screen();
            self.context = Some((id, screen));
        } else if let Some(c) = self.inventory_cursor()
            && let Some(item) = self.state.item(id)
            && let Some(r) = self.layout.item(item, &self.catalog)
            && let Some(place) = item.place
        {
            let s = self.layout.scale;
            let grab = [
                (c[0] - r.x + s) / self.layout.cell,
                (c[1] - r.y + s) / self.layout.cell,
            ];
            self.sounds.queue(item.kind, Cue::Inventory);
            self.drag = Some(Drag {
                id,
                origin: place,
                revision,
                turn: place.turn,
                grab,
            });
        }
    }
}
