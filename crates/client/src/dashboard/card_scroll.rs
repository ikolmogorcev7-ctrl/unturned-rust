//! The selection frame is detached from the moving inventory page.
//! Store offsets in logical units. Hit testing and scissors use physical pixels.
use super::{details::Card, layout::rect, *};
use winit::event::MouseScrollDelta;

const HEIGHT: f32 = 150.;
const STEP: f32 = 40.;
const TRACK: f32 = HEIGHT - 20.;

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct View {
    height: f32,
    pub offset: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Area {
    pub mask: Rect,
    pub bar: Option<(Rect, Rect)>,
}

impl Area {
    fn hit(self, cursor: [f32; 2]) -> bool {
        self.mask.contains(cursor)
            || self
                .bar
                .is_some_and(|(t, b)| t.contains(cursor) || b.contains(cursor))
    }
}

impl View {
    fn limit(self) -> f32 {
        (self.height - HEIGHT).max(0.)
    }
    pub fn resize(&mut self, height: f32) {
        self.height = height;
        self.offset = self.offset.min(self.limit());
    }
    pub fn area(self, bounds: Rect) -> Area {
        let s = bounds.height / HEIGHT;
        if self.limit() <= 0.01 {
            return Area {
                mask: bounds,
                bar: None,
            };
        }
        let x = bounds.x + bounds.width - 20. * s;
        let y = bounds.y + TRACK * self.offset / self.height * s;
        let h = (20. + TRACK * HEIGHT / self.height) * s;
        Area {
            mask: Rect {
                width: bounds.width - 30. * s,
                ..bounds
            },
            bar: Some((
                rect(x + 7. * s, bounds.y + 10. * s, 6. * s, TRACK * s),
                rect(x, y, 20. * s, h),
            )),
        }
    }
}

#[derive(Clone, Copy)]
enum Grip {
    Pending,
    Content,
    Thumb,
    Track,
    FirstFrame,
    TrackStopped,
}

#[derive(Clone, Copy)]
struct Hold {
    view: usize,
    grip: Grip,
    origin: [f32; 2],
    last: [f32; 2],
    offset: f32,
}

#[derive(Default)]
pub(super) struct Scroll {
    pub views: [View; 2],
    hold: Option<Hold>,
    pending_wheel: f32,
}

impl Scroll {
    pub fn open(&mut self, actions: usize) {
        // Only the description receives ScrollToTop. The existing list
        // position is clamped against the new action count on opening.
        self.release();
        self.pending_wheel = 0.;
        self.views[0] = View::default();
        self.views[1].resize((STEP * actions as f32 - 10.).max(0.));
    }

    pub fn release(&mut self) {
        self.hold = None;
    }

    pub fn pressed_bar(&self) -> Option<usize> {
        self.hold
            .filter(|h| !matches!(h.grip, Grip::Pending | Grip::Content))
            .map(|h| h.view)
    }

    // Only the scrollbar takes exclusive ownership of the click.
    pub fn press(&mut self, card: &Card, cursor: [f32; 2]) -> Option<usize> {
        self.release();
        for (index, bounds) in [card.info, card.actions].into_iter().enumerate() {
            let view = self.views[index];
            let area = view.area(bounds);
            let Some((track, thumb)) = area.bar else {
                continue;
            };
            let grip = if thumb.contains(cursor) {
                Grip::Thumb
            } else if track.contains(cursor) {
                Grip::Track
            } else if area.mask.contains(cursor) {
                Grip::Pending
            } else {
                continue;
            };
            self.hold = Some(Hold {
                view: index,
                grip,
                origin: cursor,
                last: cursor,
                offset: view.offset,
            });
            if matches!(grip, Grip::Track) {
                self.frame(card, cursor);
                if let Some(h) = &mut self.hold {
                    h.grip = Grip::FirstFrame;
                }
            }
            return self.pressed_bar();
        }
        None
    }

    fn frame(&mut self, card: &Card, cursor: [f32; 2]) -> bool {
        let Some(h) = &mut self.hold else {
            return false;
        };
        let view = &mut self.views[h.view];
        let bounds = [card.info, card.actions][h.view];
        let Some((_, thumb)) = view.area(bounds).bar else {
            self.hold = None;
            return false;
        };
        let scale = bounds.height / HEIGHT;
        let old = view.offset;
        let moved = cursor != h.last;
        h.last = cursor;
        let target = match h.grip {
            Grip::Pending => {
                let dx = cursor[0] - h.origin[0];
                let dy = cursor[1] - h.origin[1];
                if dx * dx + dy * dy >= 25. {
                    // ScrollRect.OnBeginDrag starts here, not on button down.
                    h.grip = Grip::Content;
                    h.origin = cursor;
                    h.offset = old;
                }
                return false;
            }
            Grip::FirstFrame => {
                // The initial click already moved the content. The repeat
                // coroutine waits for the end of the first frame.
                h.grip = if moved {
                    Grip::TrackStopped
                } else {
                    Grip::Track
                };
                return false;
            }
            Grip::TrackStopped => return false,
            Grip::Track => {
                if moved {
                    // Stop paging, but keep the pressed sprite until pointer up.
                    h.grip = Grip::TrackStopped;
                    return false;
                }
                if thumb.contains(h.origin) {
                    return false;
                }
                let step = view.limit() * HEIGHT / view.height;
                old + if h.origin[1] < thumb.y { -step } else { step }
            }
            _ if !moved => return false,
            Grip::Content => h.offset - (cursor[1] - h.origin[1]) / scale,
            Grip::Thumb => h.offset + (cursor[1] - h.origin[1]) * view.height / (TRACK * scale),
        };
        view.offset = target.clamp(0., view.limit());
        old != view.offset
    }

    fn wheel(&mut self, card: &Card, cursor: [f32; 2], amount: f32) -> bool {
        for (view, bounds) in self.views.iter_mut().zip([card.info, card.actions]) {
            if view.area(bounds).hit(cursor) {
                let old = view.offset;
                view.offset = (old - amount).clamp(0., view.limit());
                return old != view.offset;
            }
        }
        false
    }
}

impl Panel {
    pub(super) fn card_frame(&mut self) {
        // Windows can deliver the wheel before the matching cursor movement.
        // Sample both together, after drag, using the current frame's position.
        let amount = std::mem::take(&mut self.card_scroll.pending_wheel);
        if self.card_scroll.hold.is_none() && amount == 0. {
            return;
        }
        let (Some((id, pos)), Some(cursor)) = (self.context, self.cursor) else {
            self.card_scroll.release();
            return;
        };
        let card = self.selection_card(id, pos);
        self.dirty |= self.card_scroll.frame(&card, cursor);
        if amount != 0. {
            self.dirty |= self.card_scroll.wheel(&card, cursor, amount);
        }
    }

    pub(super) fn wheel(&mut self, delta: MouseScrollDelta) {
        // Keep physical deltas in pixels. Converting to cells and back
        // moves an integer scroll across a row boundary for some offsets.
        let scale = self.layout.scale;
        let (amount, pixels) = match delta {
            MouseScrollDelta::LineDelta(_, y) => (STEP * y, STEP * y * scale),
            MouseScrollDelta::PixelDelta(v) => {
                let y = v.y as f32;
                (y / scale, y)
            }
        };
        if !pixels.is_finite() || pixels == 0. || !amount.is_finite() {
            return;
        }
        if self.context.is_some() {
            let total = self.card_scroll.pending_wheel + amount;
            if total.is_finite() {
                self.card_scroll.pending_wheel = total;
            }
            // Even the backdrop consumes the event. Never chain unused
            // wheel distance to a column behind the modal.
            return;
        }
        if let Some(cursor) = self.craft_cursor() {
            let layout = self.craft_layout();
            if layout.rows.contains(cursor) {
                self.craft.scroll(-pixels.signum() as isize, layout.count);
                self.dirty = true;
            }
        } else if let Some(cursor) = self.inventory_cursor()
            && self.layout.wheel(cursor, pixels)
        {
            self.scrolling = None;
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::tests::panel;
    use winit::event::MouseButton::{Left, Right};

    fn sample(scale: f32) -> Panel {
        let mut p = panel();
        p.layout = Layout::new([1920, 1080], scale, &p.state);
        p.context = Some((2, [465. * scale, 171. * scale]));
        p.card_scroll.open(5);
        p.card_scroll.views[0].resize(253.99);
        p.layout.limit = [200., 200.];
        p
    }
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.002, "{a} != {b}");
    }
    fn wheel(p: &mut Panel, cursor: [f32; 2], lines: f32) {
        p.cursor = Some(cursor.map(|v| v * p.layout.scale));
        p.wheel(MouseScrollDelta::LineDelta(0., lines));
        p.card_frame();
    }
    fn offset(p: &Panel, i: usize) -> f32 {
        p.card_scroll.views[i].offset
    }
    #[test]
    fn wheel_and_motion_in_one_frame_use_the_final_area_once() {
        let mut p = sample(1.);
        let down = MouseScrollDelta::LineDelta(0., -1.);
        let icon = Some([310., 105.]);
        let text = Some([580., 105.]);
        p.cursor = icon;
        p.wheel(down);
        p.cursor = text;
        p.card_frame();
        p.card_frame();
        near(offset(&p, 0), 40.);
        p.wheel(down);
        p.cursor = icon;
        p.card_frame();
        near(offset(&p, 0), 40.);
        p.cursor = text;
        p.wheel(down);
        p.wheel(down);
        p.card_frame();
        near(offset(&p, 0), 103.99);
        p.wheel(down);
        p.card_scroll.open(5);
        p.card_scroll.views[0].resize(253.99);
        p.card_frame();
        near(offset(&p, 0), 0.);
        p.wheel(down);
        p.cursor = None;
        p.card_frame();
        p.cursor = text;
        p.card_frame();
        near(offset(&p, 0), 0.);
        assert_eq!(p.layout.scroll, [0., 0.]);
    }

    #[test]
    fn modal_consumes_wheel_even_at_an_edge_or_above_a_gap() {
        for scale in [1., 1.25] {
            let mut p = sample(scale);
            for (delta, want) in [
                (-1., 40.),
                (-1., 80.),
                (-1., 103.99),
                (-1., 103.99),
                (1., 63.99),
                (0.5, 43.99),
            ] {
                wheel(&mut p, [470., 31.], delta);
                near(offset(&p, 0), want);
                near(offset(&p, 1), 0.);
            }
            for at in [
                [675., 56.],
                [684., 30.],
                [260., 75.],
                [45., 434.],
                [740., 140.],
                [465., 171.],
            ] {
                wheel(&mut p, at, -1.);
                near(offset(&p, 0), 43.99);
                near(offset(&p, 1), 0.);
            }
            wheel(&mut p, [470., 191.], -1.);
            near(offset(&p, 1), 40.);
            near(offset(&p, 0), 43.99);
            wheel(&mut p, [484., 211.], 1.);
            near(offset(&p, 1), 0.);
            assert_eq!(p.layout.scroll, [0., 0.]);
            assert!(p.context.is_some());
            p.context = None;
            wheel(&mut p, [470., 31.], -1.);
            // The description was over a tab. Only the list accepts this wheel.
            assert_eq!(p.layout.scroll, [0., 0.]);
            wheel(&mut p, [470., 191.], -1.);
            near(p.layout.scroll[0], 40. * scale);
            near(p.layout.scroll[1], 0.);
        }
    }

    #[test]
    fn moving_off_the_track_stops_paging_but_keeps_focus_until_deselection() {
        let mut p = sample(1.);
        let bar = pointer::Control::Bar(0);
        p.cursor = Some([690., 154.]);
        p.mouse(Right, true);
        assert_eq!(p.control_sprite(bar, false), 0);
        p.mouse(Right, false);
        p.mouse(Left, true);
        near(offset(&p, 0), 61.414);
        p.cursor = Some([400., 70.]);
        for _ in 0..3 {
            p.card_frame();
            near(offset(&p, 0), 61.414);
            assert_eq!(p.control_sprite(bar, false), 2);
        }
        p.mouse(Left, false);
        assert_eq!(p.control_sprite(bar, false), 1);
        p.mouse(Left, true);
        assert_eq!(p.control_sprite(bar, false), 0);
        p.mouse(Left, false);
        assert!(p.context.is_some());
    }

    #[test]
    fn thumb_drag_preserves_grip_even_outside_and_already_on_limit() {
        for scale in [1., 1.25] {
            let mut p = sample(scale);
            p.cursor = Some([690. * scale, 37. * scale]);
            p.mouse(Left, true);
            assert_eq!(p.card_scroll.pressed_bar(), Some(0));
            for dy in [1., 43., 121., -8.] {
                p.cursor = Some([70. * scale, (37. + dy) * scale]);
                p.card_frame();
                near(offset(&p, 0), (dy * 253.99 / 130.).clamp(0., 103.99));
            }
            p.mouse(Left, false);
            p.cursor = Some([690. * scale, 100. * scale]);
            p.card_frame();
            near(offset(&p, 0), 0.);
            assert!(p.context.is_some());
        }
    }

    #[test]
    fn track_click_and_reopening_only_keep_an_overflowing_action_list() {
        let mut p = sample(1.);
        for (x, y, i, want) in [(690., 154., 0, 61.414), (650., 314., 1, 31.57895)] {
            p.cursor = Some([x, y]);
            p.mouse(Left, true);
            near(offset(&p, i), want);
            p.card_frame();
            near(offset(&p, i), want);
            // The description track is still exposed. The actions thumb
            // already covers the original point.
            p.card_frame();
            near(offset(&p, i), if i == 0 { 103.99 } else { want });
            p.mouse(Left, false);
        }
        p.card_scroll.open(5);
        near(offset(&p, 0), 0.);
        near(offset(&p, 1), 31.57895);
        p.card_scroll.open(4);
        p.card_scroll.open(5);
        near(offset(&p, 1), 0.);
        p.card_scroll.views[0].resize(157.4);
        p.cursor = Some([690., 154.]);
        p.mouse(Left, true);
        near(offset(&p, 0), 0.);
        p.mouse(Left, false);
        wheel(&mut p, [690., 154.], -1.);
        near(offset(&p, 0), 7.4);
    }

    #[test]
    fn held_threshold_uses_physical_pixels_and_wheel_does_not_change_the_origin() {
        for scale in [1., 1.25] {
            let mut p = sample(scale);
            p.cursor = Some([470. * scale, 100. * scale]);
            p.mouse(Left, true);
            for delta in [4., 5., 25.] {
                p.cursor = Some([470. * scale, 100. * scale - delta]);
                p.card_frame();
                near(offset(&p, 0), (delta - 5.).max(0.) / scale);
            }
            p.wheel(MouseScrollDelta::LineDelta(0., -1.));
            p.cursor = Some([470. * scale, 100. * scale - 26.]);
            p.card_frame();
            near(offset(&p, 0), 40. + 21. / scale);
            p.cursor = Some([470. * scale, 100. * scale - 27.]);
            p.card_frame();
            near(offset(&p, 0), 22. / scale);
            p.mouse(Left, false);
            p.mouse(Right, true);
            p.cursor = Some([470. * scale, 30. * scale]);
            p.card_frame();
            near(offset(&p, 0), 22. / scale);
            p.mouse(Right, false);
            assert!(p.context.is_some());
        }
    }
}
