//! Cursor motion belongs to the window. Never let a newer position pass an
//! unprocessed press, release, scroll or change of input ownership.
use super::{ActiveEventLoop, App, Edge, Inputs, WindowEvent};

impl Inputs {
    fn preview_end(&self, completed: u64) -> Option<std::time::Duration> {
        // During catch-up a later tick may contain a return to the start
        // position. Keep that move queued until its own input interval.
        self.only_motion()
            .then(|| native_engine::simulation::clock::deadline(completed.saturating_add(1)))
    }
    fn only_motion(&self) -> bool {
        !self.queue.is_empty()
            && self.queue.iter().all(|(_, edge)| {
                matches!(
                    edge,
                    Edge::Pointer(_)
                        | Edge::Window(
                            WindowEvent::CursorMoved { .. } | WindowEvent::CursorLeft { .. }
                        )
                )
            })
    }
}

impl App {
    pub(crate) fn dispatch_ui_motion(&mut self, events: &ActiveEventLoop) {
        if !self.mouse_captured
            && !self.args.player_smoke
            && (self.dashboard.open() || self.menu.is_open())
            && let Some(end) = self.inputs.preview_end(self.player_ticks)
        {
            // No gameplay edges in this batch. Raw relative motion is ignored
            // while a UI owns the pointer. Absolute positions and CursorLeft
            // follow their normal path, including drag, scroll and hover.
            self.dispatch_inputs(events, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::simulation::clock::deadline;
    use std::time::Duration;
    use winit::{
        dpi::PhysicalPosition,
        event::{DeviceId, ElementState, MouseButton},
    };

    fn movement(x: u32) -> Edge {
        Edge::Window(WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(f64::from(x), 45.),
        })
    }

    fn drain(q: &mut Inputs, end: Duration, position: &mut Option<u32>) {
        while let Some((_, edge)) = q.pop(end) {
            match edge {
                Edge::Window(WindowEvent::CursorMoved { position: p, .. }) => {
                    *position = Some(p.x as u32);
                }
                Edge::Window(WindowEvent::CursorLeft { .. }) => *position = None,
                Edge::Pointer(_) => {}
                _ => panic!("a click or key was processed outside its tick"),
            }
        }
    }

    #[test]
    fn cursor_tracks_window_samples_without_waiting_for_ticks() {
        for hz in [30u64, 60, 75, 120, 144, 165, 240] {
            let mut queues = [Inputs::default(), Inputs::default()];
            let mut positions = [Some(0); 2];
            let mut repeats = [0; 2];
            let mut raw = 0;
            let mut tick = 0;
            for frame in 1..=hz {
                let elapsed = Duration::from_nanos((frame * 1_000_000_000).div_ceil(hz));
                let prev = positions;
                while raw < elapsed.as_millis() as u32 {
                    raw += 1;
                    for q in &mut queues {
                        let time = Duration::from_millis(u64::from(raw));
                        assert!(q.push(time, Edge::Pointer((1., 0.))));
                        assert!(q.push(time, movement(raw)));
                    }
                }
                while deadline(tick + 1) <= elapsed {
                    tick += 1;
                    for (q, p) in queues.iter_mut().zip(&mut positions) {
                        drain(q, deadline(tick), p);
                    }
                }
                if let Some(end) = queues[1].preview_end(tick) {
                    drain(&mut queues[1], end, &mut positions[1]);
                }
                assert_eq!(positions[1], Some(raw));
                for i in 0..2 {
                    repeats[i] += u64::from(prev[i] == positions[i]);
                }
            }
            eprintln!("UI {hz}Hz repeated {repeats:?}");
            assert_eq!(repeats, [hz.saturating_sub(60), 0]);
            assert_eq!(positions, [Some(1000); 2]);
            assert_eq!(tick, 60);
        }
    }

    #[test]
    fn preview_does_not_merge_an_excursion_and_return_across_backlogged_ticks() {
        let mut q = Inputs::default();
        let mut pos = Some(20);
        assert!(q.push(deadline(9), movement(26)));
        assert!(q.push(deadline(10), movement(20)));
        let end = q.preview_end(8).unwrap();
        drain(&mut q, end, &mut pos);
        assert_eq!(pos, Some(26));
        drain(&mut q, deadline(9), &mut pos);
        assert_eq!(pos, Some(26));
        drain(&mut q, deadline(10), &mut pos);
        assert_eq!(pos, Some(20));
    }

    #[test]
    fn a_new_point_cannot_change_an_earlier_click_target() {
        for state in [ElementState::Pressed, ElementState::Released] {
            let mut q = Inputs::default();
            let device_id = DeviceId::dummy();
            let mut pos = None;
            assert!(q.push(deadline(1), movement(20)));
            assert!(q.push(
                deadline(1),
                Edge::Window(WindowEvent::MouseInput {
                    device_id,
                    state,
                    button: MouseButton::Left,
                })
            ));
            assert!(q.push(deadline(2), movement(800)));
            assert!(!q.only_motion());
            let (_, Edge::Window(WindowEvent::CursorMoved { position, .. })) =
                q.pop(deadline(1)).unwrap()
            else {
                panic!()
            };
            assert_eq!(position.x, 20.);
            assert!(!q.only_motion());
            assert!(
                matches!(q.pop(deadline(1)),Some((_,Edge::Window(WindowEvent::MouseInput{state:s,..}))) if state==s)
            );
            assert!(q.only_motion());
            drain(&mut q, Duration::MAX, &mut pos);
            assert_eq!(pos, Some(800));
            assert!(q.push(
                deadline(3),
                Edge::Window(WindowEvent::CursorLeft { device_id })
            ));
            assert!(q.only_motion());
            drain(&mut q, Duration::MAX, &mut pos);
            assert_eq!(pos, None);
            assert!(!q.only_motion());
            assert!(q.push(deadline(4), Edge::CaptureKey(WindowEvent::Focused(false))));
            assert!(q.push(deadline(4), movement(900)));
            assert!(!q.only_motion());
        }
    }
}
