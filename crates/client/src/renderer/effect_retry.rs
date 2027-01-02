//! Distinguish an unsupported image format from temporary memory pressure.
//! Unsupported formats stay off until recreation. A budget rejection yields
//! to page retirement before the next allocation attempt.
#[derive(Default)]
pub(super) struct Retry {
    blocked: bool,
    delay: u64,
    next: u64,
}
impl Retry {
    pub fn ready(&self, submitted: u64) -> bool {
        !self.blocked && submitted >= self.next
    }
    pub fn cooling(&self, submitted: u64) -> bool {
        !self.blocked
            && submitted < self.next
            && submitted.saturating_sub(self.next.saturating_sub(self.delay)) < 12
    }
    pub fn failed(&mut self, submitted: u64, pressure: bool, name: &str) {
        self.blocked = !pressure;
        if !pressure {
            eprintln!("{name} unsupported for current swapchain");
            return;
        }
        if self.delay == 0 {
            eprintln!("{name} deferred for memory pressure");
        }
        self.delay = (self.delay * 2).clamp(12, 600);
        self.next = submitted.saturating_add(self.delay);
    }
    pub fn recovered(&mut self, name: &str) {
        if self.delay != 0 {
            eprintln!("{name} restored after memory pressure");
        }
        *self = Self::default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_retries_are_bounded_and_unsupported_formats_wait_for_recreation() {
        let mut r = Retry::default();
        for delay in [12, 24, 48, 96, 192, 384, 600, 600] {
            let frame = r.next;
            assert!(r.ready(frame));
            r.failed(frame, true, "mock");
            assert!(r.cooling(frame + 11));
            assert!(!r.cooling(frame + 12));
            assert!(!r.ready(frame + delay - 1));
            assert!(r.ready(frame + delay));
        }
        r.recovered("mock");
        assert!(r.ready(0));
        r.failed(2, false, "mock");
        assert!(!r.cooling(3) && !r.ready(u64::MAX));
    }
}
