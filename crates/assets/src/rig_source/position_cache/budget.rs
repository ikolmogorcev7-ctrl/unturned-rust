//! One monotonic ledger for all explicit target capacities of an export.
//!
//! The caller owns the live source separately. This ledger counts neither its
//! buffers nor allocator bookkeeping/RSS. Callers must preflight their complete
//! output and fill each returned vector only up to the requested count.

use crate::cache::character::{MAX_OWNED_BYTES, MAX_STRING, MAX_STRING_BYTES, Result};
use std::mem::size_of;

#[derive(Default)]
pub(super) struct Ledger {
    owned: usize,
    strings: usize,
}

impl Ledger {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Reserve final storage only. No element is copied before both the request
    /// and the allocator's reported capacity have passed the shared budget.
    pub(super) fn vec<T>(&mut self, count: usize) -> Result<Vec<T>> {
        let requested = count
            .checked_mul(size_of::<T>())
            .ok_or("Position cache vector capacity overflow")?;
        self.charge(requested, 0)?;
        let mut values = Vec::new();
        reservation();
        values
            .try_reserve_exact(count)
            .map_err(|_| "Position cache vector allocation failed")?;
        let actual = values
            .capacity()
            .checked_mul(size_of::<T>())
            .ok_or("Position cache actual vector capacity overflow")?;
        self.actual(requested, actual, false)?;
        Ok(values)
    }

    /// Strings use the same owned budget as every vector, plus one shared
    /// string-capacity budget. The limit on an individual string is UTF-8 bytes.
    pub(super) fn string(&mut self, value: &str) -> Result<String> {
        if value.is_empty() || value.len() > MAX_STRING {
            return Err("Position cache string length outside bounds".into());
        }
        self.charge(value.len(), value.len())?;
        let mut result = String::new();
        reservation();
        result
            .try_reserve_exact(value.len())
            .map_err(|_| "Position cache string allocation failed")?;
        self.actual(value.len(), result.capacity(), true)?;
        result.push_str(value);
        Ok(result)
    }

    fn charge(&mut self, owned: usize, strings: usize) -> Result<()> {
        let owned = self
            .owned
            .checked_add(owned)
            .filter(|&bytes| bytes <= MAX_OWNED_BYTES)
            .ok_or("Position cache retained capacity budget exceeded")?;
        let strings = self
            .strings
            .checked_add(strings)
            .filter(|&bytes| bytes <= MAX_STRING_BYTES)
            .ok_or("Position cache string capacity budget exceeded")?;
        self.owned = owned;
        self.strings = strings;
        Ok(())
    }

    fn actual(&mut self, requested: usize, actual: usize, string: bool) -> Result<()> {
        let extra = actual
            .checked_sub(requested)
            .ok_or("Position cache reservation returned insufficient capacity")?;
        self.charge(extra, if string { extra } else { 0 })
    }
}

