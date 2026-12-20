//! Standalone CPU checks for the three stages. This binary alone counts
//! allocation calls on the current thread, never those of concurrent tests.
#[path = "../src/inspect_projection.rs"]
pub mod inspect_projection;
#[path = "../src/renderer/item_billboards.rs"]
pub mod item_billboards;
#[path = "../src/renderer/item_emitters.rs"]
pub mod item_emitters;
#[path = "../src/character_capture/item_particles.rs"]
pub mod item_particles;

// The meter and its tests never become part of the client test binary.
#[path = "../src/renderer/item_emitters/tests.rs"]
mod emitter_tests;

#[path = "../../test_support/allocations.rs"]
mod allocations;
use allocations::measured;
