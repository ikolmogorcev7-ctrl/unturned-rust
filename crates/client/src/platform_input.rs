//! Client-side input timeline. Only this adapter knows winit. The engine
//! receives commands in simulation order, never a borrow of an OS event.
//! Window lifecycle and presentation are not delayed by the gameplay queue.
use super::{
    ActiveEventLoop, App, ElementState, KeyCode, MouseButton, PhysicalKey, PlayerStance, StanceKey,
    WindowEvent, held_actions,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

// At 8 kHz, one 60 Hz interval receives about 134 raw mouse reports.
// Preserve down/up and intermediate moves (including cancelled drags).
const CAPACITY: usize = 1024;
mod cursor;
mod look;

#[derive(PartialEq, Debug)]
enum MouseAction {
    Capture,
    Use,
    Ignore,
}

fn mouse_action(captured: bool, climbing: bool, button: MouseButton, pressed: bool) -> MouseAction {
    if !captured && pressed {
        if button == MouseButton::Left {
            MouseAction::Capture
        } else {
            MouseAction::Ignore
        }
    } else if !pressed || !climbing {
        MouseAction::Use
    } else {
        MouseAction::Ignore
    }
}

enum Edge {
    // The following raw motion may belong to a menu or a released cursor.
    CaptureKey(WindowEvent),
    Pointer((f64, f64)),
    Window(WindowEvent),
}
pub(super) struct Inputs {
    queue: VecDeque<(Duration, Edge)>,
    pub overflows: u64,
    respawn: bool,
    recapture: bool,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            queue: VecDeque::with_capacity(CAPACITY),
            overflows: 0,
            respawn: false,
            recapture: false,
        }
    }
}
impl Inputs {
    // All keyboard and mouse events up to this tick's deadline still
    // belong to the dead player. Enter requests one exclusive turn.
    fn dead_key(
        &mut self,
        key: PhysicalKey,
        state: ElementState,
        repeat: bool,
        synthetic: bool,
        scripted: bool,
    ) -> bool {
        if state != ElementState::Pressed || repeat || synthetic {
            return false;
        }
        self.respawn |= !scripted && key == PhysicalKey::Code(KeyCode::Enter);
        key == PhysicalKey::Code(KeyCode::Escape)
    }

    fn lose_focus(&mut self) {
        self.respawn = false;
        self.recapture = false;
    }

    pub(super) fn take_respawn(&mut self) -> bool {
        std::mem::take(&mut self.respawn)
    }

    // Closing an overlay at death releases its UI state immediately. Keep
    // only the previous cursor mode until a successful respawn or focus loss.
    pub(super) fn closed_on_death(&mut self, dashboard: bool, menu: bool) {
        self.recapture |= dashboard || menu;
    }

    pub(super) fn take_recapture(&mut self, focused: bool) -> bool {
        std::mem::take(&mut self.recapture) && focused
    }

    fn push(&mut self, time: Duration, edge: Edge) -> bool {
        if self.queue.len() >= CAPACITY {
            // Dropping just a release would leave a physical input latched.
            self.queue.clear();
            self.overflows = self.overflows.saturating_add(1);
            return false;
        }
        let time = self.queue.back().map_or(time, |(last, _)| time.max(*last));
        self.queue.push_back((time, edge));
        true
    }
    fn pop(&mut self, end: Duration) -> Option<(Duration, Edge)> {
        if self.queue.front()?.0 > end {
            return None;
        }
        self.queue.pop_front()
    }
}
// Death and loss of focus can both swallow the physical release.
pub(super) fn clear_pressed(keys: &mut super::HashSet<KeyCode>, fps: &mut super::FpsCounter) {
    keys.clear();
    fps.release_toggle_key();
}

