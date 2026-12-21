//! Exact short runs. Longer traces keep the whole distribution in bounded
//! log bins, including the tail. No sorting or prefix conversion in a frame.
use serde::Serialize;
use std::time::{Duration, Instant};

const EXACT: usize = 65_536;
// 128 subdivisions per exponent. Bin 0 includes zero and sub-nanosecond
// intervals below 2^-30 ms. The high bin covers everything >= 2^76 ms,
// beyond Duration::MAX. Real nonzero durations round down by < 1/128.
const SHIFT: u32 = 52 - 7;
const FIRST: u64 = (1023 - 30) << 7;
const BINS: usize = 106 * 128 + 2;

#[derive(Default)]
pub(crate) struct Samples {
    ms: Vec<f64>,
    bins: Vec<u64>,
    count: u64,
    sum: f64,
    max: f64,
    dropped: u64,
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
        self.record(delta.as_secs_f64() * 1000.);
    }
    pub fn presented(&mut self, frame: u64, delta: Duration) {
        // Short probes include every present interval. Longer runs start
        // measuring at presentation 31, discarding the 29 warmup intervals.
        if frame == 31 {
            self.ms.clear();
            self.bins.fill(0);
            self.count = 0;
            self.sum = 0.;
            self.max = 0.;
            self.dropped = 0;
        }
        self.add(delta);
    }
    /// GPU warmup is always excluded, including runs of 30 frames or fewer.
    /// The one-based ordinal belongs to the image that actually presented.
    pub fn gpu_frame(&mut self, presented_frame: u64, ms: Option<f64>) {
        if presented_frame > 30 {
            if let Some(value) = ms {
                self.record(value);
            } else {
                self.dropped = self.dropped.saturating_add(1);
            }
        }
    }

    pub fn record(&mut self, x: f64) {
        if !x.is_finite() || x < 0. {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        if self.bins.is_empty() {
            self.bins.resize(BINS, 0);
        }
        let value = if x == 0. { 0. } else { x };
        let bin = ((value.to_bits() >> SHIFT).saturating_sub(FIRST - 1) as usize).min(BINS - 1);
        self.bins[bin] += 1;
        self.count += 1;
        self.sum += value;
        self.max = self.max.max(value);
        if self.ms.len() < EXACT {
            self.ms.push(value);
        }
    }

    pub fn finish(mut self) -> Summary {
        let count = self.count;
        if count == 0 {
            return Summary {
                dropped: self.dropped,
                ..Default::default()
            };
        }
        let approximate = count > EXACT as u64;
        if !approximate {
            self.ms.sort_unstable_by(f64::total_cmp);
        }
        let rank = |percent: u64| {
            let mut k = (u128::from(count) * u128::from(percent)).div_ceil(100) as u64;
            if !approximate {
                return Some(self.ms[k as usize - 1]);
            }
            for (i, &n) in self.bins.iter().enumerate() {
                if k <= n {
                    return Some(if i == 0 {
                        0.
                    } else {
                        f64::from_bits((FIRST + i as u64 - 1) << SHIFT)
                    });
                }
                k -= n;
            }
            unreachable!("one bin per accepted sample")
        };
        Summary {
            count,
            dropped: self.dropped,
            approximate_percentiles: approximate,
            mean_ms: Some(self.sum / count as f64),
            p50_ms: rank(50),
            p95_ms: rank(95),
            p99_ms: rank(99),
            max_ms: Some(self.max),
        }
    }
}

#[derive(Default, Debug, Serialize)]
pub(crate) struct Summary {
    pub count: u64,
    pub dropped: u64,
    pub approximate_percentiles: bool,
    pub mean_ms: Option<f64>,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub max_ms: Option<f64>,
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
    fn measure(v: &[f64]) -> Summary {
        let mut s = Samples::default();
        for &v in v {
            s.record(v);
        }
        s.finish()
    }
    #[test]
    fn nearest_rank_keeps_tails_and_rejects_bad_samples() {
        let mut samples = (1..=100).rev().map(f64::from).collect::<Vec<_>>();
        samples.extend([f64::INFINITY, f64::NAN, -1.]);
        let out = measure(&samples);
        assert_eq!((out.count, out.dropped), (100, 3));
        assert_eq!(
            [out.p50_ms, out.p95_ms, out.p99_ms, out.max_ms],
            [50., 95., 99., 100.].map(Some)
        );
        assert_eq!(out.mean_ms, Some(50.5));
        assert_eq!(measure(&[]).p99_ms, None);
        assert_eq!(measure(&[0.]).p50_ms, Some(0.));
    }
    #[test]

    fn later_spikes_and_samples_after_a_million_affect_the_same_report() {
        let mut s = Samples::default();
        s.stop(Samples::start(false));
        assert_eq!((s.ms.capacity(), s.bins.capacity()), (0, 0));
        for _ in 0..EXACT {
            s.record(1.);
        }
        let cap = (s.ms.capacity(), s.bins.capacity());
        for _ in EXACT..1_000_000 {
            s.record(1.);
        }
        for _ in 0..100_000 {
            s.record(63.234);
        }
        s.record(1000.);
        s.record(f64::NAN);
        assert_eq!((s.ms.capacity(), s.bins.capacity()), cap);
        let result = s.finish();
        assert_eq!((result.count, result.dropped), (1_100_001, 1));
        assert!(result.approximate_percentiles);
        assert_eq!(result.p50_ms, Some(1.));
        assert_eq!(result.max_ms, Some(1000.));
        assert!((result.mean_ms.unwrap() - 7_324_400. / 1_100_001.).abs() < 1e-8);
        for x in [result.p95_ms, result.p99_ms] {
            assert!((63.234 * 127. / 128. ..=63.234).contains(&x.unwrap()));
        }
    }
    #[test]
    fn short_probes_keep_warmup_and_long_ones_exclude_it() {
        for n in [30u64, 31, 400] {
            let mut s = Samples::default();
            for frame in 2..=n {
                s.presented(
                    frame,
                    Duration::from_millis(if frame <= 30 { 2 } else { 7 }),
                );
            }
            let r = s.finish();
            assert!(!r.approximate_percentiles);
            assert_eq!(r.count, if n <= 30 { n - 1 } else { n - 30 });
            assert_eq!(r.mean_ms, Some(if n <= 30 { 2. } else { 7. }));
        }
    }
}
