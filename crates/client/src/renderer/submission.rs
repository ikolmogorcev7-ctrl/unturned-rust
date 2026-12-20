//! Every admitted frame owns its binary semaphores and fence until the
//! submission path succeeds or explicitly handles an out-of-date swapchain.
//! In particular, a failed submit after reset leaves an unsignalled fence.
//! This applies equally to scenes without a character.

pub(super) struct FrameGuard<'a> {
    failed: &'a std::cell::Cell<bool>,
    armed: bool,
}
impl<'a> FrameGuard<'a> {
    pub(super) fn new(failed: &'a std::cell::Cell<bool>) -> Result<Self, &'static str> {
        Self::check(failed)?;
        Ok(Self {
            failed,
            armed: true,
        })
    }
    pub(super) fn check(failed: &std::cell::Cell<bool>) -> Result<(), &'static str> {
        if failed.get() {
            Err("Frame submission failed. Renderer shutdown required")
        } else {
            Ok(())
        }
    }
    pub(super) fn completed(mut self) {
        self.armed = false;
    }
}
impl Drop for FrameGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.failed.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_submit_prevents_a_second_wait_even_without_a_character() {
        let failed = std::cell::Cell::new(false);
        let mut waits = 0;
        let mut render = |submit: bool| -> Result<(), &'static str> {
            let frame = FrameGuard::new(&failed)?;
            waits += 1;
            submit.then_some(()).ok_or("submit")?;
            frame.completed();
            Ok(())
        };
        assert_eq!(render(true), Ok(()));
        assert_eq!(render(false), Err("submit"));
        assert!(render(true).is_err());
        assert_eq!(waits, 2);
    }
}
