//! PlayerDashboardUI and PlayerDashboard*UI use independent fullscreen boxes.
//! SDK c8f74c43 SleekFullscreenOverlay.cs:15-27, GlazierElementBase.cs:480-541.
use super::*;

use winit::keyboard::KeyCode;

// ControlsSettings.cs:417–421. Tab toggles the dashboard as a whole.
// Each page has a separate shortcut, also used to switch while open.
pub(super) const TABS: [(KeyCode, &str); 4] = [
    (KeyCode::KeyG, "Inventory [G]"),
    (KeyCode::KeyY, "Craft [Y]"),
    (KeyCode::KeyU, "Skills [U]"),
    (KeyCode::KeyM, "Information [M]"),
];

pub(super) fn shortcut(key: KeyCode) -> Option<usize> {
    TABS.iter().position(|&(binding, _)| binding == key)
}
const SPEED: f32 = 20.;
const END: f32 = 0.999;

#[derive(Default)]
pub(super) struct Motion {
    pub selected: usize,
    pub bar: f32,
    pub pages: [f32; TABS.len()],
    last: Option<Instant>,
}

fn step(value: &mut f32, visible: bool, dt: f32) -> bool {
    let target = if visible { 1. } else { 0. };
    if *value == target {
        return false;
    }
    *value += (target - *value) * (dt * SPEED).min(1.);
    if (target - *value).abs() <= 1. - END {
        *value = target;
    }
    true
}

impl Motion {
    // Chat and death hide every slide immediately. Tab still reopens
    // the same page (PlayerDashboardUI.close).
    pub fn hide(&mut self) {
        *self = Self {
            selected: self.selected,
            ..Self::default()
        };
    }
    pub fn restart_clock(&mut self, now: Instant) {
        self.last = Some(now);
    }
    pub fn advance(&mut self, now: Instant, open: bool) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        let dt = now.saturating_duration_since(last).as_secs_f32();
        let mut changed = step(&mut self.bar, open, dt);
        for (i, progress) in self.pages.iter_mut().enumerate() {
            changed |= step(progress, open && self.selected == i, dt);
        }
        self.last = changed.then_some(now);
        changed
    }
    pub fn visible(&self) -> bool {
        self.bar > 0. || self.pages.iter().any(|&v| v > 0.)
    }
    pub fn offset(&self, i: usize, height: f32) -> f32 {
        ((1. - self.pages[i]) * height).round()
    }
    pub fn button(&self, i: usize, l: &Layout) -> Rect {
        let s = l.scale;
        let column = (l.size[0] - 20. * s) / TABS.len() as f32;
        let width = column
            - if i == 0 || i + 1 == TABS.len() {
                5.
            } else {
                10.
            } * s;
        layout::rect(
            (if i == 0 { 10. } else { 15. }) * s + i as f32 * column,
            10. * s - ((1. - self.bar) * l.size[1]).round(),
            width,
            50. * s,
        )
    }
}

impl Panel {
    pub(super) fn select(&mut self, index: usize) {
        self.switch_page(index, None);
    }
    pub(super) fn select_recipe(&mut self, product: DefinitionId) {
        self.switch_page(1, Some(product));
    }
    fn switch_page(&mut self, index: usize, recipe: Option<DefinitionId>) {
        self.keep_new_screen();
        if index == self.motion.selected {
            self.set_mode(Mode::Closed);
        } else {
            self.stop_drag();
            self.context = None;
            self.notice = None;
            self.pointer.clear();
            self.rotating = false;
            self.scrolling = None;
            self.item_hint = None;
            self.motion.selected = index;
            self.enter_page(recipe);
            self.motion.restart_clock(Instant::now());
            self.dirty = true;
        }
    }
    pub(super) fn inventory_cursor(&self) -> Option<[f32; 2]> {
        if self.mode != Mode::Inventory || self.motion.selected != 0 {
            return None;
        }
        let [x, y] = self.cursor?;
        Some([x, y - self.motion.offset(0, self.layout.size[1])])
    }
}
