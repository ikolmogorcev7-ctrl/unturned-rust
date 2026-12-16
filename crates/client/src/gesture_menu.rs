//! Hold a menu action, point at a visible slot, click once to commit.
//! SDK c8f74c43 ControlsSettings.cs:447, PlayerUI.cs:2063–2076 and
//! PlayerLifeUI.cs:316–364, 1449–1532. See LICENSE.txt, THIRDPARTYNOTICES.txt.
mod input;
mod layout;
mod paint;
mod theme;

pub(crate) fn parse_scale(value: &str) -> Result<f32, &'static str> {
    value
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|v| (0.5..=2.).contains(v))
        .ok_or("Expected UI scale 0.5..2")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Gesture(usize),
    Face(usize),
}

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
    Center,
    Face,
    Cancel,
    Hover,
}

#[derive(Default)]
pub(crate) struct Menu {
    layout: Option<Layout>,
    extent: [u32; 2],
    visible: bool,
    restore_capture: bool,
    scale: Option<f32>,
    theme: Option<theme::Theme>,
    cursor: Option<[f32; 2]>,
    hover: Option<Target>,
    pressed: Option<Target>,
    dirty: bool,
}

impl Menu {
    pub fn load(
        args: &crate::Args,
        preview: Option<&mut crate::Preview>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let theme = match (&args.gesture_theme, &args.gesture_theme_sha256) {
            (Some(path), Some(key)) => Some(theme::Theme::load(
                path,
                key,
                preview.ok_or("Menu theme requires a player")?,
            )?),
            (None, None) => None,
            _ => return Err("Expected theme and SHA-256 together".into()),
        };
        Ok(Self {
            scale: args.ui_scale,
            theme,
            ..Self::default()
        })
    }
    fn custom_cursor(&self) -> bool {
        self.theme.is_some()
    }
    pub fn is_open(&self) -> bool {
        self.visible
    }
    pub fn prepare(
        &mut self,
        r: &mut Renderer,
        names: &[String],
    ) -> Result<(), Box<dyn std::error::Error>> {
        if names.is_empty() && self.theme.is_none() {
            return Ok(());
        }
        let extent = r.dimensions();
        let ids = names.iter().map(String::as_str).collect::<Vec<_>>();
        let count = self.theme.as_ref().map_or(0, |t| t.style.faces.len());
        self.layout = if let Some(scale) = self.scale {
            Layout::scaled(extent, &ids, count, scale)
        } else {
            Layout::new(extent, &ids, count)
        };
        self.extent = extent;
        self.hover = None;
        self.pressed = None;
        self.cursor = None;
        self.dirty = true;
        let capacity = 3 + names.len() * paint::ITEMS_PER_BUTTON + 4 * count;
        if let Some(theme) = &self.theme {
            r.prepare_overlay(capacity, theme::SIDE, theme::SIDE, &theme.rgba)
        } else {
            r.prepare_overlay(capacity, 1, 1, &[255; 4])
        }
    }

    pub fn open(&mut self, captured: bool) -> bool {
        if self.visible || self.layout.is_none() {
            return false;
        }
        self.visible = true;
        self.restore_capture = captured;
        self.cursor = Some(self.extent.map(|s| s as f32 * 0.5));
        self.pressed = None;
        self.hover = None;
        self.dirty = true;
        true
    }

    pub fn close(&mut self) -> bool {
        self.visible = false;
        self.pressed = None;
        self.cursor = None;
        self.hover = None;
        self.dirty = true;
        std::mem::take(&mut self.restore_capture)
    }

    pub fn point(&mut self, cursor: Option<[f32; 2]>) {
        if !self.visible {
            return;
        }
        let slot = cursor.and_then(|p| {
            let layout = self.layout.as_ref()?;
            layout
                .buttons()
                .iter()
                .position(|b| b.contains(p))
                .map(Target::Gesture)
                .or_else(|| {
                    layout
                        .faces()
                        .iter()
                        .take(self.theme.as_ref()?.selectable)
                        .position(|b| b.contains(p))
                        .map(Target::Face)
                })
        });
        self.dirty |= slot != self.hover || (self.custom_cursor() && self.cursor != cursor);
        self.cursor = cursor;
        self.hover = slot;
    }

    fn press(&mut self) {
        self.pressed = self.hover;
        self.dirty = true;
    }

    fn click(&mut self) -> Option<(Target, bool)> {
        self.dirty = true;
        let target = self.pressed.take()?;
        if self.hover != Some(target) {
            return None;
        }
        Some((target, self.close()))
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
            if let Some(t) = &self.theme {
                paint::styled(commands, self, layout, names, t);
            } else {
                let hot = match self.hover {
                    Some(Target::Gesture(i)) => Some(i),
                    _ => None,
                };
                paint::draw(commands, self.extent, layout.buttons(), names, hot);
            }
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
        self.hover == Some(Target::Gesture(0))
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
        menu.press();
        assert_eq!(menu.click(), Some((Target::Gesture(2), true)));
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

    #[test]
    fn cancelled_drag_and_focus_loss_drop_press() {
        let mut m = menu();
        assert!(m.probe_first());
        m.press();
        m.point(None);
        assert!(m.click().is_none());
        assert!(m.probe_first());
        m.press();
        m.close();
        assert!(m.probe_first());
        assert!(m.click().is_none());
    }
    #[test]
    fn physical_scale_matches_the_two_references() {
        for (s, w) in [(1., 150.), (1.5, 225.)] {
            let l = Layout::scaled([3440, 1440], &["wave", "point"], 32, s).unwrap();
            assert_eq!(l.buttons()[0].width, w);
            assert_eq!(l.buttons()[0].y, 720. - 55. * s);
            assert_eq!(l.faces()[8].x, 1720. - 230. * s);
            assert!(l.buttons()[1].contains([1720. + 85. * s, 720.]));
        }
        assert_eq!(parse_scale("1,000"), Ok(1.));
        for v in ["NaN", "0.49", "2.1", "inf"] {
            assert!(parse_scale(v).is_err());
        }
    }
}
