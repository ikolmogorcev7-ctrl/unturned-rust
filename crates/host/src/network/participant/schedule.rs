//! Schedule only fresh user input. Already sent commands and their exact
//! dates belong to the transport until a receipt or a newer host tick.
use crate::protocol::WINDOW;
use std::ops::RangeInclusive;

const CAP: u64 = WINDOW as u64;
const LONGEST_POLL: u64 = 4;
// Allow a switch from 60 Hz to 15 Hz and still leave one turn in
// transit. At 30/60 Hz there is also time for a lost first datagram.
const LEAD: u64 = LONGEST_POLL + 1;
const _: () = assert!(LEAD <= CAP);

#[derive(Default)]
pub(super) struct Schedule {
    estimate: Option<u64>,
    sync: Option<Sync>,
}
struct Sync {
    since: u64,
    answered: Option<u64>,
    /// A reply received before a burst of catch-up turns can lag behind
    /// wall time. It cannot confirm its own recovery.
    behind: Option<u64>,
}
impl Schedule {
    pub fn answer(&mut self, sample: u64, last: Option<u64>) {
        if let Some(s) = self.sync.as_mut()
            && sample >= s.since
            && Some(sample) <= last
        {
            s.answered = s.answered.max(Some(sample));
        }
    }

    /// Advance even while the first image is in transit: its final
    /// part can already be too old for a new one-shot command.
    pub fn observe(&mut self, now: u64, elapsed: u64, clock: u64, ready: bool) -> Option<Plan> {
        let estimate = self
            .estimate
            .unwrap_or(clock)
            .saturating_add(elapsed)
            .max(clock);
        self.estimate = Some(estimate);
        if !ready {
            return Some(Plan {
                estimate,
                align: false,
                elapsed,
            });
        }
        if (elapsed > LONGEST_POLL || estimate - clock > LONGEST_POLL) && self.sync.is_none() {
            self.sync = Some(Sync {
                since: now,
                answered: None,
                behind: None,
            });
        }
        let Some(sync) = &mut self.sync else {
            return Some(Plan {
                estimate,
                align: false,
                elapsed,
            });
        };
        // Only a reply to this or a later probe can release fresh input.
        // Old receipts from before the stall must not consume the edge.
        let age = now - sync.answered?;
        if age > CAP - 2 {
            return None;
        }
        // If a recently delivered answer would move our estimated clock
        // backwards, the host may have
        // polled just before catching up on several missed deadlines.
        // Require a probe sent *after* that answer plus progress. A
        // slower host can then establish a new origin without a deadlock.
        let confirmed = clock.saturating_add(age);
        if let Some(behind) = sync.behind {
            if clock <= behind {
                return None;
            }
        } else if estimate > confirmed {
            sync.since = now;
            sync.behind = Some(clock);
            sync.answered = None;
            return None;
        }
        let estimate = confirmed;
        self.estimate = Some(estimate);
        self.sync = None;
        Some(Plan {
            estimate,
            align: true,
            elapsed,
        })
    }
}

pub(super) struct Plan {
    estimate: u64,
    align: bool,
    elapsed: u64,
}
impl Plan {
    pub fn turns(&self, clock: u64, last: Option<u64>, pending: usize) -> RangeInclusive<u64> {
        // At the slowest cadence the last known clock can be four turns
        // old. A five-turn lead can then reach one turn past the last
        // observed window. If the host stopped during that exact poll,
        // Early retains the same packet for a retry after it progresses.
        let extra = u64::from(self.elapsed == LONGEST_POLL);
        let limit = clock.saturating_add(CAP + extra);
        let target = self.estimate.saturating_add(LEAD).min(limit);
        let first = match last {
            None => target,
            Some(t) if self.align || t <= clock => target.max(t.saturating_add(1)),
            Some(t) => t.saturating_add(1).max(self.estimate.saturating_add(2)),
        };
        let end = target
            .max(first)
            .min(limit)
            .min(
                first
                    .saturating_add((WINDOW - pending) as u64)
                    .saturating_sub(1),
            )
            .min(u64::MAX - 1);
        first..=end
    }
}
