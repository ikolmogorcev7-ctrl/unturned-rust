//! Test-only delivery driven entirely by the caller's simulation ticks.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    ToHost,
    ToClient,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Delivered<T> {
    pub sent: u64,
    pub due: u64,
    pub seat: usize,
    pub direction: Direction,
    pub payload: T,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitError {
    TimeReversed,
    InvalidSeat,
    QueueFull,
    DueOverflow,
}

/// Both directions share a clock and a limit on undelivered copies.
/// Only deadlines are ordered. Each bucket preserves insertion order across seats.
pub struct Transit<T> {
    now: u64,
    limit: usize,
    pending: usize,
    by_due: BTreeMap<u64, Vec<Delivered<T>>>,
}

impl<T> Transit<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            now: 0,
            limit: capacity,
            pending: 0,
            by_due: BTreeMap::new(),
        }
    }

    pub fn pending(&self) -> usize {
        self.pending
    }

    fn check_time(&self, now: u64) -> Result<(), TransitError> {
        if now < self.now {
            return Err(TransitError::TimeReversed);
        }
        Ok(())
    }

    /// One copy per delay. An empty slice advances time but drops the message.
    /// A rejected send leaves the clock and all queued messages intact.
    pub fn send(
        &mut self,
        now: u64,
        seat: usize,
        direction: Direction,
        payload: T,
        delays: &[u64],
    ) -> Result<(), TransitError>
    where
        T: Clone,
    {
        self.check_time(now)?;
        if seat >= 8 {
            return Err(TransitError::InvalidSeat);
        }
        if delays.len() > self.limit - self.pending {
            return Err(TransitError::QueueFull);
        }
        if delays.iter().any(|&delay| delay > u64::MAX - now) {
            return Err(TransitError::DueOverflow);
        }

        if let Some((&last, copies)) = delays.split_last() {
            let mut enqueue = |delay, payload| {
                let due = now + delay;
                self.by_due.entry(due).or_default().push(Delivered {
                    sent: now,
                    due,
                    seat,
                    direction,
                    payload,
                });
            };
            for &delay in copies {
                enqueue(delay, payload.clone());
            }
            enqueue(last, payload);
        }
        self.pending += delays.len();
        self.now = now;
        Ok(())
    }

    /// Take all messages due through this tick. Same-tick replies are allowed.
    pub fn drain(&mut self, now: u64) -> Result<Vec<Delivered<T>>, TransitError> {
        self.check_time(now)?;
        let mut ready = Vec::new();
        while let Some(entry) = self.by_due.first_entry() {
            if *entry.key() > now {
                break;
            }
            ready.extend(entry.remove());
        }
        self.pending -= ready.len();
        self.now = now;
        Ok(ready)
    }
}
