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
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count_call();
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count_call();
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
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