impl App {
    fn enqueue(&mut self, event_loop: &ActiveEventLoop, edge: Edge) {
        if !self.inputs.push(self.input_started.elapsed(), edge) {
            // Reuse focus loss to cancel UI presses, pending input and capture.
            self.handle_event(event_loop, WindowEvent::Focused(false), Duration::ZERO);
            self.interaction.set_focused(true);
        }
    }
    pub(super) fn receive_pointer(&mut self, event_loop: &ActiveEventLoop, delta: (f64, f64)) {
        if !self.args.player_smoke
            && delta.0.is_finite()
            && delta.1.is_finite()
            && delta.0.abs() <= f64::from(f32::MAX)
            && delta.1.abs() <= f64::from(f32::MAX)
        {
            self.enqueue(event_loop, Edge::Pointer(delta));
        }
    }
    pub(super) fn receive_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::ModifiersChanged(_)
                if !self.args.player_smoke =>
            {
                let capture_key = matches!(&event,
                    WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                    if event.state.is_pressed() && !event.repeat
                        && matches!(event.physical_key, PhysicalKey::Code(key)
                            if key == KeyCode::Escape || key == self.menu_binding().key()
                                || self.dashboard.may_open(key)));
                self.enqueue(
                    event_loop,
                    if capture_key {
                        Edge::CaptureKey(event)
                    } else {
                        Edge::Window(event)
                    },
                );
                return;
            }
            WindowEvent::Focused(false) => self.inputs.queue.clear(),
            _ => {}
        }
        self.handle_event(event_loop, event, self.input_started.elapsed());
    }
    pub(super) fn dispatch_inputs(&mut self, event_loop: &ActiveEventLoop, end: Duration) {
        while !event_loop.exiting() {
            let Some((at, input)) = self.inputs.pop(end) else {
                break;
            };
            match input {
                Edge::Window(event) | Edge::CaptureKey(event) => {
                    self.handle_event(event_loop, event, at)
                }
                Edge::Pointer(delta) => self.commit_pointer(delta),
            }
        }
    }

    fn handle_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: WindowEvent,
        event_time: Duration,
    ) {
        if matches!(event, WindowEvent::Focused(false)) {
            self.inputs.lose_focus();
        }
        if !self.life.alive() {
            match &event {
                WindowEvent::KeyboardInput {
                    event,
                    is_synthetic,
                    ..
                } => {
                    if self.inputs.dead_key(
                        event.physical_key,
                        event.state,
                        event.repeat,
                        *is_synthetic,
                        self.args.player_smoke,
                    ) {
                        event_loop.exit();
                    }
                    return;
                }
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => return,
                _ => {}
            }
        }
        if self.dashboard_input(&event) {
            return;
        }
        match self.menu_input(&event) {
            Ok(true) => return,
            Err(e) => {
                self.fail(event_loop, e);
                return;
            }
            Ok(false) => {}
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => self.resized = true,
            WindowEvent::Focused(true) => self.interaction.set_focused(true),
            WindowEvent::Focused(false) => {
                if !self.args.player_smoke {
                    self.gestures.cancel();
                    if let Some(preview) = &mut self.preview {
                        preview.clear_pose_action();
                    }
                }
                clear_pressed(&mut self.keys, &mut self.fps_counter);
                self.interaction.set_focused(false);
                self.jump_pending = false;
                self.stance_controls.cancel_keys();
                self.capture_mouse(false);
            }
            WindowEvent::MouseInput {
                state,
                button: button @ (MouseButton::Left | MouseButton::Right),
                ..
            } if !self.args.player_smoke => {
                let pressed = state == ElementState::Pressed;
                match mouse_action(
                    self.mouse_captured,
                    self.player.is_climbing(),
                    button,
                    pressed,
                ) {
                    MouseAction::Capture => self.capture_mouse(true),
                    MouseAction::Use => self.use_button(button, pressed),
                    MouseAction::Ignore => {}
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    if !self.args.accepts_key(key) {
                        return;
                    }
                    let pressed = event.state == ElementState::Pressed;
                    if pressed
                        && (is_synthetic || event.repeat)
                        && self.args.lean_keys.side(key).is_some()
                    {
                        return;
                    }
                    if key == KeyCode::F3 {
                        if self
                            .fps_counter
                            .toggle_key(pressed, event.repeat, is_synthetic)
                        {
                            self.update_title(Instant::now(), true);
                        }
                        return;
                    }
                    if !is_synthetic && !event.repeat && pressed != self.keys.contains(&key) {
                        if key == self.args.interact_key.key() {
                            self.interaction.key_at(pressed, event_time);
                        }
                        stance_event(
                            &mut self.gestures,
                            &mut self.stance_controls,
                            key,
                            pressed,
                            event_time,
                        );
                        if pressed {
                            let aim = &mut self.interaction_aim;
                            if let Some(side) = self.args.lean_keys.side(key) {
                                aim.choose_side(side);
                            }
                            if key == KeyCode::KeyH {
                                aim.press(key);
                            }
                        }
                        if pressed && let Some(preview) = &mut self.preview {
                            if let Some(side) = self.args.lean_keys.side(key) {
                                preview.select_shoulder(side);
                            }
                            if let Err(error) = preview.press(key, self.player_ticks) {
                                self.fail(event_loop, error);
                                return;
                            }
                        }
                    }
                    if pressed && key == KeyCode::Escape && !event.repeat && !is_synthetic {
                        if self.mouse_captured {
                            self.capture_mouse(false);
                        } else {
                            event_loop.exit();
                        }
                        return;
                    }
                    track_key(
                        &mut self.keys,
                        &mut self.jump_pending,
                        key,
                        event.state,
                        event.repeat,
                        is_synthetic,
                    );
                }
            }
            _ => {}
        }
    }
}

