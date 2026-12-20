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

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
}
struct Meter;

fn count_call() {
    let _ = ALLOCATIONS.try_with(|counter| {
        if let Some(n) = counter.get() {
            counter.set(Some(n.saturating_add(1)))
        }
    });
}

// SAFETY: layouts, pointers and sizes are forwarded unchanged to System.
// Counting uses a const, non-dropping TLS cell with no allocations or logging.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_call();
        // SAFETY: The caller supplies a valid layout. We forward it unchanged to System.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_call();
        // SAFETY: System receives the same valid, non-zero layout, with no pointer retained.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_call();
        // SAFETY: The System block, original layout and requested size come directly from the
        // caller.
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The original pointer and layout return to the same System allocator exactly
        // once.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Meter = Meter;

fn measured(f: impl FnOnce()) -> usize {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ALLOCATIONS.set(None);
        }
    }
    let _reset = Reset;
    assert!(ALLOCATIONS.replace(Some(0)).is_none());
    f();
    ALLOCATIONS.get().unwrap()
}
