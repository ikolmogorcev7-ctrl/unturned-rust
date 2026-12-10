//! Lightweight title diagnostics based only on completed present requests.
//! This measures presentation throughput, not physical monitor scanout or GPU time.

use std::time::{Duration, Instant};

pub(crate) const UPDATE_INTERVAL: Duration = Duration::from_millis(250);
pub(crate) const MAX_FRAME_SAMPLES: usize = 1_000_000;

/// Interactive FPS display uses constant memory. Detailed profiling is opt-in
/// and keeps a bounded prefix, never an ever-growing history of every frame.
pub(crate) fn retain_sample(enabled: bool, samples: &mut Vec<f64>, value: f64) {
    if enabled && samples.len() < MAX_FRAME_SAMPLES && value.is_finite() && value >= 0.0 {
        samples.push(value);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrameRate {
    pub fps: f64,
    pub frame_ms: f64,
}

pub(crate) struct FpsCounter {
    visible: bool,
    toggle_key_down: bool,
    window_start: Option<Instant>,
    intervals: u64,
    sample: Option<FrameRate>,
}

impl FpsCounter {
    pub fn new(visible: bool) -> Self {
        Self {
            visible,
            toggle_key_down: false,
            window_start: None,
            intervals: 0,
            sample: None,
        }
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn sample(&self) -> Option<FrameRate> {
        self.sample
    }

    /// Call once after a successful presentation. Failed/out-of-date redraws
    /// do not add an interval, but their elapsed time remains part of throughput.
    pub fn presented(&mut self, now: Instant) {
        if !self.visible {
            return;
        }
        let Some(start) = self.window_start else {
            self.window_start = Some(now);
            return;
        };
        let Some(elapsed) = now.checked_duration_since(start) else {
            self.reset_measurement();
            self.window_start = Some(now);
            return;
        };
        self.intervals = self.intervals.saturating_add(1);
        if elapsed < UPDATE_INTERVAL {
            return;
        }
        let seconds = elapsed.as_secs_f64();
        self.sample = Some(FrameRate {
            fps: self.intervals as f64 / seconds,
            frame_ms: seconds * 1000.0 / self.intervals as f64,
        });
        self.window_start = Some(now);
        self.intervals = 0;
    }

    /// Clear a paused/minimized interval instead of mixing it into a later rate.
    pub fn reset_measurement(&mut self) {
        self.window_start = None;
        self.intervals = 0;
        self.sample = None;
    }

    /// The caller routes only F3 events here. Duplicate presses, OS repeats and
    /// synthetic focus events must not toggle the diagnostics again.
    pub fn toggle_key(&mut self, pressed: bool, repeat: bool, synthetic: bool) -> bool {
        if repeat || synthetic {
            return false;
        }
        let toggle = pressed && !self.toggle_key_down;
        self.toggle_key_down = pressed;
        if toggle {
            self.visible = !self.visible;
            self.reset_measurement();
        }
        toggle
    }

    pub fn release_toggle_key(&mut self) {
        self.toggle_key_down = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_interactive_play_does_not_allocate_a_frame_history() {
        let mut history = Vec::new();
        for _ in 0..10000 {
            retain_sample(false, &mut history, 1.0);
        }
        assert_eq!(history.capacity(), 0);
        retain_sample(true, &mut history, f64::NAN);
        assert!(history.is_empty());
    }
    #[test]
    fn explicit_profile_history_stops_at_its_bound() {
        let mut history = vec![1.0; MAX_FRAME_SAMPLES];
        let capacity = history.capacity();
        retain_sample(true, &mut history, 2.0);
        assert_eq!(history.len(), MAX_FRAME_SAMPLES);
        assert_eq!(history.capacity(), capacity);
        assert_eq!(history.last(), Some(&1.0));
    }

    #[test]
    fn reports_completed_intervals_at_most_four_times_per_second() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        counter.presented(start);
        for millis in 1..250 {
            counter.presented(start + Duration::from_millis(millis));
            assert_eq!(counter.sample(), None);
        }
        counter.presented(start + UPDATE_INTERVAL);
        assert_eq!(
            counter.sample(),
            Some(FrameRate {
                fps: 1000.0,
                frame_ms: 1.0
            })
        );
        counter.presented(start + Duration::from_millis(300));
        assert_eq!(counter.sample().unwrap().fps, 1000.0);
        counter.presented(start + Duration::from_millis(500));
        assert_eq!(
            counter.sample(),
            Some(FrameRate {
                fps: 8.0,
                frame_ms: 125.0
            })
        );
    }

    #[test]
    fn equal_clock_values_never_divide_by_zero_or_publish_early() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        for _ in 0..3 {
            counter.presented(start);
        }
        assert_eq!(counter.sample(), None);
        counter.presented(start + UPDATE_INTERVAL);
        assert_eq!(counter.sample().unwrap().fps, 12.0);
        assert!(counter.sample().unwrap().frame_ms.is_finite());
    }

    #[test]
    fn a_stalled_present_is_counted_by_elapsed_time_not_redraw_requests() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        counter.presented(start);
        // No successful presentation occurs during a long wait/recreation.
        counter.presented(start + Duration::from_secs(2));
        assert_eq!(
            counter.sample(),
            Some(FrameRate {
                fps: 0.5,
                frame_ms: 2000.0
            })
        );
    }

    #[test]
    fn paused_measurement_restarts_without_stale_rate_or_minimized_time() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        counter.presented(start);
        counter.presented(start + UPDATE_INTERVAL);
        assert!(counter.sample().is_some());
        counter.reset_measurement();
        assert_eq!(counter.sample(), None);
        counter.presented(start + Duration::from_secs(60));
        assert_eq!(counter.sample(), None);
        counter.presented(start + Duration::from_secs(60) + UPDATE_INTERVAL);
        assert_eq!(
            counter.sample(),
            Some(FrameRate {
                fps: 4.0,
                frame_ms: 250.0
            })
        );
    }

    #[test]
    fn toggle_is_edge_triggered_and_ignores_repeat_and_synthetic_events() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        assert!(!counter.toggle_key(true, false, true));
        assert!(counter.visible());
        assert!(counter.toggle_key(true, false, false));
        assert!(!counter.visible());
        assert!(!counter.toggle_key(true, true, false));
        assert!(!counter.toggle_key(true, false, false));
        counter.presented(start);
        counter.presented(start + UPDATE_INTERVAL);
        assert_eq!(counter.sample(), None);
        assert!(!counter.toggle_key(false, false, false));
        assert!(counter.toggle_key(true, false, false));
        assert!(counter.visible());
        assert_eq!(counter.sample(), None);
        counter.release_toggle_key();
        assert!(counter.toggle_key(true, false, false));
        assert!(!counter.visible());
    }

    #[test]
    fn an_injected_clock_regression_restarts_the_window_safely() {
        let start = Instant::now();
        let mut counter = FpsCounter::new(true);
        counter.presented(start + Duration::from_millis(100));
        counter.presented(start);
        assert_eq!(counter.sample(), None);
        counter.presented(start + UPDATE_INTERVAL);
        assert_eq!(
            counter.sample(),
            Some(FrameRate {
                fps: 4.0,
                frame_ms: 250.0
            })
        );
    }
}
