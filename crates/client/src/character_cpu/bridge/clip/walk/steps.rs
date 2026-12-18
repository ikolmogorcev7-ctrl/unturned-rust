//! Phase of a two-contact walk loop. The blend weight lives in Walk.
use native_engine::{FIXED_DT, motion_audio::FootstepTiming};

#[derive(Debug, Default)]
pub(super) struct Steps {
    previous: f64,
    current: f64,
}

impl Steps {
    fn contact(&self) -> f64 {
        if self.previous < 0.5 { 0.5 } else { 1.0 }
    }

    pub(super) fn record(&mut self, moving: bool, timing: FootstepTiming) {
        // Keep 1.0 through sampling the crossing tick, then start again at 0.
        self.previous = self.current.fract();
        self.current = self.previous;
        let target = self.contact();
        let remaining_seconds = match timing {
            FootstepTiming::Waiting(seconds) if moving => seconds,
            FootstepTiming::Waiting(_) => return,
            FootstepTiming::Requested if moving => {
                self.current = target;
                return;
            }
            FootstepTiming::Restarted | FootstepTiming::Requested => {
                // A silent check during a pause, a landing or a different gait
                // started a fresh period. Settle at the nearest planted pose
                // instead of stretching a nearly finished swing over that period.
                self.current = (self.previous * 2.).round() * 0.5;
                return;
            }
        };
        // The timer is read AFTER this tick and fires strictly past its deadline.
        // Count this interval, all whole remaining ticks and the first tick past it.
        // Repartition only the remaining distance when the cadence changes.
        let intervals = (remaining_seconds.max(0.0) / f64::from(FIXED_DT)).floor() + 2.0;
        self.current =
            (self.previous + (target - self.previous) / intervals).min(target.next_down());
    }

    pub(super) fn sample(&self, duration: u32, alpha: f32) -> (u64, f32) {
        let target = self.contact();
        let phase = self.previous + (self.current - self.previous) * f64::from(alpha);
        let time = if alpha == 1.0 && self.current == target {
            target.fract() as f32 * duration as f32
        } else {
            // Conversion to the clip's f32 time can round up to a contact
            // before the event, even though the stored phase is strictly below.
            let end = target as f32 * duration as f32;
            ((phase * f64::from(duration)) as f32).min(end.next_down())
        };
        // BoundClip samples ticks - 1 + fraction. Odd durations can have
        // a fractional contact, and one simulation tick can span many clip ticks.
        (time as u64 + 1, time.fract())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FootstepTiming::{Requested, Waiting};

    const DT: f64 = FIXED_DT as f64;

    #[test]
    fn strict_deadline_and_alternating_contacts_on_an_odd_loop() {
        let mut steps = Steps::default();
        for (remaining, expected) in [(2., (2, 0.125)), (1., (3, 0.25)), (0., (4, 0.375))] {
            steps.record(true, Waiting(remaining * DT));
            assert_eq!(steps.sample(9, 1.), expected);
        }
        steps.record(true, Requested);
        assert_eq!(steps.sample(9, 1.), (5, 0.5));
        steps.record(true, Waiting(0.5 * DT));
        steps.record(true, Requested);
        assert_eq!(steps.sample(9, 0.), (7, 0.75));
        assert_eq!(steps.sample(9, 0.5), (8, 0.875));
        assert_eq!(steps.sample(9, 1.), (1, 0.));
        assert_eq!(steps.sample(9, 0.5), (8, 0.875));
        steps.record(true, Waiting(2. * DT));
        assert_eq!(steps.sample(9, 0.), (1, 0.));
    }

    #[test]
    fn tempo_changes_redistribute_the_remaining_distance_and_stops_hold() {
        let mut steps = Steps::default();
        steps.record(true, Waiting(3.75 * DT));
        assert_eq!(steps.sample(40, 1.), (5, 0.));
        steps.record(true, Waiting(6.25 * DT));
        assert_eq!(steps.sample(40, 1.), (7, 0.));
        steps.record(false, Waiting(0.));
        assert_eq!(steps.sample(40, 0.25), (7, 0.));
        steps.record(true, Waiting(0.8 * DT));
        assert_eq!(steps.sample(40, 0.5), (10, 0.5));
        assert_eq!(steps.sample(40, 1.), (14, 0.));
        steps.record(true, Requested);
        assert_eq!(steps.sample(40, 1.), (21, 0.));
    }

    #[test]
    fn late_requests_never_round_up_to_the_next_contact() {
        let mut steps = Steps::default();
        for target in [0.5_f32, 1.] {
            for _ in 0..100 {
                steps.record(true, Waiting(0.));
            }
            assert_eq!(steps.sample(1, 1.), (1, target.next_down()));
            steps.record(true, Requested);
            assert_eq!(steps.sample(1, 0.5), (1, target.next_down()));
            assert_eq!(steps.sample(1, 1.), (1, target.fract()));
        }
    }
}
