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
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            queue: VecDeque::with_capacity(CAPACITY),
            overflows: 0,
            respawn: false,
        }
    }
}
impl Inputs {
    // All keyboard and mouse events up to this tick's deadline still
    // belong to the dead player. Enter requests one exclusive turn.
    fn dead_key(&mut self, key: PhysicalKey, scripted: bool) {
        self.respawn |= !scripted && key == PhysicalKey::Code(KeyCode::Enter);
    }

    pub(super) fn take_respawn(&mut self) -> bool {
        std::mem::take(&mut self.respawn)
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
        if !self.life.alive() {
            match &event {
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed && !event.repeat {
                        if event.physical_key == PhysicalKey::Code(KeyCode::Escape) {
                            event_loop.exit();
                        } else {
                            self.inputs
                                .dead_key(event.physical_key, self.args.player_smoke);
                        }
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
                self.inputs.respawn = false;
                if !self.args.player_smoke {
                    self.gestures.cancel();
                    if let Some(preview) = &mut self.preview {
                        preview.clear_pose_action();
                    }
                }
                self.keys.clear();
                self.interaction.set_focused(false);
                self.jump_pending = false;
                self.stance_controls.cancel_keys();
                self.fps_counter.release_toggle_key();
                self.capture_mouse(false);
            }
            WindowEvent::MouseInput {
                state,
                button: button @ (MouseButton::Left | MouseButton::Right),
                ..
            } if !self.args.player_smoke => {
                let pressed = state == ElementState::Pressed;
                if !self.mouse_captured && pressed {
                    if button == MouseButton::Left {
                        self.capture_mouse(true);
                    }
                } else if !pressed || !self.player.is_climbing() {
                    self.use_button(button, pressed);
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
                        let fixed_pose = self.gestures.constrained();
                        if pressed && fixed_pose && matches!(key, KeyCode::KeyX | KeyCode::KeyZ) {
                            self.gestures.queue(held_actions::Command::Cancel);
                        }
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
                        let stance_key = match key {
                            KeyCode::KeyX => Some(StanceKey::Crouch),
                            KeyCode::KeyZ => Some(StanceKey::Prone),
                            KeyCode::KeyO => Some(StanceKey::Combined),
                            _ => None,
                        };
                        if pressed && fixed_pose && matches!(key, KeyCode::KeyX | KeyCode::KeyZ) {
                            self.stance_controls.adopt(if key == KeyCode::KeyX {
                                PlayerStance::Crouch
                            } else {
                                PlayerStance::Prone
                            });
                        } else if let Some(key) = stance_key {
                            self.stance_controls.key_event(key, pressed, event_time);
                        }
                    }
                    if event.state == ElementState::Pressed {
                        if key == KeyCode::Escape && !event.repeat && !is_synthetic {
                            if self.mouse_captured {
                                self.capture_mouse(false);
                            } else {
                                event_loop.exit();
                            }
                            return;
                        }
                        if key == KeyCode::Space
                            && !event.repeat
                            && !is_synthetic
                            && !self.keys.contains(&key)
                        {
                            self.jump_pending = true;
                        }
                        self.keys.insert(key);
                    } else {
                        self.keys.remove(&key);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::simulation::clock::{deadline, due};
    #[test]
    fn enter_consumes_one_dead_turn_without_forwarding_other_keys() {
        let mut inputs = Inputs::default();
        for code in [
            KeyCode::Digit3,
            KeyCode::Enter,
            KeyCode::Space,
            KeyCode::Enter,
        ] {
            inputs.dead_key(PhysicalKey::Code(code), false);
        }
        assert!(inputs.take_respawn());
        assert!(!inputs.take_respawn());
        inputs.dead_key(PhysicalKey::Code(KeyCode::Space), false);
        inputs.dead_key(PhysicalKey::Code(KeyCode::Enter), true);
        assert!(!inputs.take_respawn());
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
