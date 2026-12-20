//! Rational tick deadlines shared by clients and the standalone host.
//! The caller owns the clock, suspension policy and number of completed ticks.
use crate::FIXED_HZ;
use std::time::Duration;

const NANOS: u128 = 1_000_000_000;
const RATE: u128 = FIXED_HZ as u128;

/// Earliest nanosecond at which tick n may start. Split whole seconds before
/// rounding so repeated calls have no cumulative nanosecond drift.
pub fn deadline(tick: u64) -> Duration {
    let n = (u128::from(tick) * NANOS).div_ceil(RATE);
    Duration::new((n / NANOS) as u64, (n % NANOS) as u32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batch {
    pub steps: u32,
    /// Interpolation between the last two completed states after this batch.
    pub alpha: f64,
}

/// Limit one visit to the event loop, not the elapsed time. The next visit
/// uses the same origin and the actual completed count, including after a stall.
pub fn due(elapsed: Duration, completed: u64, limit: u32) -> Batch {
    let scaled = elapsed.as_nanos() * RATE;
    let whole = scaled / NANOS;
    let pending = whole.saturating_sub(u128::from(completed));
    let room = u128::from(u64::MAX - completed);
    let steps = pending.min(u128::from(limit)).min(room);
    let alpha = if pending > steps {
        1.
    } else if whole < u128::from(completed) {
        0.
    } else {
        (scaled % NANOS) as f64 / NANOS as f64
    };
    Batch {
        steps: steps as u32,
        alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_boundaries_and_large_ticks_do_not_drift() {
        for tick in [1, 2, 3, 60, 216000, 5184000, u64::MAX] {
            let at = deadline(tick);
            assert_eq!(due(at - Duration::from_nanos(1), tick - 1, 8).steps, 0);
            assert_eq!(due(at, tick - 1, 8).steps, 1);
            assert_eq!(due(at, tick, 8).steps, 0);
        }
        assert_eq!(deadline(216000), Duration::from_secs(3600));
        assert_eq!(due(Duration::MAX, u64::MAX, 8).steps, 0);
        assert_eq!(
            due(Duration::ZERO, 1, 8),
            Batch {
                steps: 0,
                alpha: 0.
            }
        );
    }
    #[test]
    fn bounded_visits_preserve_backlog_after_a_stall() {
        let t = Duration::from_millis(755);
        let mut completed = 0;
        for count in [8, 8, 8, 8, 8, 5, 0] {
            let batch = due(t, completed, 8);
            assert_eq!(batch.steps, count);
            completed += u64::from(batch.steps);
            assert_eq!(batch.alpha, if completed < 45 { 1. } else { 0.3 });
        }
    }
}