// A rejected request must never reach reserve_exact. Thread-local accounting
// keeps that assertion independent when the surrounding tests run in parallel.
#[cfg(test)]
thread_local! {
    static RESERVATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn reservation() {
    #[cfg(test)]
    RESERVATIONS.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reset() {
        RESERVATIONS.with(|count| count.set(0));
    }

    fn reservations() -> usize {
        RESERVATIONS.with(std::cell::Cell::get)
    }

    #[test]
    fn vector_and_string_charge_actual_capacities_in_one_ledger() {
        let mut ledger = Ledger::new();
        let mut vector = ledger.vec::<[u32; 3]>(3).unwrap();
        vector.extend_from_slice(&[[1, 2, 3]; 3]);
        let text = ledger.string("исходник.assets").unwrap();
        assert_eq!(vector.len(), 3);
        assert_eq!(text, "исходник.assets");
        assert_eq!(ledger.strings, text.capacity());
        assert_eq!(
            ledger.owned,
            vector.capacity() * size_of::<[u32; 3]>() + text.capacity()
        );
    }

    #[test]
    fn owned_cap_plus_one_rejects_before_reservation() {
        reset();
        let mut ledger = Ledger {
            owned: MAX_OWNED_BYTES - 1,
            strings: 0,
        };
        let byte = ledger.vec::<u8>(1).unwrap();
        assert_eq!(byte.capacity(), 1);
        assert_eq!(ledger.owned, MAX_OWNED_BYTES);
        assert!(ledger.vec::<u8>(1).is_err());
        assert_eq!(reservations(), 1);
        assert_eq!(ledger.owned, MAX_OWNED_BYTES);
    }

    #[test]
    fn element_product_overflow_rejects_before_charge_or_reservation() {
        reset();
        let mut ledger = Ledger::new();
        assert!(ledger.vec::<u64>(usize::MAX).is_err());
        assert_eq!(reservations(), 0);
        assert_eq!(ledger.owned, 0);
    }

    #[test]
    fn strings_share_capacity_cap_and_owned_cap() {
        reset();
        let mut ledger = Ledger {
            owned: 0,
            strings: MAX_STRING_BYTES - 1,
        };
        let text = ledger.string("a").unwrap();
        assert_eq!(ledger.strings, MAX_STRING_BYTES);
        assert!(ledger.string("b").is_err());
        assert_eq!(reservations(), 1);
        assert_eq!(ledger.owned, text.capacity());

        let mut ledger = Ledger {
            owned: MAX_OWNED_BYTES,
            strings: 0,
        };
        assert!(ledger.string("a").is_err());
        assert_eq!(reservations(), 1);
        assert_eq!(ledger.strings, 0);
    }

    #[test]
    fn individual_string_utf8_byte_cap_plus_one_precedes_reservation() {
        reset();
        let mut ledger = Ledger::new();
        let boundary = "я".repeat(MAX_STRING / 2);
        assert_eq!(ledger.string(&boundary).unwrap().len(), MAX_STRING);
        assert!(ledger.string(&(boundary + "a")).is_err());
        assert!(ledger.string("").is_err());
        assert_eq!(reservations(), 1);
    }

    #[test]
    fn allocator_excess_is_charged_before_fill_for_vectors_and_strings() {
        // Exercise reported excess explicitly: the system allocator need not
        // overallocate on the machine running this test.
        let mut ledger = Ledger::new();
        ledger.charge(4, 0).unwrap();
        ledger.actual(4, 8, false).unwrap();
        assert_eq!(ledger.owned, 8);
        assert_eq!(ledger.strings, 0);
        ledger.charge(4, 4).unwrap();
        ledger.actual(4, 8, true).unwrap();
        assert_eq!(ledger.owned, 16);
        assert_eq!(ledger.strings, 8);
    }

    #[test]
    fn allocator_excess_cannot_bypass_either_cap() {
        let mut ledger = Ledger {
            owned: MAX_OWNED_BYTES,
            strings: 0,
        };
        assert!(ledger.actual(4, 5, false).is_err());
        assert_eq!(ledger.owned, MAX_OWNED_BYTES);
        let mut ledger = Ledger {
            owned: 4,
            strings: MAX_STRING_BYTES,
        };
        assert!(ledger.actual(4, 5, true).is_err());
        assert_eq!(ledger.owned, 4);
        assert_eq!(ledger.strings, MAX_STRING_BYTES);
        assert!(ledger.actual(5, 4, false).is_err());
    }

    #[test]
    fn charge_overflow_is_rejected_without_partial_update() {
        let mut ledger = Ledger {
            owned: 1,
            strings: 1,
        };
        assert!(ledger.charge(usize::MAX, 0).is_err());
        assert_eq!(ledger.owned, 1);
        assert!(ledger.charge(1, usize::MAX).is_err());
        assert_eq!(ledger.owned, 1);
        assert_eq!(ledger.strings, 1);
    }
}
