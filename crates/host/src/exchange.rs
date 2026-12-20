//! Two owned slots. A slow reader can miss frames but cannot hold a simulation lock.
//! Slots move across channels. A reader borrows only during the callback.
use crossbeam_channel::{Receiver, Sender, bounded};

pub struct Producer<T> {
    free: Receiver<T>,
    ready: Sender<T>,
}
pub struct Consumer<T> {
    free: Sender<T>,
    ready: Receiver<T>,
}

pub fn pair<T>(slots: [T; 2]) -> (Producer<T>, Consumer<T>) {
    let (release, free) = bounded(2);
    let (ready, read) = bounded(2);
    for slot in slots {
        let _ = release.try_send(slot);
    }
    (
        Producer { free, ready },
        Consumer {
            free: release,
            ready: read,
        },
    )
}

impl<T> Producer<T> {
    pub fn publish(&self, write: impl FnOnce(&mut T)) -> bool {
        let Ok(mut slot) = self.free.try_recv() else {
            return false;
        };
        write(&mut slot);
        self.ready.try_send(slot).is_ok()
    }
}
impl<T> Consumer<T> {
    pub fn latest<R>(&self, read: impl FnOnce(&T) -> R) -> Option<R> {
        let mut slot = self.ready.try_recv().ok()?;
        if let Ok(newer) = self.ready.try_recv() {
            let _ = self.free.try_send(slot);
            slot = newer;
        }
        let result = read(&slot);
        let _ = self.free.try_send(slot);
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_reader_drops_work_without_reallocating() {
        let (p, r) = pair([vec![0; 128], vec![0; 128]]);
        for i in 0..1000 {
            assert!(p.publish(|s| s.fill(i)));
            assert!(p.publish(|s| s.fill(i + 1)));
            assert!(!p.publish(|_| panic!("backpressure must precede preparation")));
            assert_eq!(r.latest(|s| s.iter().all(|v| *v == i + 1)), Some(true));
        }
        drop(r);
        assert!(!p.publish(|_| {}));
    }
}