/// Dispatch can end with Escape before the next simulation step. Neither
/// this queued gesture nor its provisional stance is a committed tick yet.
pub(super) fn stance_event(
    gestures: &mut held_actions::HeldActions,
    controls: &mut crate::StanceControls,
    key: KeyCode,
    pressed: bool,
    at: Duration,
) {
    let stance = match key {
        KeyCode::KeyX => StanceKey::Crouch,
        KeyCode::KeyZ => StanceKey::Prone,
        KeyCode::KeyO => StanceKey::Combined,
        _ => return,
    };
    if pressed && gestures.constrained() && matches!(key, KeyCode::KeyX | KeyCode::KeyZ) {
        gestures.queue(held_actions::Command::Cancel);
        controls.adopt(if key == KeyCode::KeyX {
            PlayerStance::Crouch
        } else {
            PlayerStance::Prone
        });
    } else {
        controls.key_event(stance, pressed, at);
    }
}

fn track_key(
    keys: &mut std::collections::HashSet<KeyCode>,
    jump: &mut bool,
    key: KeyCode,
    state: ElementState,
    repeat: bool,
    synthetic: bool,
) {
    if state == ElementState::Released {
        keys.remove(&key);
    } else if key == KeyCode::Space {
        // A focus notification or OS repeat cannot start a hold when the
        // physical press went to a menu. Leave a real hold unchanged.
        if !repeat && !synthetic && keys.insert(key) {
            *jump = true;
        }
    } else {
        keys.insert(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::simulation::clock::{deadline, due};
    #[test]
    fn space_repeat_cannot_create_a_hold_after_the_menu_swallowed_the_press() {
        check_space_transition(true, false);
    }

    #[test]
    fn synthetic_space_cannot_create_a_hold_after_focus_loss() {
        check_space_transition(false, true);
    }

    fn check_space_transition(repeat: bool, synthetic: bool) {
        use ElementState::{Pressed, Released};
        let mut keys = std::collections::HashSet::new();
        let mut jump = false;
        let mut sample = |state, repeat, synthetic| {
            track_key(
                &mut keys,
                &mut jump,
                KeyCode::Space,
                state,
                repeat,
                synthetic,
            );
            let edge = jump;
            let turn = crate::player_tick::keyboard(
                &keys,
                crate::vision::VisionInput::new(Some(7)).controls,
                &mut jump,
                0.,
                0.,
                false,
            );
            (edge, turn.movement.jump)
        };
        assert_eq!(sample(Pressed, repeat, synthetic), (false, false));
        assert_eq!(sample(Released, false, false), (false, false));
        assert_eq!(sample(Pressed, false, false), (true, true));
        assert_eq!(sample(Pressed, repeat, synthetic), (false, true));
        assert_eq!(sample(Released, false, synthetic), (false, false));
    }

    #[test]
    fn respawn_dead_keys_only_use_fresh_physical_presses() {
        use ElementState::{Pressed, Released};
        let mut inputs = Inputs::default();
        for code in [
            KeyCode::Digit3,
            KeyCode::Enter,
            KeyCode::Space,
            KeyCode::Enter,
        ] {
            assert!(!inputs.dead_key(PhysicalKey::Code(code), Pressed, false, false, false));
        }
        assert!(inputs.take_respawn());
        assert!(!inputs.take_respawn());
        let enter = PhysicalKey::Code(KeyCode::Enter);
        let esc = PhysicalKey::Code(KeyCode::Escape);
        assert!(inputs.dead_key(esc, Pressed, false, false, false));
        assert!(!inputs.dead_key(enter, Pressed, false, false, true));
        assert!(!inputs.take_respawn());
        inputs.dead_key(enter, Pressed, false, false, false);
        inputs.lose_focus();
        assert!(!inputs.take_respawn());
        for (state, repeat, synthetic) in [
            (Released, false, false),
            (Pressed, true, false),
            (Pressed, false, true),
        ] {
            let exit = inputs.dead_key(esc, state, repeat, synthetic, false);
            inputs.dead_key(enter, state, repeat, synthetic, false);
            assert_eq!((exit, inputs.take_respawn()), (false, false));
        }
    }

    #[test]
    fn respawn_rearms_f3_when_its_release_was_swallowed_while_dead() {
        for clear_toggle in [false, true] {
            let mut keys = std::collections::HashSet::from([KeyCode::KeyW]);
            let mut fps = crate::FpsCounter::new(false);
            let mut inputs = Inputs::default();
            assert!(fps.toggle_key(true, false, false));
            if clear_toggle {
                clear_pressed(&mut keys, &mut fps);
            } else {
                // Former death path only released movement keys.
                keys.clear();
            }
            assert!(keys.is_empty());
            assert!(!inputs.dead_key(
                PhysicalKey::Code(KeyCode::F3),
                ElementState::Released,
                false,
                false,
                false
            ));
            assert!(!inputs.dead_key(
                PhysicalKey::Code(KeyCode::Enter),
                ElementState::Pressed,
                false,
                false,
                false
            ));
            assert!(inputs.take_respawn());
            assert!(!fps.toggle_key(true, true, false));
            assert_eq!(fps.toggle_key(true, false, false), clear_toggle);
            assert!(!fps.toggle_key(true, true, false));
            assert!(!fps.toggle_key(true, false, false));
            assert_eq!(fps.visible(), !clear_toggle);
        }
    }

    #[test]
    fn respawn_after_overlay_restores_only_previous_capture_for_both_buttons() {
        for (dashboard, menu) in [(true, false), (false, true), (false, false)] {
            for lose_focus in [false, true] {
                let mut inputs = Inputs::default();
                inputs.closed_on_death(dashboard, menu);
                inputs.closed_on_death(false, false);
                if lose_focus {
                    inputs.lose_focus();
                }
                let grab = inputs.take_recapture(true);
                let actions = [MouseButton::Left, MouseButton::Right]
                    .map(|b| mouse_action(grab, false, b, true));
                if !lose_focus && (dashboard || menu) {
                    assert_eq!(actions, [MouseAction::Use, MouseAction::Use]);
                } else {
                    assert_eq!(actions, [MouseAction::Capture, MouseAction::Ignore]);
                }
                assert!(!inputs.take_recapture(true));
            }
        }
        let mut inputs = Inputs::default();
        inputs.closed_on_death(true, false);
        assert!(!inputs.take_recapture(false));
        assert!(!inputs.take_recapture(true));
    }

    #[test]
    fn edges_are_not_applied_to_an_earlier_tick_during_catch_up() {
        for limit in [1, 2, 8, 64] {
            let mut queue = Inputs::default();
            let at = deadline(13);
            let one = Duration::from_nanos(1);
            for (i, t) in [one, at - one, at, at + one, deadline(90)]
                .into_iter()
                .enumerate()
            {
                assert!(queue.push(t, Edge::Pointer((i as f64, 0.))));
            }
            let mut seen = Vec::new();
            let mut tick = 0;
            while tick < 90 {
                for _ in 0..due(deadline(90), tick, limit).steps {
                    tick += 1;
                    while let Some((_, Edge::Pointer((n, _)))) = queue.pop(deadline(tick)) {
                        seen.push((n as usize, tick));
                    }
                }
            }
            assert_eq!(seen, [(0, 1), (1, 13), (2, 13), (3, 14), (4, 90)]);
        }
    }
    #[test]
    fn full_input_queue_cancels_the_sequence_and_can_be_reused() {
        let mut q = Inputs::default();
        let cap = q.queue.capacity();
        for _ in 0..CAPACITY {
            assert!(q.push(
                Duration::ZERO,
                Edge::Window(WindowEvent::ModifiersChanged(Default::default()))
            ));
        }
        assert!(!q.push(Duration::ZERO, Edge::Pointer((0., 0.))));
        assert_eq!(q.overflows, 1);
        assert!(q.pop(Duration::MAX).is_none());
        assert_eq!(q.queue.capacity(), cap);
        assert!(q.push(Duration::ZERO, Edge::Pointer((1., 1.))));
    }
}
