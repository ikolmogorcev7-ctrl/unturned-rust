//! Two owned slots. A slow reader can miss frames but cannot hold a simulation lock.
//! Slots move across channels. A reader borrows only during the callback.
use crossbeam_channel::{Receiver, Sender, bounded};
use std::sync::{Arc, Weak};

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
    /// Accepted snapshots can carry different one-shot events. Never
    /// replace one accepted event with another while draining the pair.
    pub fn try_read<R>(&self, read: impl FnOnce(&T) -> R) -> Option<R> {
        let slot = self.ready.try_recv().ok()?;
        let result = read(&slot);
        let _ = self.free.try_send(slot);
        Some(result)
    }
}

/// One private front buffer in the consumer and one exchanged buffer.
/// A producer may reuse a queued update until the consumer takes it.
/// A busy consumer never blocks the publisher. Unlike pair(), old data
/// can be superseded, so this is unsuitable for commands or one-shot events.
pub struct Publisher<T> {
    reader: Weak<()>,
    free: Receiver<T>,
    pending: Receiver<T>,
    send: Sender<T>,
}
pub struct Reader<T> {
    _lifetime: Arc<()>,
    release: Sender<T>,
    pending: Receiver<T>,
}

pub fn double_buffer<T>(back: T) -> (Publisher<T>, Reader<T>) {
    let (release, free) = bounded(1);
    let (send, pending) = bounded(1);
    let _ = release.try_send(back);
    let lifetime = Arc::new(());
    (
        Publisher {
            reader: Arc::downgrade(&lifetime),
            free,
            pending: pending.clone(),
            send,
        },
        Reader {
            release,
            pending,
            _lifetime: lifetime,
        },
    )
}
impl<T> Publisher<T> {
    /// False means the reader is gone or swapping buffers. In that case
    /// preparation has not started, so the caller may publish again later.
    pub fn replace(&mut self, write: impl FnOnce(&mut T)) -> bool {
        // A disconnected channel may still yield a previously returned slot.
        // Our private receiver of pending updates keeps the send half connected.
        if self.reader.strong_count() == 0 {
            return false;
        }
        let mut back = match self.free.try_recv() {
            Ok(slot) => slot,
            Err(crossbeam_channel::TryRecvError::Disconnected) => return false,
            Err(crossbeam_channel::TryRecvError::Empty) => match self.pending.try_recv() {
                Ok(slot) => slot,
                Err(_) => return false,
            },
        };
        write(&mut back);
        self.send.try_send(back).is_ok()
    }
}
impl<T> Reader<T> {
    /// Swap only the front and back storage. Calculations and drawing use
    /// the private front after this call, outside the handoff.
    pub fn swap(&mut self, front: &mut T) -> bool {
        let Ok(mut next) = self.pending.try_recv() else {
            return false;
        };
        std::mem::swap(front, &mut next);
        let _ = self.release.try_send(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_reader_rejects_excess_and_preserves_accepted_order() {
        let (p, r) = pair([vec![0; 128], vec![0; 128]]);
        for i in 0..1000 {
            assert!(p.publish(|s| s.fill(i)));
            assert!(p.publish(|s| s.fill(i + 1)));
            assert!(!p.publish(|_| panic!("backpressure must precede preparation")));
            for n in [i, i + 1] {
                assert_eq!(r.try_read(|s| s.iter().all(|v| *v == n)), Some(true));
            }
            assert!(r.try_read(|_| ()).is_none());
        }
        drop(r);
        assert!(!p.publish(|_| {}));
    }
}

#[test]
fn replacing_a_waiting_snapshot_never_overwrites_a_borrowed_front() {
    let (mut writer, mut reader) = double_buffer(vec![0; 64]);
    let (release, wait) = std::sync::mpsc::channel();
    let (ready, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        assert!(writer.replace(|v| v.fill(1)));
        ready.send(()).unwrap();
        wait.recv().unwrap();
        for n in 2..=1000 {
            assert!(writer.replace(|v| v.fill(n)));
        }
        writer
    });
    let mut front = vec![0; 64];
    let original = front.as_ptr();
    receive.recv().unwrap();
    assert!(reader.swap(&mut front));
    release.send(()).unwrap();
    let mut writer = worker.join().unwrap();
    assert!(front.iter().all(|v| *v == 1));
    assert!(reader.swap(&mut front));
    assert_eq!(front.as_ptr(), original);
    assert!(front.iter().all(|v| *v == 1000));
    assert!(!reader.swap(&mut front));
    drop(reader);
    assert!(!writer.replace(|_| panic!("reader gone")));
}
