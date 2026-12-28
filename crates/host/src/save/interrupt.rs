//! Rendezvous only in a dedicated unit-test process. No release build
//! contains a control channel, delay, or environment switch for these stops.
use super::*;
use std::sync::OnceLock;

static POINT: OnceLock<String> = OnceLock::new();
pub(crate) const PREFIX: usize = 64;

pub(crate) fn arm(point: &str) {
    POINT.set(point.to_owned()).unwrap();
}

pub(crate) fn stop(point: &str) {
    if POINT.get().is_some_and(|p| p == point) {
        File::create_new("writer.ready").unwrap();
        // The parent terminates this process. Fail instead of lingering
        // indefinitely if the parent has stopped unexpectedly.
        thread::sleep(std::time::Duration::from_secs(60));
        panic!("parent did not interrupt the writer at {point}");
    }
}

// The normal JSON serializer and BufWriter feed this file. At the prefix
// boundary stop in the middle of the actual write rather than fabricate
// a corrupt slot unrelated to the writer being exercised.
pub(crate) fn sink(file: &mut File) -> impl Write + '_ {
    struct Sink<'a>(&'a mut File, Option<usize>);
    impl Write for Sink<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let Some(left) = self.1.as_mut() else {
                return self.0.write(bytes);
            };
            let n = self.0.write(&bytes[..bytes.len().min(*left)])?;
            *left -= n;
            if *left == 0 {
                self.0.flush()?;
                stop("partial");
            }
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    Sink(
        file,
        POINT
            .get()
            .is_some_and(|p| p == "partial")
            .then_some(PREFIX),
    )
}
