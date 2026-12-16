//! Hold a menu action, point at a visible slot, click once to commit.
//! SDK c8f74c43 ControlsSettings.cs:447, PlayerUI.cs:2063–2076 and
//! PlayerLifeUI.cs:316–364, 1449–1532. See LICENSE.txt, THIRDPARTYNOTICES.txt.
mod input;
mod layout;
mod paint;

use crate::renderer::Renderer;
use layout::Layout;
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, Debug, clap::ValueEnum, Default)]
pub(crate) enum Binding {
    #[default]
    C,
    B,
    M,
    V,
    Y,
}
impl Binding {
    pub fn key(self) -> KeyCode {
        match self {
            Self::C => KeyCode::KeyC,
            Self::B => KeyCode::KeyB,
            Self::M => KeyCode::KeyM,
            Self::V => KeyCode::KeyV,
            Self::Y => KeyCode::KeyY,
        }
    }
}

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum Probe {
    Show,
    Pick,
}

#[derive(Default)]
pub(crate) struct Menu {
    layout: Option<Layout>,
    extent: [u32; 2],
    visible: bool,
    restore_capture: bool,
    hover: Option<usize>,
    dirty: bool,
}

impl Menu {
    pub fn is_open(&self) -> bool {
        self.visible
    }
    pub fn prepare(
        &mut self,
        r: &mut Renderer,
        names: &[String],
    ) -> Result<(), Box<dyn std::error::Error>> {
        if names.is_empty() {
            return Ok(());
        }
        let extent = r.dimensions();
        let ids = names.iter().map(String::as_str).collect::<Vec<_>>();
        // An unloaded face bank must never expose an unselectable icon.
        self.layout = Layout::new(extent, &ids, 0)
            .filter(|layout| layout.buttons().len() == names.len() && layout.faces().is_empty());
        self.extent = extent;
        self.hover = None;
        self.dirty = true;
        r.prepare_overlay(1 + names.len() * paint::ITEMS_PER_BUTTON)
    }

    pub fn open(&mut self, captured: bool) -> bool {
        if self.visible || self.layout.is_none() {
            return false;
        }
        self.visible = true;
        self.restore_capture = captured;
        self.hover = None;
        self.dirty = true;
        true
    }

    pub fn close(&mut self) -> bool {
        self.visible = false;
        self.hover = None;
        self.dirty = true;
        std::mem::take(&mut self.restore_capture)
    }

    pub fn point(&mut self, cursor: Option<[f32; 2]>) {
        if !self.visible {
            return;
        }
        let slot = cursor.and_then(|p| {
            self.layout
                .as_ref()?
                .buttons()
                .iter()
                .position(|b| b.contains(p))
        });
        self.dirty |= slot != self.hover;
        self.hover = slot;
    }

    pub fn click(&mut self) -> Option<(usize, bool)> {
        let slot = self.hover?;
        Some((slot, self.close()))
    }

    pub fn draw(&mut self, r: &mut Renderer, names: &[String]) {
        if !self.dirty {
            return;
        }
        let commands = r.overlay_items();
        commands.clear();
        if self.visible
            && let Some(layout) = &self.layout
        {
            paint::draw(commands, self.extent, layout.buttons(), names, self.hover);
        }
        self.dirty = false;
    }

    // Test driver supplies only a cursor position. Normal hit testing and
    // normal gesture dispatch must succeed for the captured result to match.
    pub fn probe_first(&mut self) -> bool {
        if !self.visible && !self.open(false) {
            return false;
        }
        let Some(rect) = self.layout.as_ref().and_then(|l| l.buttons().first()) else {
            return false;
        };
        self.point(Some([
            rect.x + rect.width * 0.5,
            rect.y + rect.height * 0.5,
        ]));
        self.hover == Some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> Menu {
        Menu {
            layout: Layout::new([1920, 1080], &["salute", "wave", "test_both"], 0),
            ..Menu::default()
        }
    }

    #[test]
    fn click_maps_to_actual_slot_and_consumes_only_one_selection() {
        let mut menu = menu();
        assert!(menu.open(true));
        assert!(!menu.open(false));
        menu.point(Some([960., 540.]));
        assert!(menu.click().is_none());
        assert!(menu.is_open());
        let target = menu.layout.as_ref().unwrap().buttons()[2];
        menu.point(Some([
            target.x + target.width / 2.,
            target.y + target.height / 2.,
        ]));
        assert_eq!(menu.click(), Some((2, true)));
        assert!(!menu.is_open());
        assert!(menu.click().is_none());
        assert!(!menu.close());
    }

    #[test]
    fn release_or_pointer_leave_does_not_play_and_does_not_steal_capture() {
        let mut menu = menu();
        assert!(menu.probe_first());
        menu.point(None);
        assert!(menu.click().is_none());
        assert!(!menu.close());
        assert!(menu.probe_first());
        assert!(!menu.close());
        assert!(menu.click().is_none());
        assert!(menu.open(true));
        assert!(menu.close());
        assert!(!Menu::default().open(false));
    }
}
