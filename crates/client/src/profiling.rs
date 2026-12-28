//! CPU sections of a client frame. Distribution and warmup rules are
//! shared with the host measurements.
use native_metrics::WARMUP;
pub(crate) use native_metrics::{Samples, Summary};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct CpuProfile {
    tick: Samples,
    warm_tick: Samples,
    pub prepare: Samples,
    pub submit: Samples,
    pub fence: Samples,
    pub acquire: Samples,
    pub present: Samples,
}

#[derive(Serialize)]
pub(crate) struct CpuReport {
    simulation_tick: Summary,
    simulation_tick_after_warmup: Summary,
    prepare_view: Summary,
    draw_including_waits: Summary,
    previous_fence: Summary,
    acquire_image: Summary,
    queue_present: Summary,
}

impl CpuProfile {
    pub fn stop_tick(&mut self, start: Option<Instant>) {
        if let Some(start) = start {
            self.record_tick(start.elapsed());
        }
    }

    fn record_tick(&mut self, duration: Duration) {
        // Several fixed steps can run before one presentation. A redraw
        // without simulation never consumes a warmup tick.
        self.tick.add(duration);
        if self.tick.count() > WARMUP {
            self.warm_tick.add(duration);
        }
    }

    pub fn finish(self) -> CpuReport {
        CpuReport {
            simulation_tick: self.tick.finish(),
            simulation_tick_after_warmup: self.warm_tick.finish(),
            prepare_view: self.prepare.finish(),
            draw_including_waits: self.submit.finish(),
            previous_fence: self.fence.finish(),
            acquire_image: self.acquire.finish(),
            queue_present: self.present.finish(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_warmup_counts_ticks_independently_of_redraws() {
        let mut profile = CpuProfile::default();
        profile.stop_tick(None);
        let mut ordinal = 0;
        for ticks in [0, 18, 0, 9, 0, 4, 0, 2] {
            for _ in 0..ticks {
                ordinal += 1;
                profile.record_tick(Duration::from_millis(if ordinal <= 30 {
                    90
                } else {
                    ordinal - 30
                }));
            }
        }
        let report = profile.finish();
        let all = report.simulation_tick;
        let warm = report.simulation_tick_after_warmup;
        assert_eq!((all.count, all.max_ms), (33, Some(90.)));
        assert_eq!(
            (warm.count, warm.dropped, warm.mean_ms, warm.p99_ms),
            (3, 0, Some(2.), Some(3.))
        );
        let mut short = CpuProfile::default();
        for _ in 0..30 {
            short.record_tick(Duration::from_millis(1));
        }
        let report = short.finish();
        assert_eq!(report.simulation_tick.count, 30);
        assert!(report.simulation_tick_after_warmup.mean_ms.is_none());
    }

    #[test]
    fn exact_after_warmup_even_when_the_full_row_needs_bins() {
        let mut profile = CpuProfile::default();
        for i in 0..native_metrics::EXACT + WARMUP as usize {
            profile.record_tick(Duration::from_millis(if i < WARMUP as usize {
                100
            } else {
                1
            }));
        }
        let report = profile.finish();
        let all = report.simulation_tick;
        let warm = report.simulation_tick_after_warmup;
        assert_eq!(all.count, native_metrics::EXACT as u64 + WARMUP);
        assert!(all.approximate_percentiles);
        assert_eq!(warm.count, native_metrics::EXACT as u64);
        assert!(!warm.approximate_percentiles);
        assert_eq!(
            (warm.dropped, warm.p99_ms, warm.max_ms),
            (0, Some(1.), Some(1.))
        );
    }
}
