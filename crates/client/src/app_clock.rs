//! The event loop advances simulation even if no image can be presented.
use super::{App, KeyCode, Samples};
use native_engine::simulation::clock;
use std::{error::Error, time::Instant};

const MAX_TICKS_PER_VISIT: u32 = 8;

impl App {
    pub(super) fn scripted(&self) -> bool {
        self.args.player_smoke && !self.args.realtime_player_smoke
    }
    pub(super) fn next_wake(&self) -> Option<Instant> {
        self.input_started
            .checked_add(clock::deadline(self.player_ticks.checked_add(1)?))
    }
    pub(super) fn advance_realtime(
        &mut self,
        now: Instant,
        event_loop: &super::ActiveEventLoop,
    ) -> Result<(), Box<dyn Error>> {
        let batch = clock::due(
            now.saturating_duration_since(self.input_started),
            self.player_ticks,
            MAX_TICKS_PER_VISIT,
        );
        for _ in 0..batch.steps {
            self.dispatch_inputs(event_loop, clock::deadline(self.player_ticks + 1));
            if event_loop.exiting() {
                return Ok(());
            }
            self.advance_tick()?;
        }
        if batch.steps > 0 {
            self.scene_feed.publish(&self.world)?;
        }
        self.render_alpha = batch.alpha;
        Ok(())
    }
    /// Only deterministic image probes explicitly request one step per image.
    pub(super) fn advance_script(&mut self) -> Result<(), Box<dyn Error>> {
        if self.last_scripted_frame != Some(self.frames) {
            self.advance_tick()?;
            self.scene_feed.publish(&self.world)?;
            self.last_scripted_frame = Some(self.frames);
        }
        Ok(())
    }
    fn advance_tick(&mut self) -> Result<(), Box<dyn Error>> {
        let tick = self.world.checked_end_tick(1)?;
        let profile =
            self.args.frames.is_some() || self.args.report.is_some() || self.args.gpu_timing;
        let start = Samples::start(profile);
        // dispatch_inputs has already committed the mouse. Only smooth
        // the additional change caused by holding a keyboard arrow.
        let before = self.look();
        let mut key_yaw = 0.;
        if !self.menu.is_open() && !self.dashboard.open() {
            let direction = |a, b| {
                f32::from(i8::from(self.keys.contains(&a)) - i8::from(self.keys.contains(&b)))
            };
            key_yaw = direction(KeyCode::ArrowRight, KeyCode::ArrowLeft)
                * native_engine::FIXED_DT
                * self.vision.controls.yaw;
            // Keep the actual increment for interpolation across a wrap.
            self.yaw = self.yaw.shifted(f64::from(key_yaw));
            self.pitch += direction(KeyCode::ArrowUp, KeyCode::ArrowDown)
                * native_engine::FIXED_DT
                * self.vision.controls.pitch;
        }
        self.constrain_view();
        let after_keys = self.look();
        self.step_player(tick)?;
        self.constrain_view();
        self.remember_scene_tick()?;
        self.key_turn = if self.look() == after_keys && !self.args.player_smoke {
            [key_yaw, after_keys.pitch - before.pitch]
        } else {
            // A ladder or stance correction takes effect immediately.
            [0.; 2]
        };
        self.cpu.stop_tick(start);
        Ok(())
    }
}
