//! Standalone CPU checks for the three stages. This binary alone counts
//! allocation calls on the current thread, never those of concurrent tests.
pub use native_client::{item_billboards, item_emitters, item_particles};

// The meter and its tests never become part of the client test binary.
#[path = "../src/renderer/item_emitters/tests.rs"]
mod emitter_tests;

#[path = "../../test_support/allocations.rs"]
mod allocations;
use allocations::measured;
