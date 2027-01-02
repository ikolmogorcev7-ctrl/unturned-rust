//! Hold a menu action, point at a visible slot, click once to commit.
//! SDK c8f74c43 ControlsSettings.cs:447, PlayerUI.cs:2063–2076 and
//! PlayerLifeUI.cs:316–364, 1449–1532. See LICENSE.txt, THIRDPARTYNOTICES.txt.
pub(crate) mod cursor;
mod input;
pub(crate) mod layout;
pub(crate) mod paint;
pub(crate) mod theme;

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
    face_layout: Option<Layout>,
    faces_only: bool,
    extent: [u32; 2],
    visible: bool,
    restore_capture: bool,
    scale: Option<f32>,
    theme: Option<theme::Theme>,
    native_cursor: Option<winit::window::CustomCursor>,
    cursor: Option<[f32; 2]>,
    hover: Option<Target>,
    pressed: Option<Target>,
    dirty: bool,
    hint: Option<crate::interaction::Hint>,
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
    pub(crate) fn theme_mut(&mut self) -> Option<&mut theme::Theme> {
        self.theme.as_mut()
    }
    pub(crate) fn theme(&self) -> Option<&theme::Theme> {
        self.theme.as_ref()
    }
    pub(crate) fn invalidate(&mut self) {
        self.dirty = true;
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
        interaction_hints: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if names.is_empty() && self.theme.is_none() {
            if !interaction_hints {
                return Ok(());
            }
            self.extent = r.dimensions();
            self.dirty = true;
            return r.prepare_overlay(3, 1, 1, &[255; 4], false);
        }
        let extent = r.dimensions();
        let ids = names.iter().map(String::as_str).collect::<Vec<_>>();
        let count = self.theme.as_ref().map_or(0, |t| t.style.faces.len());
        let build = |keys: &[&str]| match self.scale {
            Some(scale) => Layout::scaled(extent, keys, count, scale),
            None => Layout::new(extent, keys, count),
        };
        self.layout = build(&ids);
        // Precompute both layouts on resize. Even a large custom list with
        // a grid fallback must not shrink or disable the independent face ring.
        self.face_layout = if count > 0 { build(&[]) } else { None };
        self.extent = extent;
        self.hover = None;
        self.pressed = None;
        self.cursor = None;
        self.dirty = true;
        let capacity = 3 + names.len() * paint::ITEMS_PER_BUTTON + 4 * count;
        if let Some(theme) = &self.theme {
            r.prepare_overlay(
                capacity,
                theme.width,
                (theme.rgba.len() / (theme.width as usize * 4)) as u32,
                &theme.rgba,
                true,
            )
        } else {
            r.prepare_overlay(capacity, 1, 1, &[255; 4], true)
        }
    }

    pub(crate) fn faces_only(&self) -> bool {
        self.faces_only
    }
    pub(crate) fn has_face_ring(&self) -> bool {
        self.face_layout.is_some()
    }

    fn active_layout(&self) -> Option<&Layout> {
        if self.faces_only {
            self.face_layout.as_ref()
        } else {
            self.layout.as_ref()
        }
    }

    fn set_context(&mut self, stance: native_engine::PlayerStance, hands_busy: bool) {
        let faces_only = !crate::held_actions::gestures_allowed(stance, hands_busy);
        if self.faces_only != faces_only {
            self.faces_only = faces_only;
            // Do not commit a press made in the previous layout on release.
            self.pressed = None;
            self.point(self.cursor);
            self.dirty = true;
        }
    }

    pub fn open(&mut self, captured: bool) -> bool {
        if self.visible || self.active_layout().is_none() {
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
            let layout = self.active_layout()?;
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
        self.dirty |= slot != self.hover || (self.software_cursor() && self.cursor != cursor);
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

    pub fn draw(
        &mut self,
        r: &mut Renderer,
        names: &[String],
        hint: Option<crate::interaction::Hint>,
        draw_hud: impl FnOnce(&mut Vec<[u32; 32]>, &theme::Theme),
    ) {
        self.dirty |= self.hint != hint;
        self.hint = hint;
        if !self.dirty {
            return;
        }
        let commands = r.overlay_items(self.visible);
        commands.clear();
        if self.visible
            && let Some(layout) = self.active_layout()
        {
            if let Some(t) = &self.theme {
                draw_hud(commands, t);
                paint::styled(commands, self, layout, names, t);
            } else {
                let hot = match self.hover {
                    Some(Target::Gesture(i)) => Some(i),
                    _ => None,
                };
                paint::draw(commands, self.extent, layout.buttons(), names, hot);
            }
        }
        if !self.visible
            && let Some(hint) = hint
        {
            paint::hint(
                commands,
                self.extent,
                hint,
                self.scale.unwrap_or(1.),
                self.theme.as_ref(),
            );
        }
        self.dirty = false;
    }

    // Test driver supplies only a cursor position. Normal hit testing and
    // normal gesture dispatch must succeed for the captured result to match.
    pub fn probe_first(&mut self) -> bool {
        if !self.visible && !self.open(false) {
            return false;
        }
        let Some(rect) = self.active_layout().and_then(|l| l.buttons().first()) else {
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
    fn gesture_menu_blocks_held_space_for_both_movement_and_stance() {
        use crate::{
            player_tick::KeyboardSample,
            stance_controls::{StanceControls, StanceKey},
            vision::VisionInput,
        };
        use native_engine::{
            Player, PlayerStance, Simulator, World,
            simulation::{PlayerTick, Session},
        };
        use std::{collections::HashSet, time::Duration};
        use winit::keyboard::KeyCode::Space;
        let mut menu = menu();
        let mut keys = HashSet::new();
        let mut jump = false;
        let mut stance = StanceControls::default();
        let mut world = World::demo(7, 0);
        world.obstacles.clear();
        let sim = Simulator::new(1).unwrap();
        let mut player = Player::spawn([0.; 3]);
        let mut life = Default::default();
        let mut gestures = Default::default();
        let mut jumps = Vec::new();
        for tick in 1..=12 {
            match tick {
                1 => stance.key_event(StanceKey::Crouch, true, Duration::ZERO),
                2 => {
                    // Space down, then C before sampling. Opening the wheel
                    // clears the edge but Space is still physically held.
                    keys.insert(Space);
                    menu.set_context(player.stance(), false);
                    assert!(menu.open(true));
                    jump = false;
                }
                3 => assert!(keys.remove(&Space)),
                4 => assert!(menu.close()),
                8 => {
                    keys.insert(Space);
                    jump = true;
                }
                9 => assert!(keys.remove(&Space)),
                _ => {}
            }
            let (input, desired) = KeyboardSample {
                keys: &keys,
                controls: VisionInput::new(Some(7)).controls,
                yaw: 0.,
                pitch: 0.,
                blocked: menu.is_open(),
            }
            .sample(&mut jump, &mut stance, &player, tick);
            let result = Session::advance_player(
                PlayerTick {
                    lean: None,
                    tick,
                    input: input.movement,
                    ladder: input.ladder,
                    desired,
                    direction: input.direction,
                    world: &mut world,
                    simulator: &sim,
                    scene: Default::default(),
                    attached: false,
                },
                &mut player,
                &mut life,
                &mut gestures,
                None,
                None,
            )
            .unwrap();
            assert!(!jump);
            assert_eq!(input.movement.jump, tick == 8);
            let expected = if tick < 8 {
                PlayerStance::Crouch
            } else {
                PlayerStance::Stand
            };
            assert_eq!(player.stance(), expected, "tick {tick}");
            assert_eq!(desired, expected, "tick {tick}");
            if result.movement.jumped {
                jumps.push(tick);
            }
        }
        assert_eq!(jumps, [8]);
    }

    #[test]
    fn respawn_after_gesture_menu_forgets_the_press_and_restores_its_cursor_mode() {
        for captured in [false, true] {
            let mut menu = menu();
            let mut inputs = crate::platform_input::Inputs::default();
            assert!(menu.open(captured));
            menu.point(Some([960., 500.]));
            menu.press();
            inputs.closed_on_death(false, menu.close());
            assert!(!menu.is_open());
            assert!(menu.click().is_none());
            inputs.closed_on_death(false, menu.close());
            assert_eq!(inputs.take_recapture(true), captured);
            assert!(!inputs.take_recapture(true));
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
    fn with_faces() -> Menu {
        let style = serde_json::from_value(serde_json::json!({
            "schema":1,"sha256":"a3".repeat(32),"buttons":vec![[0,0,20,20];3],
            "cursor":[0,0,20,20],"lock":[0,0,20,20],"faces":vec![[0,0,16,16];32],"labels":[]
        }))
        .unwrap();
        let size = [1920, 1080];
        Menu {
            extent: size,
            layout: Layout::new(size, &["wave"], 32),
            face_layout: Layout::new(size, &[], 32),
            theme: Some(theme::Theme {
                width: theme::SIDE,
                face_origin: [96, 0],
                style,
                rgba: vec![],
                selectable: 16,
                swatch: [1.; 4],
            }),
            ..Menu::default()
        }
    }

    #[test]
    fn busy_hands_keep_faces_selectable_and_never_commit_a_hidden_gesture() {
        use native_engine::PlayerStance::*;
        let mut m = with_faces();
        assert!(m.probe_first());
        m.press();
        m.set_context(Stand, true);
        assert!(m.is_open());
        assert!(m.click().is_none());
        assert!(m.active_layout().unwrap().buttons().is_empty());
        assert_eq!(m.active_layout().unwrap().faces().len(), 32);
        assert!(!m.probe_first());
        m.point(Some([750., 540.]));
        m.press();
        assert_eq!(m.click(), Some((Target::Face(8), false)));
        m.set_context(Crouch, true);
        assert!(!m.probe_first());
        m.set_context(Prone, false);
        assert!(!m.probe_first());
        m.set_context(Stand, false);
        assert!(m.probe_first());
        m.press();
        assert_eq!(m.click(), Some((Target::Gesture(0), false)));
    }

    #[test]
    fn prone_ring_keeps_faces_and_locks_but_cancels_stale_gesture_presses() {
        use native_engine::PlayerStance::*;
        let mut m = with_faces();
        assert!(m.open(true));
        m.point(Some([960., 500.]));
        assert_eq!(m.hover, Some(Target::Gesture(0)));
        m.press();
        m.set_context(Prone, false);
        assert!(m.active_layout().unwrap().buttons().is_empty());
        assert_eq!(m.active_layout().unwrap().faces().len(), 32);
        assert!(m.is_open() && m.hover.is_none() && m.pressed.is_none());
        assert!(m.click().is_none());
        m.press();
        assert!(m.click().is_none());
        let locked = m.active_layout().unwrap().faces()[16];
        m.point(Some([locked.x + 20., locked.y + 20.]));
        assert!(m.hover.is_none());
        m.point(Some([750., 540.]));
        m.press();
        assert_eq!(m.click(), Some((Target::Face(8), true)));
        assert!(m.open(true));
        m.point(Some([960., 500.]));
        m.press();
        m.set_context(Crouch, false);
        assert_eq!(m.hover, Some(Target::Gesture(0)));
        assert!(m.click().is_none());
        m.press();
        assert_eq!(m.click(), Some((Target::Gesture(0), true)));
        let mut empty = menu();
        empty.set_context(Prone, false);
        assert!(!empty.open(true));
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
