//! Optional diagnostics. Sampling stops at the fixed per-phase bound.
//! Percentiles are nearest-rank and computed once, after the last tick.
use serde::Serialize;
use std::time::{Duration, Instant};

const MAX_SAMPLES: usize = 65_536;

#[derive(Default)]
pub(crate) struct Samples {
    ms: Vec<f64>,
    dropped: usize,
}

impl Samples {
    pub fn start(enabled: bool) -> Option<Instant> {
        enabled.then(Instant::now)
    }
    pub fn stop(&mut self, start: Option<Instant>) {
        if let Some(t) = start {
            self.add(t.elapsed());
        }
    }
    pub fn add(&mut self, delta: Duration) {
        if self.ms.len() < MAX_SAMPLES {
            self.ms.push(delta.as_secs_f64() * 1_000.);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }
    fn finish(mut self) -> Summary {
        self.ms.sort_unstable_by(f64::total_cmp);
        Summary::sorted(&self.ms, self.dropped)
    }
}

#[derive(Default, Debug, Serialize)]
pub(crate) struct Summary {
    pub count: usize,
    pub dropped: usize,
    pub mean_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

impl Summary {
    pub fn measure(samples: &[f64]) -> Self {
        let mut values: Vec<_> = samples
            .iter()
            .copied()
            .filter(|x| x.is_finite() && *x >= 0.)
            .collect();
        values.sort_unstable_by(f64::total_cmp);
        Self::sorted(&values, samples.len() - values.len())
    }
    fn sorted(values: &[f64], dropped: usize) -> Self {
        let count = values.len();
        if count == 0 {
            return Self {
                dropped,
                ..Self::default()
            };
        }
        let rank = |p: usize| Some(values[(count * p).div_ceil(100) - 1]);
        Self {
            count,
            dropped,
            mean_ms: Some(values.iter().sum::<f64>() / count as f64),
            p50_ms: rank(50),
            p95_ms: rank(95),
            p99_ms: rank(99),
            max_ms: values.last().copied(),
        }
    }
}

#[derive(Default)]
pub(crate) struct CpuProfile {
    pub tick: Samples,
    pub prepare: Samples,
    pub submit: Samples,
    pub fence: Samples,
    pub acquire: Samples,
    pub present: Samples,
}

#[derive(Serialize)]
pub(crate) struct CpuReport {
    simulation_tick: Summary,
    prepare_view: Summary,
    draw_including_waits: Summary,
    previous_fence: Summary,
    acquire_image: Summary,
    queue_present: Summary,
}

impl CpuProfile {
    pub fn finish(self) -> CpuReport {
        CpuReport {
            simulation_tick: self.tick.finish(),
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
    fn nearest_rank_keeps_tails_and_rejects_bad_samples() {
        let mut samples = (1..=100).rev().map(f64::from).collect::<Vec<_>>();
        samples.extend([f64::INFINITY, f64::NAN, -1.]);
        let out = Summary::measure(&samples);
        assert_eq!((out.count, out.dropped), (100, 3));
        assert_eq!(
            [out.p50_ms, out.p95_ms, out.p99_ms, out.max_ms],
            [50., 95., 99., 100.].map(Some)
        );
        assert_eq!(out.mean_ms, Some(50.5));
        assert_eq!(Summary::measure(&[]).p99_ms, None);
        assert_eq!(Summary::measure(&[0.]).p50_ms, Some(0.));
    }
    #[test]
    fn disabled_and_saturated_sampling_are_bounded() {
        let mut s = Samples::default();
        s.stop(Samples::start(false));
        assert_eq!(s.ms.capacity(), 0);
        for _ in 0..MAX_SAMPLES + 3 {
            s.add(Duration::from_micros(1));
        }
        let result = s.finish();
        assert_eq!((result.count, result.dropped), (MAX_SAMPLES, 3));
        assert_eq!(result.p95_ms, Some(0.001));
    }
}
