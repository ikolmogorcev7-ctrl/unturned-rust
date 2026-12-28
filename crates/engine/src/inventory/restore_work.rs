//! Counts on this test thread only. Wall time and filesystem activity are
//! intentionally absent from the CI bound on inventory lookups.
use std::cell::Cell;

pub(crate) const ITEM: usize = 0;
pub(crate) const PLACEMENT: usize = 1;
pub(crate) const ROW: usize = 2;
pub(crate) const SEARCH: usize = 3;
thread_local! {
    static COUNTS:Cell<[usize;4]> = const { Cell::new([0;4]) };
}

pub(super) fn increment(index: usize) {
    let mut values = COUNTS.get();
    values[index] += 1;
    COUNTS.set(values);
}

pub(crate) fn take() -> [usize; 4] {
    COUNTS.take()
}
